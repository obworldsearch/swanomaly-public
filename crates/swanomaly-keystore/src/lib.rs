//! # swanomaly-keystore
//!
//! Key-encryption keys (KEK) for the secret key files of the committee services (§20.2, Q-02,
//! ADR 0027). Members use their BLS, threshold-ECDH and ML-KEM shares inside their attested
//! confidential VM; at rest the shares stay encrypted under a key that never leaves the member's
//! HSM. The same applies to the gateway's receipt key and the company operations key.
//!
//! Two providers:
//!
//! - `pkcs11:` an AES-256 key generated inside a PKCS#11 token (sensitive, not extractable),
//!   used through `C_Encrypt` / `C_Decrypt` with AES-GCM and a fresh 96-bit IV per file. `SoftHSM` 2
//!   stands in for the cloud HSMs in development and CI.
//! - `file:` a 32-byte key in a file, ChaCha20-Poly1305 (devnet and tests only).
//!
//! A sealed file is `SWNKEK1\0 ‖ borsh(SealedFile)`. Its associated data binds the file's purpose
//! (for example `member-key`) and the provider's key label, so a sealed member key cannot be
//! passed off as a gateway key, nor opened with another member's KEK.

#![forbid(unsafe_code)]

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use borsh::{BorshDeserialize, BorshSerialize};
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{ChaCha20Poly1305, Nonce};
use cryptoki::context::{CInitializeArgs, CInitializeFlags, Pkcs11};
use cryptoki::mechanism::Mechanism;
use cryptoki::mechanism::aead::GcmParams;
use cryptoki::object::{Attribute, KeyType, ObjectClass, ObjectHandle};
use cryptoki::session::{Session, UserType};
use cryptoki::types::AuthPin;
use zeroize::Zeroizing;

/// Purposes bound into sealed files.
pub mod purpose {
    /// A committee member's shares (`member-i.key`).
    pub const MEMBER_KEY: &str = "member-key";
    /// The gateway's receipt key.
    pub const GATEWAY_KEY: &str = "gateway-key";
    /// The company operations key (receipt-log anchoring).
    pub const COMPANY_KEY: &str = "company-key";
    /// A ceremony participant's identity and transport keys.
    pub const DKG_PARTICIPANT: &str = "dkg-participant-key";
    /// A dealer's polynomials between rounds 1 and 4 of a ceremony.
    pub const DKG_DEALER_STATE: &str = "dkg-dealer-state";
    /// The private CA key of the internal mutual TLS (ADR 0058).
    pub const TLS_CA_KEY: &str = "tls-ca-key";
}

/// Magic prefix of a sealed file.
pub const MAGIC: &[u8; 8] = b"SWNKEK1\0";
/// Environment variable naming the default PKCS#11 module (set in the dev image).
pub const MODULE_ENV: &str = "SWANOMALY_PKCS11_MODULE";

const KIND_FILE: u8 = 1;
const KIND_PKCS11: u8 = 2;
const TAG_AAD: &[u8] = b"swanomaly/v1/kek";

