//! Linking a testnet address to a mainnet address (ADR 0087 section F, ADR 0147).
//!
//! The testnet program pays on mainnet, so a testnet address says which mainnet address is to be paid by signing a short message
//! with its own key. The message is a hash under its own tag, never a transaction id, so the signature can mean nothing else:
//! `tagged_hash("swanomaly/v1/testnet-link", "<testnet address>\n<mainnet address>")`. A hybrid address signs with both halves
//! (Ed25519 and ML-DSA-65), a classical address with Ed25519. Anyone can check a claim with no secret.

use serde::{Deserialize, Serialize};
use swanomaly_crypto::auth;
use swanomaly_primitives::hash::tagged_hash;
use swanomaly_primitives::transaction::{AuthKey, AuthSig, ML_DSA_65_PUBLIC_KEY_LEN, ML_DSA_65_SIGNATURE_LEN};
use swanomaly_primitives::{Address, Network};

use crate::wallet::{account_secret, hybrid_of};

/// Hash tag of the signed message.
pub const LINK_TAG: &str = "swanomaly/v1/testnet-link";

/// A signed link. Plain JSON: public data only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Claim {
    /// The testnet address that earned the points.
    pub testnet_address: String,
    /// The mainnet address to be paid.
    pub mainnet_address: String,
    /// Public key of the testnet address, hex: Ed25519 (32 bytes), then for a hybrid address the ML-DSA-65 key (1,952 bytes).
    pub public_key: String,
    /// Signature, hex: Ed25519 (64 bytes), then for a hybrid address the ML-DSA-65 signature (3,309 bytes).
    pub signature: String,
}

/// Why a claim was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkError {
    /// An address is malformed or on the wrong network.
    Address(String),
    /// The two addresses are the same string, or the testnet one is not a testnet address.
    Same,
    /// The key or signature is not hex of the right length.
    Encoding,
    /// The key does not belong to the testnet address.
    KeyMismatch,
    /// The signature does not verify.
    Signature,
    /// Signing failed or the phrase is bad.
    Wallet(String),
}

impl std::fmt::Display for LinkError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LinkError::Address(m) => write!(f, "address: {m}"),
            LinkError::Same => write!(f, "the two addresses must differ"),
            LinkError::Encoding => write!(f, "key or signature is not valid hex of the expected length"),
            LinkError::KeyMismatch => write!(f, "the key does not belong to the testnet address"),
            LinkError::Signature => write!(f, "the signature does not verify"),
            LinkError::Wallet(m) => write!(f, "{m}"),
        }
    }
}

impl std::error::Error for LinkError {}

/// The 32-byte message a link signs.
#[must_use]
pub fn link_message(testnet: &str, mainnet: &str) -> [u8; 32] {
    tagged_hash(LINK_TAG, format!("{testnet}\n{mainnet}").as_bytes())
}

fn check_addresses(testnet: &str, mainnet: &str) -> Result<Address, LinkError> {
    let t =
        Address::decode(testnet, Network::Testnet).map_err(|e| LinkError::Address(format!("testnet address: {e}")))?;
    Address::decode(mainnet, Network::Mainnet).map_err(|e| LinkError::Address(format!("mainnet address: {e}")))?;
    if testnet == mainnet {
        return Err(LinkError::Same);
    }
    Ok(t)
}

/// Signs the link of account `index` of a recovery phrase (the hybrid account, or with `classic` the Ed25519 one) to `mainnet`.
///
/// # Errors
/// A bad phrase or mainnet address, or a signing failure.
pub fn sign_claim(phrase: &str, index: u32, classic: bool, mainnet: &str) -> Result<Claim, LinkError> {
    let secret = account_secret(phrase, Network::Testnet, index).map_err(|e| LinkError::Wallet(e.to_string()))?;
    sign_with_secret(&secret, classic, mainnet)
}

/// Signs the link of the account whose testnet address is `wallet_address` (the address mining pays to): the hybrid account when it
/// is the hybrid address, the Ed25519 account when it is the classical one (also after its conversion on chain: the Ed25519 key
/// still proves the address).
///
/// # Errors
/// The address is neither of the two addresses of this key, or as [`sign_claim`].
pub fn claim_for_address(secret: &[u8; 32], wallet_address: &str, mainnet: &str) -> Result<Claim, LinkError> {
    let enc = |a: Address| a.encode(Network::Testnet).map_err(|e| LinkError::Address(e.to_string()));
    let hybrid = enc(hybrid_of(secret).address())?;
    let classical =
        enc(Address::from_ed25519_public_key(&swanomaly_crypto::ed25519::KeyPair::from_secret(secret).public_key()))?;
    let wallet_address = wallet_address.trim();
    if wallet_address == hybrid {
        sign_with_secret(secret, false, mainnet)
    } else if wallet_address == classical {
        sign_with_secret(secret, true, mainnet)
    } else {
        Err(LinkError::KeyMismatch)
    }
}

