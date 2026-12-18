//! The pool key: a file the operator names, never embedded and never logged.
//!
//! The file holds the 32-byte Ed25519 secret of the pool account as 64 hexadecimal characters (spaces and a final newline are fine). It is
//! the secret the wallet derives for an account (`m/44'/C'/0'/0'/i'`, `swanomaly-desktop-core`), exported on purpose. `keygen` makes a
//! hybrid account by default (ADR 0144 D4): the seed is account 0 of a new 24-word recovery phrase, kept in a second file so that a wallet
//! can import the account. The same seed also gives the classical address (version 0x00); an account that moved to a hybrid key in place
//! (ADR 0134) keeps that address and signs with the hybrid key derived from the seed. The secret lives in memory in a zeroizing buffer and
//! is never printed; the types here have no `Debug` that shows it.

use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, bail, ensure};
use bip39::{Language, Mnemonic};
use hmac::{Hmac, Mac};
use rand_core::TryRng;
use sha2::Sha512;
use swanomaly_crypto::auth::HybridKeyPair;
use swanomaly_crypto::ed25519::KeyPair;
use swanomaly_primitives::{Address, Network};
use zeroize::Zeroizing;

/// The secret seed of the pool account.
pub struct PoolKey {
    secret: Zeroizing<[u8; 32]>,
}

impl std::fmt::Debug for PoolKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PoolKey(..)")
    }
}

/// Parses the text of a key file.
pub fn parse_secret(text: &str) -> anyhow::Result<Zeroizing<[u8; 32]>> {
    let compact: Zeroizing<String> = Zeroizing::new(text.chars().filter(|c| !c.is_whitespace()).collect());
    ensure!(compact.len() == 64, "the key file must hold 64 hexadecimal characters (a 32-byte secret)");
    let bytes = Zeroizing::new(hex::decode(compact.as_bytes()).context("the key file is not hexadecimal")?);
    let mut secret = Zeroizing::new([0u8; 32]);
    secret.copy_from_slice(&bytes);
    Ok(secret)
}

impl PoolKey {
    /// Reads the key file. On Unix a file that other users can read is refused.
    pub fn read(path: &Path) -> anyhow::Result<PoolKey> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode =
                std::fs::metadata(path).with_context(|| format!("reading {}", path.display()))?.permissions().mode();
            // No permission bit for the group or others: the six low bits are clear.
            ensure!(mode.trailing_zeros() >= 6, "{} is readable by other users: chmod 600 it", path.display());
        }
        let text =
            Zeroizing::new(std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?);
        Ok(PoolKey { secret: parse_secret(&text)? })
    }

    /// The Ed25519 key pair.
    #[must_use]
    pub fn ed25519(&self) -> KeyPair {
        KeyPair::from_secret(&self.secret)
    }

    /// The hybrid key pair of the same account.
    #[must_use]
    pub fn hybrid(&self) -> HybridKeyPair {
        HybridKeyPair::from_ed25519_seed(&self.secret)
    }

    /// The classical address (version 0x00) of the key.
    #[must_use]
    pub fn address(&self) -> Address {
        self.ed25519().address()
    }

    /// The hybrid address (version 0x01) of the same key: the primary address of a new pool account.
    #[must_use]
    pub fn hybrid_address(&self) -> Address {
        self.hybrid().address()
    }

    /// Builds a key from a secret held by the caller (tests).
    #[must_use]
    pub fn from_secret(secret: [u8; 32]) -> PoolKey {
        PoolKey { secret: Zeroizing::new(secret) }
    }
}

/// Which account a new key file holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyKind {
    /// The hybrid (quantum-resistant) account is the primary one: the seed is the account 0 secret of a new 24-word recovery phrase,
    /// which is written to a second file so that a wallet can import the account.
    Hybrid,
    /// A classical Ed25519 account (address version 0x00) from a raw random seed, as before. No phrase.
    Classical,
}

