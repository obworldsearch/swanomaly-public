//! Verification of a transaction signature of either scheme (ADR 0134).
//!
//! The scheme of the signature must equal the scheme of its key. An Ed25519 key needs a valid strict
//! Ed25519 signature. A hybrid key needs **both** a valid strict Ed25519 signature **and** a valid
//! ML-DSA-65 signature under the context `swanomaly/v1/tx-ml-dsa-65`; neither half alone is enough.

use swanomaly_primitives::tags::TX_ML_DSA_65;
use swanomaly_primitives::transaction::{AuthKey, AuthSig};

use crate::{CryptoError, ed25519, mldsa};

/// Checks `signature` over `message` (the transaction id) under `key`.
///
/// # Errors
///
/// [`CryptoError::InvalidSignature`] when the schemes differ or a required half does not verify;
/// [`CryptoError::InvalidPublicKey`] when the Ed25519 half of the key is malformed.
pub fn verify(key: &AuthKey, message: &[u8], signature: &AuthSig) -> Result<(), CryptoError> {
    match (key, signature) {
        (AuthKey::Ed25519(k), AuthSig::Ed25519(s)) => ed25519::verify_strict(k, message, s),
        (AuthKey::Hybrid { ed25519: k, ml_dsa_65: pk }, AuthSig::Hybrid { ed25519: s, ml_dsa_65: ps }) => {
            ed25519::verify_strict(k, message, s)?;
            mldsa::verify(pk, message, TX_ML_DSA_65.as_bytes(), ps)
        }
        _ => Err(CryptoError::InvalidSignature),
    }
}

/// Hash context of the ML-DSA-65 wallet seed (ADR 0134, decision D5): the seed is derived from the
/// Ed25519 seed of the same account, so one recovery phrase gives both keys.
pub const WALLET_ML_DSA_SEED_CONTEXT: &str = "swanomaly/v1/wallet/ml-dsa-65";

/// A hybrid account key pair: an Ed25519 key and an ML-DSA-65 key (ADR 0134). Each secret sits in its own heap allocation (the
/// Ed25519 `SigningKey` in a `Box`, which wipes itself on drop through the `zeroize` feature of `ed25519-dalek`; the ML-DSA-65 key as
/// described in [`mldsa`]), so moving the pair moves pointers, never secrets, and dropping it overwrites both with zeros. Not wiped,
/// because the libraries do not allow it: their own stack temporaries (`libcrux-ml-dsa` keeps working copies of its secret vectors and
/// does not zeroize them) and the by-value seed copies made while a key is built from a seed. The pair has no `Debug`: nothing prints it.
pub struct HybridKeyPair {
    ed25519: ed25519::KeyPair,
    ml_dsa: mldsa::KeyPair,
}

impl HybridKeyPair {
    /// The key pair of an account from its Ed25519 seed (the SLIP-0010 node of the recovery phrase):
    /// the ML-DSA-65 seed is `BLAKE3 derive_key("swanomaly/v1/wallet/ml-dsa-65", ed25519_seed)`.
    #[must_use]
    pub fn from_ed25519_seed(seed: &[u8; 32]) -> HybridKeyPair {
        let ml_seed = zeroize::Zeroizing::new(swanomaly_primitives::tagged_hash(WALLET_ML_DSA_SEED_CONTEXT, seed));
        HybridKeyPair { ed25519: ed25519::KeyPair::from_secret(seed), ml_dsa: mldsa::KeyPair::from_seed(&ml_seed) }
    }

    /// The public key, as it appears in a signature record and in a multisig policy.
    #[must_use]
    pub fn public_key(&self) -> AuthKey {
        AuthKey::Hybrid {
            ed25519: self.ed25519.public_key(),
            ml_dsa_65: alloc::boxed::Box::new(self.ml_dsa.public_key()),
        }
    }

    /// Address of this key (version 0x01).
    #[must_use]
    pub fn address(&self) -> swanomaly_primitives::Address {
        swanomaly_primitives::Address::from_auth_key(&self.public_key())
    }

    /// Hybrid signature over `message` (the transaction id): the ML-DSA half is hedged with `rng`.
    ///
    /// # Errors
    ///
    /// As [`mldsa::KeyPair::sign`].
    pub fn sign<R: rand_core::CryptoRng + ?Sized>(&self, message: &[u8], rng: &mut R) -> Result<AuthSig, CryptoError> {
        let ml = self.ml_dsa.sign(message, TX_ML_DSA_65.as_bytes(), rng)?;
        Ok(AuthSig::Hybrid { ed25519: self.ed25519.sign(message), ml_dsa_65: alloc::boxed::Box::new(ml) })
    }