fn sign_with_secret(secret: &[u8; 32], classic: bool, mainnet: &str) -> Result<Claim, LinkError> {
    let (address, key, sig) = if classic {
        let pair = swanomaly_crypto::ed25519::KeyPair::from_secret(secret);
        let address = Address::from_ed25519_public_key(&pair.public_key());
        let encoded = address.encode(Network::Testnet).map_err(|e| LinkError::Address(e.to_string()))?;
        let msg = link_message(&encoded, mainnet.trim());
        (encoded, AuthKey::Ed25519(pair.public_key()), AuthSig::Ed25519(pair.sign(&msg)))
    } else {
        let pair = hybrid_of(secret);
        let encoded = pair.address().encode(Network::Testnet).map_err(|e| LinkError::Address(e.to_string()))?;
        let msg = link_message(&encoded, mainnet.trim());
        let sig = pair.sign(&msg, &mut rand::rng()).map_err(|e| LinkError::Wallet(e.to_string()))?;
        (encoded, pair.public_key(), sig)
    };
    check_addresses(&address, mainnet.trim())?;
    let claim = Claim {
        testnet_address: address,
        mainnet_address: mainnet.trim().to_string(),
        public_key: key_hex(&key),
        signature: sig_hex(&sig),
    };
    verify_claim(&claim)?; // never hand out a claim that does not verify
    Ok(claim)
}

fn key_hex(k: &AuthKey) -> String {
    match k {
        AuthKey::Ed25519(e) => hex::encode(e),
        AuthKey::Hybrid { ed25519, ml_dsa_65 } => {
            format!("{}{}", hex::encode(ed25519), hex::encode(ml_dsa_65.as_slice()))
        }
    }
}

fn sig_hex(s: &AuthSig) -> String {
    match s {
        AuthSig::Ed25519(e) => hex::encode(e),
        AuthSig::Hybrid { ed25519, ml_dsa_65 } => {
            format!("{}{}", hex::encode(ed25519), hex::encode(ml_dsa_65.as_slice()))
        }
    }
}

fn parse_key(h: &str) -> Result<AuthKey, LinkError> {
    let b = hex::decode(h).map_err(|_| LinkError::Encoding)?;
    match b.len() {
        32 => Ok(AuthKey::Ed25519(b.as_slice().try_into().map_err(|_| LinkError::Encoding)?)),
        n if n == 32 + ML_DSA_65_PUBLIC_KEY_LEN => {
            let ed: [u8; 32] = b[..32].try_into().map_err(|_| LinkError::Encoding)?;
            let ml: [u8; ML_DSA_65_PUBLIC_KEY_LEN] = b[32..].try_into().map_err(|_| LinkError::Encoding)?;
            Ok(AuthKey::Hybrid { ed25519: ed, ml_dsa_65: Box::new(ml) })
        }
        _ => Err(LinkError::Encoding),
    }
}

fn parse_sig(h: &str) -> Result<AuthSig, LinkError> {
    let b = hex::decode(h).map_err(|_| LinkError::Encoding)?;
    match b.len() {
        64 => Ok(AuthSig::Ed25519(b.as_slice().try_into().map_err(|_| LinkError::Encoding)?)),
        n if n == 64 + ML_DSA_65_SIGNATURE_LEN => {
            let ed: [u8; 64] = b[..64].try_into().map_err(|_| LinkError::Encoding)?;
            let ml: [u8; ML_DSA_65_SIGNATURE_LEN] = b[64..].try_into().map_err(|_| LinkError::Encoding)?;
            Ok(AuthSig::Hybrid { ed25519: ed, ml_dsa_65: Box::new(ml) })
        }
        _ => Err(LinkError::Encoding),
    }
}