/// Keystore failures. Messages never contain key material or PINs.
#[derive(Debug, thiserror::Error)]
pub enum KeystoreError {
    /// The KEK specification is malformed.
    #[error("KEK specification: {0}")]
    Spec(String),
    /// I/O failure on a key or PIN file.
    #[error("{0}: {1}")]
    Io(String, std::io::Error),
    /// PKCS#11 failure.
    #[error("PKCS#11: {0}")]
    Pkcs11(String),
    /// Authenticated decryption failed: wrong KEK, wrong purpose or tampered file.
    #[error("the sealed file does not open with this KEK and purpose")]
    Open,
    /// The file is not sealed although a KEK was given, or sealed without one.
    #[error("{0}")]
    Format(&'static str),
}

#[allow(clippy::needless_pass_by_value)] // Used as `map_err(p11)`.
fn p11(e: cryptoki::error::Error) -> KeystoreError {
    KeystoreError::Pkcs11(e.to_string())
}

/// The sealed form of a secret file.
#[derive(BorshSerialize, BorshDeserialize)]
struct SealedFile {
    kind: u8,
    label: String,
    nonce: [u8; 12],
    ciphertext: Vec<u8>,
}

/// A key-encryption key.
pub trait Kek: Send + Sync {
    /// Encrypts `plaintext` for `purpose`.
    fn seal(&self, purpose: &str, plaintext: &[u8]) -> Result<Vec<u8>, KeystoreError>;
    /// Opens a sealed file for `purpose`.
    fn open(&self, purpose: &str, sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>, KeystoreError>;
    /// A description without secrets (provider and key label).
    fn describe(&self) -> String;
}

fn aad(kind: u8, label: &str, purpose: &str) -> Vec<u8> {
    let mut out = TAG_AAD.to_vec();
    for part in [label.as_bytes(), purpose.as_bytes()] {
        out.extend_from_slice(&u32::try_from(part.len()).unwrap_or(u32::MAX).to_le_bytes());
        out.extend_from_slice(part);
    }
    out.push(kind);
    out
}

fn encode(file: &SealedFile) -> Result<Vec<u8>, KeystoreError> {
    let mut out = MAGIC.to_vec();
    out.extend(borsh::to_vec(file).map_err(|_| KeystoreError::Format("encoding"))?);
    Ok(out)
}

fn decode(sealed: &[u8], kind: u8, label: &str) -> Result<SealedFile, KeystoreError> {
    let body = sealed.strip_prefix(MAGIC.as_slice()).ok_or(KeystoreError::Format("not a sealed file"))?;
    let file = SealedFile::try_from_slice(body).map_err(|_| KeystoreError::Format("malformed sealed file"))?;
    if file.kind != kind || file.label != label {
        return Err(KeystoreError::Open);
    }
    Ok(file)
}

/// True when bytes are a sealed file.
#[must_use]
pub fn is_sealed(bytes: &[u8]) -> bool {
    bytes.starts_with(MAGIC)
}

fn random_nonce() -> [u8; 12] {
    let mut nonce = [0u8; 12];
    rand::RngExt::fill(&mut rand::rng(), &mut nonce);
    nonce
}

/// A file KEK: 32 bytes of hex in a file (devnet and tests).
pub struct FileKek {
    path: PathBuf,
    key: Zeroizing<[u8; 32]>,
}

impl FileKek {
    /// Reads a key file.
    pub fn load(path: &Path) -> Result<FileKek, KeystoreError> {
        let text = Zeroizing::new(
            std::fs::read_to_string(path).map_err(|e| KeystoreError::Io(path.display().to_string(), e))?,
        );
        let bytes =
            Zeroizing::new(hex::decode(text.trim()).map_err(|_| KeystoreError::Spec("key file is not hex".into()))?);
        let key: [u8; 32] =
            bytes.as_slice().try_into().map_err(|_| KeystoreError::Spec("key file must hold 32 bytes".into()))?;
        Ok(FileKek { path: path.to_path_buf(), key: Zeroizing::new(key) })
    }

    /// Writes a fresh key file (owner-only permissions on Unix).
    pub fn generate(path: &Path) -> Result<FileKek, KeystoreError> {
        if path.exists() {
            return Err(KeystoreError::Spec(format!("{} already exists", path.display())));
        }
        let mut key = Zeroizing::new([0u8; 32]);
        rand::RngExt::fill(&mut rand::rng(), key.as_mut());
        let io = |e| KeystoreError::Io(path.display().to_string(), e);
        std::fs::write(path, hex::encode(key.as_ref())).map_err(io)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).map_err(io)?;
        }
        Ok(FileKek { path: path.to_path_buf(), key })
    }

    fn label(&self) -> String {
        self.path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned())
    }
}

impl Kek for FileKek {
    fn seal(&self, purpose: &str, plaintext: &[u8]) -> Result<Vec<u8>, KeystoreError> {
        let label = self.label();
        let nonce = random_nonce();
        let cipher = ChaCha20Poly1305::new_from_slice(self.key.as_ref()).map_err(|_| KeystoreError::Open)?;
        let ciphertext = cipher
            .encrypt(&Nonce::from(nonce), Payload { msg: plaintext, aad: &aad(KIND_FILE, &label, purpose) })
            .map_err(|_| KeystoreError::Open)?;
        encode(&SealedFile { kind: KIND_FILE, label, nonce, ciphertext })
    }