    /// Deterministic hybrid signature (zero ML-DSA randomness): for tests and golden vectors.
    ///
    /// # Errors
    ///
    /// As [`mldsa::KeyPair::sign`].
    pub fn sign_deterministic(&self, message: &[u8]) -> Result<AuthSig, CryptoError> {
        let ml = self.ml_dsa.sign_deterministic(message, TX_ML_DSA_65.as_bytes())?;
        Ok(AuthSig::Hybrid { ed25519: self.ed25519.sign(message), ml_dsa_65: alloc::boxed::Box::new(ml) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MSG: [u8; 32] = [9; 32];

    fn pair() -> HybridKeyPair {
        HybridKeyPair::from_ed25519_seed(&[7; 32])
    }

    #[test]
    fn hybrid_signature_verifies() {
        let kp = pair();
        let sig = kp.sign_deterministic(&MSG).unwrap();
        assert_eq!(verify(&kp.public_key(), &MSG, &sig), Ok(()));
    }

    #[test]
    fn ed25519_signature_verifies() {
        let ed = ed25519::KeyPair::from_secret(&[7; 32]);
        let sig = AuthSig::Ed25519(ed.sign(&MSG));
        assert_eq!(verify(&AuthKey::Ed25519(ed.public_key()), &MSG, &sig), Ok(()));
    }

    #[test]
    fn a_hybrid_signature_cannot_be_stripped_to_its_ed25519_half() {
        let kp = pair();
        let AuthSig::Hybrid { ed25519: half, .. } = kp.sign_deterministic(&MSG).unwrap() else { panic!() };
        // The Ed25519 half alone, against the hybrid key: scheme mismatch.
        assert_eq!(verify(&kp.public_key(), &MSG, &AuthSig::Ed25519(half)), Err(CryptoError::InvalidSignature));
        // The Ed25519 half presented under the bare Ed25519 key: valid for that key, but that key is
        // a different account (address version 0x00), not the hybrid account.
        let AuthKey::Hybrid { ed25519: k, .. } = kp.public_key() else { panic!() };
        assert_eq!(verify(&AuthKey::Ed25519(k), &MSG, &AuthSig::Ed25519(half)), Ok(()));
        assert_ne!(
            swanomaly_primitives::Address::from_auth_key(&AuthKey::Ed25519(k)),
            kp.address(),
            "the bare Ed25519 key is another account"
        );
    }

    #[test]
    fn both_halves_are_required() {
        let kp = pair();
        let AuthSig::Hybrid { ed25519, ml_dsa_65 } = kp.sign_deterministic(&MSG).unwrap() else { panic!() };
        let mut bad_ed = ed25519;
        bad_ed[3] ^= 1;
        let mut bad_ml = ml_dsa_65.clone();
        bad_ml[200] ^= 1;
        let key = kp.public_key();
        let only_ml_valid = AuthSig::Hybrid { ed25519: bad_ed, ml_dsa_65: ml_dsa_65.clone() };
        let only_ed_valid = AuthSig::Hybrid { ed25519, ml_dsa_65: bad_ml };
        assert_eq!(verify(&key, &MSG, &only_ml_valid), Err(CryptoError::InvalidSignature));
        assert_eq!(verify(&key, &MSG, &only_ed_valid), Err(CryptoError::InvalidSignature));
    }

    #[test]
    fn a_signature_under_another_hybrid_key_is_rejected() {
        let sig = pair().sign_deterministic(&MSG).unwrap();
        let other = HybridKeyPair::from_ed25519_seed(&[8; 32]);
        assert_eq!(verify(&other.public_key(), &MSG, &sig), Err(CryptoError::InvalidSignature));
        // Same Ed25519 half, another ML-DSA half.
        let (AuthKey::Hybrid { ed25519: e1, .. }, AuthKey::Hybrid { ml_dsa_65: m2, .. }) =
            (pair().public_key(), other.public_key())
        else {
            panic!()
        };
        let mixed = AuthKey::Hybrid { ed25519: e1, ml_dsa_65: m2 };
        assert_eq!(verify(&mixed, &MSG, &sig), Err(CryptoError::InvalidSignature));
    }

    #[test]
    fn the_signature_is_bound_to_the_message_and_the_context() {
        let kp = pair();
        let sig = kp.sign_deterministic(&MSG).unwrap();
        assert!(verify(&kp.public_key(), &[10; 32], &sig).is_err());
        // An ML-DSA signature made under another context does not verify as a transaction signature.
        let ml = mldsa::KeyPair::from_seed(&zeroize::Zeroizing::new(swanomaly_primitives::tagged_hash(
            WALLET_ML_DSA_SEED_CONTEXT,
            &[7; 32],
        )));
        let wrong = ml.sign_deterministic(&MSG, b"another-context").unwrap();
        let AuthSig::Hybrid { ed25519, .. } = sig else { panic!() };
        let forged = AuthSig::Hybrid { ed25519, ml_dsa_65: alloc::boxed::Box::new(wrong) };
        assert!(verify(&kp.public_key(), &MSG, &forged).is_err());
    }

    #[test]
    fn schemes_must_match() {
        let kp = pair();
        let ed = ed25519::KeyPair::from_secret(&[7; 32]);
        let hybrid_sig = kp.sign_deterministic(&MSG).unwrap();
        assert!(verify(&AuthKey::Ed25519(ed.public_key()), &MSG, &hybrid_sig).is_err());
    }

    #[test]
    fn one_seed_gives_both_keys_and_a_version_1_address() {
        let a = pair();
        let b = pair();
        assert_eq!(a.public_key(), b.public_key());
        assert_eq!(a.address().0[0], 0x01);
        assert_eq!(a.sign_deterministic(&MSG).unwrap(), b.sign_deterministic(&MSG).unwrap());
    }

    /// Shared with `@swanomaly/wallet` (packages/wallet/test/hybrid.test.ts): the same seeds, the same
    /// transfer, the deterministic hybrid signature. The signed bytes are 5 KB, so the vector pins the
    /// address, the id, the length and a tagged hash of every byte.
    #[test]
    fn wallet_hybrid_cross_vector() {
        use swanomaly_primitives::Network;
        use swanomaly_primitives::transaction::{KeySignature, SignedTransaction, Transaction, TxKind};
        let kp = pair();
        let to = ed25519::KeyPair::from_secret(&[9; 32]).address();
        let tx = Transaction {
            chain_id: 3,
            sender: kp.address(),
            nonce: 5,
            fee: 1_230,
            kind: TxKind::Transfer { to, amount: 123_456_789, memo: b"hi".to_vec() },
        };
        let id = tx.id().unwrap();
        let signature = kp.sign_deterministic(&id).unwrap();
        let stx =
            SignedTransaction { tx, signatures: vec![KeySignature { key_index: 0, key: kp.public_key(), signature }] };
        let raw = swanomaly_primitives::hash::encode(&stx).unwrap();
        let got = alloc::format!(
            "{} {} {} {}",
            kp.address().encode(Network::Devnet).unwrap(),
            hex::encode(id),
            raw.len(),
            hex::encode(swanomaly_primitives::tagged_hash("test/hybrid-vector", &raw))
        );
        assert_eq!(got, HYBRID_WALLET_VECTOR);
    }

    const HYBRID_WALLET_VECTOR: &str = "dswnm1q8c08zph7683rfnmxvvyflfft89gvfk9x52zhaxh fa2a25e07d45e8667998017ac7e14685be46c70dadfd89bad755fd3f7a9861f1 5441 b508031bb9f7d91c6b98ecdda5b58f77656de6d4f7f65dd354074d1e977f052b";

    /// Shared with `@swanomaly/wallet` (packages/wallet/test/conversion.test.ts): the two transactions that
    /// convert an Ed25519 account to a hybrid key, signed deterministically. Pins the id, the length and a
    /// tagged hash of every byte of each.
    #[test]
    fn wallet_conversion_cross_vector() {
        use swanomaly_primitives::transaction::{
            AuthSig, KeySignature, MultisigPolicy, SignedTransaction, Transaction, TxKind,
        };
        let own = ed25519::KeyPair::from_secret(&[7; 32]);
        let hy = pair();
        let create = MultisigPolicy {
            threshold: 2,
            keys: vec![AuthKey::Ed25519(own.public_key()), hy.public_key()],
            required: vec![],
        };
        let update = MultisigPolicy { threshold: 1, keys: vec![hy.public_key()], required: vec![] };
        let one = |nonce: u64, kind: TxKind, indexes: &[(u8, bool)]| {
            let tx = Transaction { chain_id: 3, sender: own.address(), nonce, fee: 1_230, kind };
            let id = tx.id().unwrap();
            let signatures = indexes
                .iter()
                .map(|&(key_index, hybrid)| {
                    if hybrid {
                        KeySignature { key_index, key: hy.public_key(), signature: hy.sign_deterministic(&id).unwrap() }
                    } else {
                        KeySignature {
                            key_index,
                            key: AuthKey::Ed25519(own.public_key()),
                            signature: AuthSig::Ed25519(own.sign(&id)),
                        }
                    }
                })
                .collect();
            let raw = swanomaly_primitives::hash::encode(&SignedTransaction { tx, signatures }).unwrap();
            alloc::format!(
                "{} {} {}",
                hex::encode(id),
                raw.len(),
                hex::encode(swanomaly_primitives::tagged_hash("test/conversion-vector", &raw))
            )
        };
        let got = alloc::format!(
            "{}|{}",
            one(0, TxKind::MultisigCreate { policy: create }, &[(0, false), (1, true)]),
            one(1, TxKind::MultisigUpdate { policy: update }, &[(0, false), (1, true)])
        );
        assert_eq!(got, CONVERSION_VECTOR);
    }

    const CONVERSION_VECTOR: &str = "f7b12bb4df512836344e16ab9fe88a7b07f82da643032289ef047d218a7cd0cc 7532 d07253aec0a8c84e5f7c424967f89edd3cb2582efc7cff908350732824e0bcd5|74287f13d967306aa7ac85d205059c06671a3633ae5d3bd568af36389e6f43d4 7499 7a5c048ca033ed3279ce243c0d164561a080ecd48bf9d8139147d178e39c1a54";
}
