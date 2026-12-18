//! Ed25519 user signatures with strict verification (§6.2): RFC 8032 signatures, rejecting
//! non-canonical encodings and small-order keys.

use alloc::boxed::Box;

use ed25519_dalek::{Signer, SigningKey, VerifyingKey};
use zeroize::Zeroizing;

use swanomaly_primitives::Address;

use crate::error::CryptoError;

/// Checks that `public_key` is a canonical encoding of a point that is not of small order.
pub fn check_public_key(public_key: &[u8; 32]) -> Result<VerifyingKey, CryptoError> {
    let vk = VerifyingKey::from_bytes(public_key).map_err(|_| CryptoError::InvalidPublicKey)?;
    if vk.to_edwards().compress().to_bytes() != *public_key || vk.is_weak() {
        return Err(CryptoError::InvalidPublicKey);
    }
    Ok(vk)
}

/// Strict Ed25519 verification (§6.2).
pub fn verify_strict(public_key: &[u8; 32], message: &[u8], signature: &[u8; 64]) -> Result<(), CryptoError> {
    let vk = check_public_key(public_key)?;
    let sig = ed25519_dalek::Signature::from_bytes(signature);
    vk.verify_strict(message, &sig).map_err(|_| CryptoError::InvalidSignature)
}

/// An Ed25519 key pair. The `SigningKey` is boxed, so that moving the pair does not copy the secret; `ed25519-dalek` (with its
/// `zeroize` feature) overwrites it on drop and wipes its own expanded key after each signature. The 32-byte seed copy made while the
/// key is built (`SigningKey::from_bytes`) is the library's by-value argument and is not tracked.
pub struct KeyPair {
    signing: Box<SigningKey>,
}

impl KeyPair {
    /// From a 32-byte secret seed (RFC 8032).
    #[must_use]
    pub fn from_secret(secret: &[u8; 32]) -> KeyPair {
        KeyPair { signing: Box::new(SigningKey::from_bytes(secret)) }
    }

    /// Fresh key pair from a cryptographically secure RNG.
    pub fn generate<R: rand_core::CryptoRng + ?Sized>(rng: &mut R) -> KeyPair {
        let mut secret = Zeroizing::new([0u8; 32]);
        rng.fill_bytes(secret.as_mut());
        KeyPair::from_secret(&secret)
    }

    /// Public key bytes.
    #[must_use]
    pub fn public_key(&self) -> [u8; 32] {
        self.signing.verifying_key().to_bytes()
    }

    /// Address of this key (§6.3).
    #[must_use]
    pub fn address(&self) -> Address {
        Address::from_ed25519_public_key(&self.public_key())
    }