    fn open(&self, purpose: &str, sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>, KeystoreError> {
        let label = self.label();
        let file = decode(sealed, KIND_FILE, &label)?;
        let cipher = ChaCha20Poly1305::new_from_slice(self.key.as_ref()).map_err(|_| KeystoreError::Open)?;
        Ok(Zeroizing::new(
            cipher
                .decrypt(
                    &Nonce::from(file.nonce),
                    Payload { msg: &file.ciphertext, aad: &aad(KIND_FILE, &label, purpose) },
                )
                .map_err(|_| KeystoreError::Open)?,
        ))
    }

    fn describe(&self) -> String {
        format!("file KEK {}", self.path.display())
    }
}

/// Where a PKCS#11 KEK lives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pkcs11Spec {
    /// Path of the PKCS#11 module.
    pub module: PathBuf,
    /// Token label.
    pub token: String,
    /// Key label inside the token.
    pub key: String,
    /// File holding the user PIN.
    pub pin_file: PathBuf,
}

/// An AES-256 KEK inside a PKCS#11 token. One logged-in session serves every call.
pub struct Pkcs11Kek {
    spec: Pkcs11Spec,
    session: Mutex<Session>,
    key: ObjectHandle,
    // Kept last so the session closes before the library is finalised.
    _context: Pkcs11,
}

fn read_pin(path: &Path) -> Result<AuthPin, KeystoreError> {
    let pin =
        Zeroizing::new(std::fs::read_to_string(path).map_err(|e| KeystoreError::Io(path.display().to_string(), e))?);
    Ok(AuthPin::from(pin.trim().to_string()))
}

fn key_template(label: &str) -> Vec<Attribute> {
    vec![
        Attribute::Class(ObjectClass::SECRET_KEY),
        Attribute::KeyType(KeyType::AES),
        Attribute::Label(label.as_bytes().to_vec()),
    ]
}

/// One initialised PKCS#11 library per module path for the whole process: `C_Initialize` may run
/// only once, and finalising it would close every other session.
fn context(module: &Path) -> Result<Pkcs11, KeystoreError> {
    static CONTEXTS: OnceLock<Mutex<HashMap<PathBuf, Pkcs11>>> = OnceLock::new();
    let mut contexts = CONTEXTS
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .map_err(|_| KeystoreError::Pkcs11("context lock poisoned".into()))?;
    if let Some(c) = contexts.get(module) {
        return Ok(c.clone());
    }
    let context = Pkcs11::new(module).map_err(p11)?;
    context.initialize(CInitializeArgs::new(CInitializeFlags::OS_LOCKING_OK)).map_err(p11)?;
    contexts.insert(module.to_path_buf(), context.clone());
    Ok(context)
}

/// The slot holding the token labelled `token`.
pub fn token_slot(context: &Pkcs11, token: &str) -> Result<cryptoki::slot::Slot, KeystoreError> {
    for s in context.get_slots_with_token().map_err(p11)? {
        if context.get_token_info(s).map_err(p11)?.label() == token {
            return Ok(s);
        }
    }
    Err(KeystoreError::Pkcs11(format!("no token labelled {token}")))
}

/// Initialises a free token slot with `label` and its PINs (development tokens such as `SoftHSM`;
/// production HSMs are initialised with their vendor's tools).
pub fn init_token(module: &Path, label: &str, so_pin: &str, user_pin: &str) -> Result<(), KeystoreError> {
    let context = context(module)?;
    let mut free = None;
    for s in context.get_slots_with_token().map_err(p11)? {
        if !context.get_token_info(s).map_err(p11)?.token_initialized() {
            free = Some(s);
            break;
        }
    }
    let slot = free.ok_or_else(|| KeystoreError::Pkcs11("no free token slot".into()))?;
    context.init_token(slot, &AuthPin::from(so_pin.to_string()), label).map_err(p11)?;
    let slot = token_slot(&context, label)?;
    let session = context.open_rw_session(slot).map_err(p11)?;
    session.login(UserType::So, Some(&AuthPin::from(so_pin.to_string()))).map_err(p11)?;
    session.init_pin(&AuthPin::from(user_pin.to_string())).map_err(p11)?;
    session.logout().map_err(p11)?;
    Ok(())
}

/// The process-wide context of a PKCS#11 module (token set-up in scripts and tests).
pub fn module_context(module: &Path) -> Result<Pkcs11, KeystoreError> {
    context(module)
}