/// What `generate` made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Generated {
    /// The hybrid address (version 0x01) of the key: the pool address of a hybrid key.
    pub hybrid_address: String,
    /// The classical address (version 0x00) of the same key: the pool address of a classical key.
    pub classical_address: String,
    /// Where the recovery phrase was written (hybrid only).
    pub phrase_path: Option<PathBuf>,
}

/// The path of the recovery phrase file next to a key file: the key file name with `.phrase` appended.
#[must_use]
pub fn phrase_path(key_path: &Path) -> PathBuf {
    let mut name = key_path.as_os_str().to_owned();
    name.push(".phrase");
    PathBuf::from(name)
}

const HARDENED: u32 = 0x8000_0000;

fn hmac512(key: &[u8], parts: &[&[u8]]) -> anyhow::Result<Zeroizing<Vec<u8>>> {
    let mut mac = Hmac::<Sha512>::new_from_slice(key).map_err(|_| anyhow::anyhow!("hmac key"))?;
    for p in parts {
        mac.update(p);
    }
    Ok(Zeroizing::new(mac.finalize().into_bytes().to_vec()))
}

/// SLIP-0010 hardened derivation of an Ed25519 key, the same as the wallets (`m/44'/C'/0'/0'/i'`).
fn slip10(seed: &[u8], path: &[u32]) -> anyhow::Result<Zeroizing<[u8; 32]>> {
    let mut node = hmac512(b"ed25519 seed", &[seed])?;
    for index in path {
        let i = (index | HARDENED).to_be_bytes();
        node = hmac512(&node[32..], &[&[0u8], &node[..32], &i])?;
    }
    let mut key = Zeroizing::new([0u8; 32]);
    key.copy_from_slice(&node[..32]);
    Ok(key)
}

/// The Ed25519 secret of account `index` of a recovery phrase on a network, as the wallets derive it.
///
/// # Errors
/// A phrase that is not 24 words of the English list, or a network whose SLIP-0044 coin type is not fixed.
pub fn account_secret(phrase: &str, network: Network, index: u32) -> anyhow::Result<Zeroizing<[u8; 32]>> {
    let Some(coin) = network.coin_type() else { bail!("the mainnet SLIP-0044 coin type is not registered yet (D-13)") };
    let normal = phrase.split_whitespace().map(str::to_lowercase).collect::<Vec<_>>().join(" ");
    let mnemonic = Mnemonic::parse_in(Language::English, &normal).context("not a valid recovery phrase")?;
    ensure!(mnemonic.word_count() == 24, "not a valid 24-word recovery phrase");
    let seed = Zeroizing::new(mnemonic.to_seed(""));
    slip10(seed.as_ref(), &[44, coin, 0, 0, index])
}

fn create_new_owner_only(path: &Path) -> anyhow::Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    match options.open(path) {
        Ok(f) => Ok(f),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            bail!("{} exists: not overwriting a key", path.display())
        }
        Err(e) => Err(e).with_context(|| format!("creating {}", path.display())),
    }
}

fn random_32() -> anyhow::Result<Zeroizing<[u8; 32]>> {
    let mut bytes = Zeroizing::new([0u8; 32]);
    rand::rngs::SysRng
        .try_fill_bytes(&mut bytes[..])
        .map_err(|_| anyhow::anyhow!("the operating system random number generator failed"))?;
    Ok(bytes)
}

