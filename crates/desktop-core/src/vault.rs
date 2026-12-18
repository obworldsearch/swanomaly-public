//! The encrypted recovery phrase (§17.3): AES-256-GCM under Argon2id (RFC 9106 §4, second
//! recommended option), kept in the OS keychain, or in a file for headless runs and tests.

use std::path::PathBuf;

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

/// Argon2id cost (RFC 9106 §4, second option): t = 3, p = 4, m = 2^16 KiB.
pub const ARGON2: (u32, u32, u32) = (3, 4, 65_536);
const SERVICE: &str = "swanomaly-wallet";

/// What is stored: no secret in clear.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VaultRecord {
    /// Format version.
    pub version: u32,
    /// Argon2id salt, hex (16 bytes).
    pub salt: String,
    /// Argon2id iterations.
    pub t: u32,
    /// Argon2id lanes.
    pub p: u32,
    /// Argon2id memory in KiB.
    pub m: u32,
    /// AES-GCM nonce, hex (12 bytes).
    pub nonce: String,
    /// Ciphertext and tag, hex.
    pub ciphertext: String,
}

/// Vault errors.
#[derive(Debug)]
pub enum VaultError {
    /// The password does not open the record.
    WrongPassword,
    /// A password shorter than 12 characters.
    WeakPassword,
    /// The record or the store failed.
    Store(String),
}

impl std::fmt::Display for VaultError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            VaultError::WrongPassword => f.write_str("wrong password"),
            VaultError::WeakPassword => f.write_str("a wallet password has at least 12 characters"),
            VaultError::Store(e) => write!(f, "vault: {e}"),
        }
    }
}

impl std::error::Error for VaultError {}

fn store_err(e: impl std::fmt::Display) -> VaultError {
    VaultError::Store(e.to_string())
}

fn key(password: &str, salt: &[u8], (t, p, m): (u32, u32, u32)) -> Result<Zeroizing<[u8; 32]>, VaultError> {
    let params = argon2::Params::new(m, t, p, Some(32)).map_err(store_err)?;
    let a = argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params);
    let mut out = Zeroizing::new([0u8; 32]);
    a.hash_password_into(password.as_bytes(), salt, out.as_mut()).map_err(store_err)?;
    Ok(out)
}

fn aad(r: &VaultRecord) -> Vec<u8> {
    format!("swanomaly/v1/desktop-vault|{}|{}|{}|{}|{}", r.version, r.salt, r.t, r.p, r.m).into_bytes()
}

/// Encrypts a phrase under a password with the given Argon2id cost.
///
/// # Errors
/// A weak password.
pub fn seal_with(phrase: &str, password: &str, cost: (u32, u32, u32)) -> Result<VaultRecord, VaultError> {
    if password.chars().count() < 12 {
        return Err(VaultError::WeakPassword);
    }
    let mut salt = [0u8; 16];
    let mut nonce = [0u8; 12];
    rand::RngExt::fill(&mut rand::rng(), &mut salt);
    rand::RngExt::fill(&mut rand::rng(), &mut nonce);
    let mut r = VaultRecord {
        version: 1,
        salt: hex::encode(salt),
        t: cost.0,
        p: cost.1,
        m: cost.2,
        nonce: hex::encode(nonce),
        ciphertext: String::new(),
    };
    let k = key(password, &salt, cost)?;
    let cipher = Aes256Gcm::new_from_slice(k.as_ref()).map_err(store_err)?;
    let ct = cipher
        .encrypt(Nonce::from_slice(&nonce), Payload { msg: phrase.as_bytes(), aad: &aad(&r) })
        .map_err(store_err)?;
    r.ciphertext = hex::encode(ct);
    Ok(r)
}

/// Encrypts with the RFC 9106 second-option cost.
///
/// # Errors
/// A weak password.
pub fn seal(phrase: &str, password: &str) -> Result<VaultRecord, VaultError> {
    seal_with(phrase, password, ARGON2)
}

/// Decrypts a record.
///
/// # Errors
/// [`VaultError::WrongPassword`] for a wrong password or a tampered record.
pub fn open(r: &VaultRecord, password: &str) -> Result<Zeroizing<String>, VaultError> {
    let salt = hex::decode(&r.salt).map_err(store_err)?;
    let nonce: [u8; 12] =
        hex::decode(&r.nonce).ok().and_then(|n| n.try_into().ok()).ok_or_else(|| store_err("nonce"))?;
    let k = key(password, &salt, (r.t, r.p, r.m))?;
    let cipher = Aes256Gcm::new_from_slice(k.as_ref()).map_err(store_err)?;
    let ct = hex::decode(&r.ciphertext).map_err(store_err)?;
    let pt = cipher
        .decrypt(Nonce::from_slice(&nonce), Payload { msg: &ct, aad: &aad(r) })
        .map_err(|_| VaultError::WrongPassword)?;
    String::from_utf8(pt).map(Zeroizing::new).map_err(|_| VaultError::WrongPassword)
}

/// Where the record lives.
#[derive(Debug, Clone)]
pub enum SecretStore {
    /// The OS keychain, one entry per network.
    Keychain,
    /// A directory (headless runs, tests).
    Dir(PathBuf),
}

impl SecretStore {
    /// Saves the record of `network`.
    ///
    /// # Errors
    /// When the keychain or the file fails.
    pub fn save(&self, network: &str, r: &VaultRecord) -> Result<(), VaultError> {
        let json = serde_json::to_string(r).map_err(store_err)?;
        match self {
            SecretStore::Keychain => {
                keyring::Entry::new(SERVICE, network).and_then(|e| e.set_password(&json)).map_err(store_err)
            }
            SecretStore::Dir(d) => {
                std::fs::create_dir_all(d).map_err(store_err)?;
                std::fs::write(d.join(format!("vault-{network}.json")), json).map_err(store_err)
            }
        }
    }

    /// Loads the record of `network`, if any.
    ///
    /// # Errors
    /// When the keychain or the file fails, or the record does not parse.
    pub fn load(&self, network: &str) -> Result<Option<VaultRecord>, VaultError> {
        let json = match self {
            SecretStore::Keychain => match keyring::Entry::new(SERVICE, network).and_then(|e| e.get_password()) {
                Ok(j) => j,
                Err(keyring::Error::NoEntry) => return Ok(None),
                Err(e) => return Err(store_err(e)),
            },
            SecretStore::Dir(d) => match std::fs::read_to_string(d.join(format!("vault-{network}.json"))) {
                Ok(j) => j,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
                Err(e) => return Err(store_err(e)),
            },
        };
        serde_json::from_str(&json).map(Some).map_err(store_err)
    }

    /// Deletes the record of `network`.
    ///
    /// # Errors
    /// When the keychain or the file fails.
    pub fn forget(&self, network: &str) -> Result<(), VaultError> {
        match self {
            SecretStore::Keychain => match keyring::Entry::new(SERVICE, network).and_then(|e| e.delete_credential()) {
                Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
                Err(e) => Err(store_err(e)),
            },
            SecretStore::Dir(d) => match std::fs::remove_file(d.join(format!("vault-{network}.json"))) {
                Ok(()) => Ok(()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(e) => Err(store_err(e)),
            },
        }
    }
}