impl Pkcs11Kek {
    fn session(spec: &Pkcs11Spec) -> Result<(Pkcs11, Session), KeystoreError> {
        let context = context(&spec.module)?;
        let slot = token_slot(&context, &spec.token)?;
        let session = context.open_rw_session(slot).map_err(p11)?;
        // Login is per application and token: a second session on the same token is already in.
        match session.login(UserType::User, Some(&read_pin(&spec.pin_file)?)) {
            Ok(()) | Err(cryptoki::error::Error::Pkcs11(cryptoki::error::RvError::UserAlreadyLoggedIn, _)) => {}
            Err(e) => return Err(p11(e)),
        }
        Ok((context, session))
    }

    /// Opens the KEK named by `spec`.
    pub fn load(spec: Pkcs11Spec) -> Result<Pkcs11Kek, KeystoreError> {
        let (context, session) = Pkcs11Kek::session(&spec)?;
        let found = session.find_objects(&key_template(&spec.key)).map_err(p11)?;
        let key = match found.as_slice() {
            [one] => *one,
            [] => return Err(KeystoreError::Pkcs11(format!("no key labelled {} in the token", spec.key))),
            _ => return Err(KeystoreError::Pkcs11(format!("several keys labelled {}", spec.key))),
        };
        Ok(Pkcs11Kek { spec, session: Mutex::new(session), key, _context: context })
    }

    /// Generates the KEK inside the token: AES-256, persistent, private, sensitive, never
    /// extractable, usable only to encrypt and decrypt.
    pub fn generate(spec: Pkcs11Spec) -> Result<Pkcs11Kek, KeystoreError> {
        let (context, session) = Pkcs11Kek::session(&spec)?;
        if !session.find_objects(&key_template(&spec.key)).map_err(p11)?.is_empty() {
            return Err(KeystoreError::Pkcs11(format!("a key labelled {} already exists", spec.key)));
        }
        let mut template = key_template(&spec.key);
        template.extend([
            Attribute::ValueLen(32.into()),
            Attribute::Token(true),
            Attribute::Private(true),
            Attribute::Sensitive(true),
            Attribute::Extractable(false),
            Attribute::Encrypt(true),
            Attribute::Decrypt(true),
            Attribute::Wrap(false),
            Attribute::Unwrap(false),
        ]);
        let key = session.generate_key(&Mechanism::AesKeyGen, &template).map_err(p11)?;
        Ok(Pkcs11Kek { spec, session: Mutex::new(session), key, _context: context })
    }

    fn label(&self) -> String {
        format!("{}/{}", self.spec.token, self.spec.key)
    }

    fn with_session<T>(&self, f: impl FnOnce(&Session) -> Result<T, KeystoreError>) -> Result<T, KeystoreError> {
        let session = self.session.lock().map_err(|_| KeystoreError::Pkcs11("session lock poisoned".into()))?;
        f(&session)
    }
}

impl Kek for Pkcs11Kek {
    fn seal(&self, purpose: &str, plaintext: &[u8]) -> Result<Vec<u8>, KeystoreError> {
        let label = self.label();
        let mut nonce = random_nonce();
        let aad = aad(KIND_PKCS11, &label, purpose);
        let ciphertext = self.with_session(|s| {
            let params = GcmParams::new(&mut nonce, &aad, 128.into()).map_err(p11)?;
            s.encrypt(&Mechanism::AesGcm(params), self.key, plaintext).map_err(p11)
        })?;
        encode(&SealedFile { kind: KIND_PKCS11, label, nonce, ciphertext })
    }

    fn open(&self, purpose: &str, sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>, KeystoreError> {
        let label = self.label();
        let mut file = decode(sealed, KIND_PKCS11, &label)?;
        let aad = aad(KIND_PKCS11, &label, purpose);
        let plaintext = self.with_session(|s| {
            let params = GcmParams::new(&mut file.nonce, &aad, 128.into()).map_err(p11)?;
            s.decrypt(&Mechanism::AesGcm(params), self.key, &file.ciphertext).map_err(|_| KeystoreError::Open)
        })?;
        Ok(Zeroizing::new(plaintext))
    }

    fn describe(&self) -> String {
        format!("PKCS#11 KEK {} (module {})", self.label(), self.spec.module.display())
    }
}

/// A parsed KEK specification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KekSpec {
    /// `file:PATH`
    File(PathBuf),
    /// `pkcs11:token=…;key=…;pin-file=…[;module=…]`
    Pkcs11(Pkcs11Spec),
}