    /// Signs a message.
    #[must_use]
    pub fn sign(&self, message: &[u8]) -> [u8; 64] {
        self.signing.sign(message).to_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The wallet vectors shared with `@swanomaly/wallet` (packages/wallet/test): a key, its devnet
    /// address, and a signed Transfer (Borsh bytes and id). The TypeScript wallet must produce the
    /// same bytes.
    #[test]
    fn wallet_cross_vectors() {
        use swanomaly_primitives::Network;
        use swanomaly_primitives::transaction::{KeySignature, SignedTransaction, Transaction, TxKind};
        let kp = KeyPair::from_secret(&[7; 32]);
        let to = KeyPair::from_secret(&[9; 32]).address();
        let tx = Transaction {
            chain_id: 3,
            sender: kp.address(),
            nonce: 5,
            fee: 1_230,
            kind: TxKind::Transfer { to, amount: 123_456_789, memo: b"hi".to_vec() },
        };
        let id = tx.id().unwrap();
        let stx = SignedTransaction { tx, signatures: vec![KeySignature::ed25519(0, kp.public_key(), kp.sign(&id))] };
        let raw = swanomaly_primitives::hash::encode(&stx).unwrap();
        let got = format!(
            "{} {} {} {} {}",
            hex::encode(kp.public_key()),
            kp.address().encode(Network::Devnet).unwrap(),
            to.encode(Network::Devnet).unwrap(),
            hex::encode(id),
            hex::encode(raw)
        );
        assert_eq!(got, WALLET_VECTORS);
    }

    const WALLET_VECTORS: &str = "ea4a6c63e29c520abef5507b132ec5f9954776aebebe7b92421eea691446d22c dswnm1qzn5rypcujnzjhzkqj2dv77h90p462sa9stkgdqk dswnm1qrfmx8q3ssj6ue7q3jh50dmdf30p6asg3qywmm7q 4be264041112c3bb3f43f1f533b0c321e0adb1f70fa28c1932329f1ad3bf810b 0300000000a7419038e4a6295c560494d67bd72bc35d2a1d2c0500000000000000ce040000000000000000d3b31c118425ae67c08caf47b76d4c5e1d76088815cd5b0700000000020000006869010000000000ea4a6c63e29c520abef5507b132ec5f9954776aebebe7b92421eea691446d22c00ae1d96b1e285783d47f20bdb3ed81891d18d8794348370183452a3f764c2d29c24330b825cfec5bb11640986ec3bad8dffe1fc63849d407fdea6c0509dbae504";

    fn h32(s: &str) -> [u8; 32] {
        hex::decode(s).unwrap().try_into().unwrap()
    }

    #[test]
    fn rfc8032_test_1() {
        let kp = KeyPair::from_secret(&h32("9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60"));
        assert_eq!(hex::encode(kp.public_key()), "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a");
        let sig = kp.sign(b"");
        assert_eq!(
            hex::encode(sig),
            "e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e065224901555fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b"
        );
        verify_strict(&kp.public_key(), b"", &sig).unwrap();
    }

    #[test]
    fn rfc8032_test_2() {
        let kp = KeyPair::from_secret(&h32("4ccd089b28ff96da9db6c346ec114e0f5b8a319f35aba624da8cf6ed4fb8a6fb"));
        assert_eq!(hex::encode(kp.public_key()), "3d4017c3e843895a92b70aa74d1b7ebc9c982ccf2ec4968cc0cd55f12af4660c");
        let sig = kp.sign(&[0x72]);
        assert_eq!(
            hex::encode(sig),
            "92a009a9f0d4cab8720e820b5f642540a2b27b5416503f8fb3762223ebdb69da085ac1e43e15996e458f3613d0f11d8c387b2eaeb4302aeeb00d291612bb0c00"
        );
    }

    #[test]
    fn wrong_message_fails() {
        let kp = KeyPair::from_secret(&[7; 32]);
        let sig = kp.sign(b"a");
        assert_eq!(verify_strict(&kp.public_key(), b"b", &sig), Err(CryptoError::InvalidSignature));
    }

    #[test]
    fn small_order_keys_are_rejected() {
        // The identity point (y = 1) has order 1.
        let mut identity = [0u8; 32];
        identity[0] = 1;
        assert_eq!(check_public_key(&identity).err(), Some(CryptoError::InvalidPublicKey));
        // A point of order 2 (y = -1).
        let order2 = h32("ecffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff7f");
        assert_eq!(check_public_key(&order2).err(), Some(CryptoError::InvalidPublicKey));
    }

    #[test]
    fn non_canonical_encoding_is_rejected() {
        // y = p + 1 (2^255 - 18) encodes y = 1 non-canonically.
        let non_canonical = h32("eeffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff7f");
        assert!(check_public_key(&non_canonical).is_err());
    }

    #[test]
    fn non_canonical_signature_scalar_is_rejected() {
        let kp = KeyPair::from_secret(&[9; 32]);
        let mut sig = kp.sign(b"m");
        // Add the group order L to S: same value mod L, non-canonical encoding.
        let l: [u8; 32] = h32("edd3f55c1a631258d69cf7a2def9de1400000000000000000000000000000010");
        let mut carry = 0u16;
        for i in 0..32 {
            let v = u16::from(sig[32 + i]) + u16::from(l[i]) + carry;
            sig[32 + i] = (v & 0xff) as u8;
            carry = v >> 8;
        }
        assert!(verify_strict(&kp.public_key(), b"m", &sig).is_err());
    }

    /// Signs with a chosen R: k = SHA-512(R ‖ A ‖ M) mod L and S = k·a, which satisfies the
    /// cofactorless equation [S]B = R + [k]A whenever R is the identity point.
    fn forge_with_identity_r(secret: &[u8; 32], r_bytes: [u8; 32], message: &[u8]) -> ([u8; 32], [u8; 64]) {
        use curve25519_dalek::constants::ED25519_BASEPOINT_POINT;
        use curve25519_dalek::scalar::Scalar;
        use sha2::{Digest, Sha512};
        let signing = SigningKey::from_bytes(secret);
        let a = signing.to_scalar();
        let public = signing.verifying_key().to_bytes();
        let k = Scalar::from_bytes_mod_order_wide(
            &Sha512::new().chain_update(r_bytes).chain_update(public).chain_update(message).finalize().into(),
        );
        let s = k * a;
        // The equation holds with R = identity: a cofactorless verifier that decodes R leniently accepts.
        assert_eq!(ED25519_BASEPOINT_POINT * s, ED25519_BASEPOINT_POINT * a * k);
        let mut sig = [0u8; 64];
        sig[..32].copy_from_slice(&r_bytes);
        sig[32..].copy_from_slice(&s.to_bytes());
        (public, sig)
    }

    #[test]
    fn small_order_r_is_rejected() {
        use ed25519_dalek::Verifier;
        // R = identity, canonically encoded (y = 1): order 1.
        let mut identity = [0u8; 32];
        identity[0] = 1;
        let (public, sig) = forge_with_identity_r(&[11; 32], identity, b"small-order R");
        let vk = VerifyingKey::from_bytes(&public).unwrap();
        let signature = ed25519_dalek::Signature::from_bytes(&sig);
        assert!(vk.verify(b"small-order R", &signature).is_ok(), "plain RFC 8032 verification accepts it");
        assert_eq!(verify_strict(&public, b"small-order R", &sig), Err(CryptoError::InvalidSignature));
    }

    #[test]
    fn non_canonical_r_is_rejected() {
        use ed25519_dalek::Verifier;
        // R = identity encoded with y = p + 1 (2^255 − 18), the same point non-canonically.
        let non_canonical = h32("eeffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff7f");
        let (public, sig) = forge_with_identity_r(&[12; 32], non_canonical, b"non-canonical R");
        let vk = VerifyingKey::from_bytes(&public).unwrap();
        let signature = ed25519_dalek::Signature::from_bytes(&sig);
        assert!(vk.verify(b"non-canonical R", &signature).is_err(), "R is compared byte for byte");
        assert_eq!(verify_strict(&public, b"non-canonical R", &sig), Err(CryptoError::InvalidSignature));
        // And a point of order 2 (y = −1) as R, canonical or not.
        let order2 = h32("ecffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff7f");
        let kp = KeyPair::from_secret(&[13; 32]);
        let mut sig = kp.sign(b"m");
        sig[..32].copy_from_slice(&order2);
        assert_eq!(verify_strict(&kp.public_key(), b"m", &sig), Err(CryptoError::InvalidSignature));
    }
}