/// Writes a new key file (owner-only on Unix), refusing to overwrite one, and returns the addresses of the new account.
///
/// A hybrid key (the default of the command) also writes the recovery phrase to `<out>.phrase` (owner-only, never printed): the wallets
/// import that phrase and show the same hybrid address, and the same phrase gives the classical address of the same key. Nothing is
/// written if either file exists already.
///
/// # Errors
/// An existing file, or a write failure.
pub fn generate(path: &Path, network: Network, kind: KeyKind) -> anyhow::Result<Generated> {
    let phrase_file = phrase_path(path);
    let (secret, phrase) = match kind {
        KeyKind::Classical => (random_32()?, None),
        KeyKind::Hybrid => {
            let entropy = random_32()?;
            let mnemonic = Mnemonic::from_entropy_in(Language::English, entropy.as_ref()).context("recovery phrase")?;
            let phrase = Zeroizing::new(mnemonic.to_string());
            (account_secret(&phrase, network, 0)?, Some(phrase))
        }
    };
    if kind == KeyKind::Hybrid {
        ensure!(!phrase_file.exists(), "{} exists: not overwriting a key", phrase_file.display());
    }
    let text = Zeroizing::new(format!("{}\n", hex::encode(*secret)));
    let mut key_file = create_new_owner_only(path)?;
    if let Some(phrase) = &phrase {
        let outcome = create_new_owner_only(&phrase_file).and_then(|mut f| {
            let body = Zeroizing::new(format!("{}\n", phrase.as_str()));
            f.write_all(body.as_bytes())?;
            f.sync_all()?;
            Ok(())
        });
        if let Err(e) = outcome {
            // Leave nothing half made: the key file just created is still empty.
            drop(key_file);
            let _ = std::fs::remove_file(path);
            return Err(e);
        }
    }
    key_file.write_all(text.as_bytes())?;
    key_file.sync_all()?;
    let key = PoolKey::from_secret(*secret);
    Ok(Generated {
        hybrid_address: key.hybrid_address().encode(network).context("encoding the address")?,
        classical_address: key.address().encode(network).context("encoding the address")?,
        phrase_path: phrase.map(|_| phrase_file),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_key_file_text_is_parsed_strictly() {
        let hex64 = "ab".repeat(32);
        assert_eq!(*parse_secret(&format!("  {hex64}\n")).unwrap(), [0xab; 32]);
        assert_eq!(*parse_secret(&format!("{} {}", &hex64[..32], &hex64[32..])).unwrap(), [0xab; 32]);
        assert!(parse_secret("").is_err());
        assert!(parse_secret(&"ab".repeat(31)).is_err());
        assert!(parse_secret(&"zz".repeat(32)).is_err());
        assert!(parse_secret(&"ab".repeat(33)).is_err());
    }

    #[test]
    fn a_classical_key_is_read_back_and_never_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pool.key");
        let made = generate(&path, Network::Devnet, KeyKind::Classical).unwrap();
        let key = PoolKey::read(&path).unwrap();
        assert_eq!(key.address().encode(Network::Devnet).unwrap(), made.classical_address);
        assert!(made.classical_address.starts_with("dswnm1"));
        assert_eq!(made.phrase_path, None);
        assert!(!phrase_path(&path).exists(), "a classical key has no recovery phrase");
        assert!(generate(&path, Network::Devnet, KeyKind::Classical).is_err());
        assert!(generate(&path, Network::Devnet, KeyKind::Hybrid).is_err());
        // The secret never shows in a debug print.
        let shown = format!("{key:?}");
        assert!(!shown.contains(&std::fs::read_to_string(&path).unwrap().trim().to_string()));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
            assert!(PoolKey::read(&path).is_err());
        }
    }

    #[test]
    fn the_wallet_derivation_vector() {
        // The phrase of the wallets' shared vectors (packages/wallet and the desktop core): account 0 and 1 of the devnet.
        let phrase = format!("{}art", "abandon ".repeat(23));
        let k0 = KeyPair::from_secret(&account_secret(&phrase, Network::Devnet, 0).unwrap());
        assert_eq!(k0.address().encode(Network::Devnet).unwrap(), "dswnm1qrtxmdy6kquvpzhssh0alzatcq4yynvweyeqldjn");
        let k1 = KeyPair::from_secret(&account_secret(&phrase, Network::Devnet, 1).unwrap());
        assert_eq!(k1.address().encode(Network::Devnet).unwrap(), "dswnm1qp02l6w7c309spe8jstl656e8acfdy0ynv5eklm7");
        // The mainnet path is m/44'/1000000'/0'/0'/i' (ADR 0159): other keys than the test networks', and the same in the wallets.
        let m0 = KeyPair::from_secret(&account_secret(&phrase, Network::Mainnet, 0).unwrap());
        assert_ne!(m0.public_key(), k0.public_key());
        assert_eq!(m0.address().encode(Network::Mainnet).unwrap(), "swnm1qqla7s8alywljd5cr9yvsugfcdvzhumjqcnhv6yc");
        assert!(account_secret(&format!("{}about", "abandon ".repeat(11)), Network::Devnet, 0).is_err(), "12 words");
        // Case and spacing do not matter, as in the wallets.
        assert_eq!(
            *account_secret(&format!("  {}  ", phrase.to_uppercase()), Network::Devnet, 0).unwrap(),
            *account_secret(&phrase, Network::Devnet, 0).unwrap()
        );
    }

    #[test]
    fn a_hybrid_key_writes_the_seed_and_the_recovery_phrase_a_wallet_can_import() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pool.key");
        let made = generate(&path, Network::Devnet, KeyKind::Hybrid).unwrap();
        let phrase_file = phrase_path(&path);
        assert_eq!(made.phrase_path.as_deref(), Some(phrase_file.as_path()));
        assert_eq!(phrase_file.file_name().unwrap(), "pool.key.phrase");
        let phrase = std::fs::read_to_string(&phrase_file).unwrap();
        assert_eq!(phrase.trim().split(' ').count(), 24);
        // The wallet derives the very same seed from that phrase.
        let from_phrase = account_secret(&phrase, Network::Devnet, 0).unwrap();
        let key = PoolKey::read(&path).unwrap();
        assert_eq!(*from_phrase, *parse_secret(&std::fs::read_to_string(&path).unwrap()).unwrap());
        // The printed pool address is the version 0x01 address of the hybrid key of that seed.
        let expected =
            swanomaly_primitives::Address::from_auth_key(&HybridKeyPair::from_ed25519_seed(&from_phrase).public_key());
        assert_eq!(made.hybrid_address, expected.encode(Network::Devnet).unwrap());
        assert_eq!(key.hybrid_address(), expected);
        assert_eq!(expected.0[0], 0x01);
        assert_eq!(key.address().0[0], 0x00);
        assert_eq!(made.classical_address, key.address().encode(Network::Devnet).unwrap());
        assert_ne!(made.hybrid_address, made.classical_address);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
            assert_eq!(std::fs::metadata(&phrase_file).unwrap().permissions().mode() & 0o777, 0o600);
        }
        // Neither file is overwritten.
        assert!(generate(&path, Network::Devnet, KeyKind::Hybrid).is_err());
        assert!(generate(&path, Network::Devnet, KeyKind::Classical).is_err());
    }

    #[test]
    fn an_existing_phrase_file_stops_a_hybrid_keygen_before_anything_is_written() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pool.key");
        std::fs::write(phrase_path(&path), "keep me\n").unwrap();
        assert!(generate(&path, Network::Devnet, KeyKind::Hybrid).is_err());
        assert!(!path.exists(), "no key file without its phrase");
        assert_eq!(std::fs::read_to_string(phrase_path(&path)).unwrap(), "keep me\n");
    }

    #[test]
    fn a_hybrid_key_on_mainnet_is_made_from_a_phrase_on_the_mainnet_path() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pool.key");
        let made = generate(&path, Network::Mainnet, KeyKind::Hybrid).unwrap();
        assert!(path.exists() && phrase_path(&path).exists());
        let text = format!("{made:?}");
        assert!(text.contains("swnm1"), "mainnet addresses: {text}");
        // A classical key needs no phrase.
        generate(&dir.path().join("classic.key"), Network::Mainnet, KeyKind::Classical).unwrap();
    }
}