/// Checks a claim with no secret: both addresses are valid on their network, the key hashes to the testnet address, and the
/// signature over the link message verifies.
///
/// # Errors
/// The first reason the claim is refused.
pub fn verify_claim(claim: &Claim) -> Result<(), LinkError> {
    let testnet = claim.testnet_address.trim();
    let mainnet = claim.mainnet_address.trim();
    let address = check_addresses(testnet, mainnet)?;
    let key = parse_key(&claim.public_key)?;
    let sig = parse_sig(&claim.signature)?;
    if Address::from_auth_key(&key) != address {
        return Err(LinkError::KeyMismatch);
    }
    auth::verify(&key, &link_message(testnet, mainnet), &sig).map_err(|_| LinkError::Signature)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PHRASE: &str = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon \
                          abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon art";

    fn mainnet(n: u8) -> String {
        Address::from_ed25519_public_key(&[n; 32]).encode(Network::Mainnet).unwrap()
    }

    #[test]
    fn hybrid_and_classic_claims_verify() {
        for classic in [false, true] {
            let c = sign_claim(PHRASE, 0, classic, &mainnet(1)).unwrap();
            assert!(c.testnet_address.starts_with("tswnm1"));
            assert_eq!(c.public_key.len(), if classic { 64 } else { 2 * (32 + ML_DSA_65_PUBLIC_KEY_LEN) });
            verify_claim(&c).unwrap();
        }
    }

    #[test]
    fn the_signature_covers_both_addresses() {
        let c = sign_claim(PHRASE, 0, false, &mainnet(1)).unwrap();
        let mut other = c.clone();
        other.mainnet_address = mainnet(2); // someone redirects the payout
        assert_eq!(verify_claim(&other), Err(LinkError::Signature));
        let d = sign_claim(PHRASE, 1, false, &mainnet(1)).unwrap();
        let mut swapped = c.clone();
        swapped.testnet_address = d.testnet_address; // another testnet address with this signature
        assert_eq!(verify_claim(&swapped), Err(LinkError::KeyMismatch));
    }

    #[test]
    fn damaged_claims_are_refused() {
        let c = sign_claim(PHRASE, 0, false, &mainnet(1)).unwrap();
        let mut bad = c.clone();
        let mut s = bad.signature.into_bytes();
        s[10] = if s[10] == b'0' { b'1' } else { b'0' };
        bad.signature = String::from_utf8(s).unwrap();
        assert_eq!(verify_claim(&bad), Err(LinkError::Signature));
        let mut short = c.clone();
        short.signature.truncate(100);
        assert_eq!(verify_claim(&short), Err(LinkError::Encoding));
        // an Ed25519 signature alone does not stand for a hybrid key
        let mut half = c.clone();
        half.signature.truncate(128);
        assert_eq!(verify_claim(&half), Err(LinkError::Signature));
    }

    #[test]
    fn wrong_networks_and_same_address_are_refused() {
        let t = sign_claim(PHRASE, 0, false, &mainnet(1)).unwrap().testnet_address;
        assert!(
            matches!(sign_claim(PHRASE, 0, false, &t), Err(LinkError::Address(_))),
            "a testnet address is not a mainnet address"
        );
        assert!(matches!(sign_claim(PHRASE, 0, false, "swnm1notanaddress"), Err(LinkError::Address(_))));
        assert!(matches!(sign_claim("not a phrase", 0, false, &mainnet(1)), Err(LinkError::Wallet(_))));
    }

    #[test]
    fn the_wallet_address_picks_the_account() {
        let secret = account_secret(PHRASE, Network::Testnet, 0).unwrap();
        let hybrid = hybrid_of(&secret).address().encode(Network::Testnet).unwrap();
        let classical =
            Address::from_ed25519_public_key(&swanomaly_crypto::ed25519::KeyPair::from_secret(&secret).public_key())
                .encode(Network::Testnet)
                .unwrap();
        for address in [&hybrid, &classical] {
            let c = claim_for_address(&secret, address, &mainnet(3)).unwrap();
            assert_eq!(&c.testnet_address, address);
            verify_claim(&c).unwrap();
        }
        let other = account_secret(PHRASE, Network::Testnet, 1).unwrap();
        assert_eq!(claim_for_address(&other, &hybrid, &mainnet(3)), Err(LinkError::KeyMismatch));
    }

    #[test]
    fn the_message_is_domain_separated() {
        let m = link_message("a", "b");
        assert_ne!(m, link_message("a", "c"));
        assert_ne!(m, tagged_hash("swanomaly/v1/other", b"a\nb"));
    }
}