impl std::str::FromStr for KekSpec {
    type Err = KeystoreError;

    fn from_str(s: &str) -> Result<KekSpec, KeystoreError> {
        if let Some(path) = s.strip_prefix("file:") {
            return Ok(KekSpec::File(PathBuf::from(path)));
        }
        let Some(rest) = s.strip_prefix("pkcs11:") else {
            return Err(KeystoreError::Spec("expected file:PATH or pkcs11:token=…;key=…;pin-file=…".into()));
        };
        let (mut module, mut token, mut key, mut pin_file) = (std::env::var(MODULE_ENV).ok(), None, None, None);
        for part in rest.split(';').filter(|p| !p.is_empty()) {
            let (name, value) =
                part.split_once('=').ok_or_else(|| KeystoreError::Spec(format!("{part}: expected name=value")))?;
            match name {
                "module" => module = Some(value.to_string()),
                "token" => token = Some(value.to_string()),
                "key" => key = Some(value.to_string()),
                "pin-file" => pin_file = Some(value.to_string()),
                other => return Err(KeystoreError::Spec(format!("unknown field {other}"))),
            }
        }
        let missing = |what: &str| KeystoreError::Spec(format!("pkcs11 KEK needs {what}"));
        Ok(KekSpec::Pkcs11(Pkcs11Spec {
            module: PathBuf::from(module.ok_or_else(|| missing("module= (or SWANOMALY_PKCS11_MODULE)"))?),
            token: token.ok_or_else(|| missing("token="))?,
            key: key.ok_or_else(|| missing("key="))?,
            pin_file: PathBuf::from(pin_file.ok_or_else(|| missing("pin-file="))?),
        }))
    }
}

impl KekSpec {
    /// Opens the KEK.
    pub fn open(&self) -> Result<Box<dyn Kek>, KeystoreError> {
        Ok(match self {
            KekSpec::File(path) => Box::new(FileKek::load(path)?),
            KekSpec::Pkcs11(spec) => Box::new(Pkcs11Kek::load(spec.clone())?),
        })
    }

    /// Creates the KEK (a new key file, or a new key inside the token).
    pub fn generate(&self) -> Result<Box<dyn Kek>, KeystoreError> {
        Ok(match self {
            KekSpec::File(path) => Box::new(FileKek::generate(path)?),
            KekSpec::Pkcs11(spec) => Box::new(Pkcs11Kek::generate(spec.clone())?),
        })
    }
}

/// Reads a secret file: with a KEK it must be sealed for `purpose` and is opened; without one
/// it must be plain (devnet). Mixing the two is refused so a deployment cannot silently fall back
/// to plaintext keys.
pub fn read_secret(path: &Path, kek: Option<&dyn Kek>, purpose: &str) -> Result<Zeroizing<Vec<u8>>, KeystoreError> {
    let bytes = Zeroizing::new(std::fs::read(path).map_err(|e| KeystoreError::Io(path.display().to_string(), e))?);
    match (kek, is_sealed(&bytes)) {
        (Some(k), true) => k.open(purpose, &bytes),
        (None, false) => Ok(bytes),
        (Some(_), false) => Err(KeystoreError::Format("a KEK was given but the key file is not sealed")),
        (None, true) => Err(KeystoreError::Format("the key file is sealed: give its KEK (--kek)")),
    }
}

/// Writes a secret file, sealed for `purpose` when a KEK is given (owner-only permissions on Unix).
pub fn write_secret(path: &Path, kek: Option<&dyn Kek>, purpose: &str, plaintext: &[u8]) -> Result<(), KeystoreError> {
    let bytes = match kek {
        Some(k) => Zeroizing::new(k.seal(purpose, plaintext)?),
        None => Zeroizing::new(plaintext.to_vec()),
    };
    let io = |e| KeystoreError::Io(path.display().to_string(), e);
    std::fs::write(path, bytes.as_slice()).map_err(io)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).map_err(io)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
