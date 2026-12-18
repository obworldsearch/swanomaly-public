//! ML-DSA-65 (FIPS 204, doi 10.6028/NIST.FIPS.204): the post-quantum half of the hybrid signature of
//! ADR 0134. Only the **pure, external** interface is exposed (the message is signed directly under a
//! context string of at most 255 bytes); pre-hash and the internal interface are not offered.
//!
//! The implementation is `libcrux-ml-dsa` (pinned to an exact version in the workspace manifest). It
//! is checked against the NIST ACVP vectors in `tests/mldsa_acvp.rs`.
//!
//! Consensus calls [`verify`] through `auth::verify` (`swanomaly-state`'s `exec::check_stateless`): its accept/reject outcomes are
//! part of the consensus. The signing half serves the wallets and the founder tool only.
//!
//! What is wiped, and what is not. The 4,032-byte expanded secret key of a [`KeyPair`] lives in one heap allocation owned by a
//! [`Zeroizing`] box: moving the key pair moves a pointer, never the secret, and the allocation is overwritten with zeros when the key
//! pair is dropped. The copy that [`KeyPair::sign_with_randomness`] hands to the library for one signature, and the one
//! [`KeyPair::from_seed`] receives from key generation, are overwritten as soon as the call returns. NOT wiped, because the library does
//! not allow it: the stack and register temporaries inside `libcrux-ml-dsa` (key generation and signing keep working copies of the seed,
//! of the secret vectors and of the masking vector, and the library does not zeroize them), and the by-value copies the library takes
//! of the 32-byte seed and the randomness. The secret is never printed (there is no `Debug`).

use alloc::boxed::Box;

use libcrux_ml_dsa::ml_dsa_65;
use libcrux_ml_dsa::{MLDSASignature, MLDSASigningKey, MLDSAVerificationKey};
use zeroize::{Zeroize, Zeroizing};

use crate::CryptoError;

/// Length of the seed a key pair is derived from.
pub const SEED_LEN: usize = 32;
/// Length of an ML-DSA-65 public (verification) key, in bytes (FIPS 204, table 2).
pub const PUBLIC_KEY_LEN: usize = 1952;
/// Length of an ML-DSA-65 signature, in bytes (FIPS 204, table 2).
pub const SIGNATURE_LEN: usize = 3309;
/// Length of an ML-DSA-65 expanded secret key, in bytes (FIPS 204, table 2).
pub const SECRET_KEY_LEN: usize = 4032;
/// Longest context string FIPS 204 allows, in bytes.
pub const MAX_CONTEXT_LEN: usize = 255;

/// An ML-DSA-65 key pair. The expanded secret key is kept in a heap allocation that is overwritten with zeros when the pair is dropped
/// (see the module documentation for what the library's own temporaries do not give).
pub struct KeyPair {
    /// Always `SECRET_KEY_LEN` bytes (a boxed slice, because `zeroize` wipes `Box<[u8]>` but not `Box<[u8; N]>`).
    secret: Zeroizing<Box<[u8]>>,
    public: Box<[u8; PUBLIC_KEY_LEN]>,
}

/// A zeroed array on the heap, built without a stack temporary the size of the array.
fn zeroed_box<const N: usize>() -> Box<[u8; N]> {
    match vec![0u8; N].into_boxed_slice().try_into() {
        Ok(array) => array,
        // Unreachable: the slice has N elements.
        Err(_) => Box::new([0u8; N]),
    }
}

/// A zeroed secret buffer on the heap, wiped when dropped.
fn secret_buffer() -> Zeroizing<Box<[u8]>> {
    Zeroizing::new(vec![0u8; SECRET_KEY_LEN].into_boxed_slice())
}

impl KeyPair {
    /// Key pair derived from a 32-byte seed (FIPS 204, `ML-DSA.KeyGen_internal`, the `xi` input).
    #[must_use]
    pub fn from_seed(seed: &[u8; SEED_LEN]) -> KeyPair {
        let mut pair = ml_dsa_65::generate_key_pair(*seed);
        let mut secret = secret_buffer();
        secret.copy_from_slice(pair.signing_key.as_slice());
        let mut public = zeroed_box::<PUBLIC_KEY_LEN>();
        public.copy_from_slice(pair.verification_key.as_slice());
        // The key pair the library returned holds a copy of the secret key: wipe it before it is dropped (the library's own temporaries
        // during generation are not reachable).
        pair.signing_key.as_ref_mut().zeroize();
        KeyPair { secret, public }
    }

    /// Fresh key pair from a cryptographically secure RNG.
    pub fn generate<R: rand_core::CryptoRng + ?Sized>(rng: &mut R) -> KeyPair {
        let mut seed = Zeroizing::new([0u8; SEED_LEN]);
        rng.fill_bytes(seed.as_mut());
        KeyPair::from_seed(&seed)
    }

    /// Public key bytes.
    #[must_use]
    pub fn public_key(&self) -> [u8; PUBLIC_KEY_LEN] {
        *self.public
    }

    /// Hedged signature (FIPS 204 default): 32 fresh random bytes are mixed into the signing
    /// randomness, which protects against fault attacks on a deterministic signer.
    ///
    /// # Errors
    ///
    /// [`CryptoError::ContextTooLong`] if `context` is longer than 255 bytes;
    /// [`CryptoError::SigningFailed`] if the signer gives up (practically unreachable).
    pub fn sign<R: rand_core::CryptoRng + ?Sized>(
        &self,
        message: &[u8],
        context: &[u8],
        rng: &mut R,
    ) -> Result<[u8; SIGNATURE_LEN], CryptoError> {
        let mut rnd = Zeroizing::new([0u8; 32]);
        rng.fill_bytes(rnd.as_mut());
        self.sign_with_randomness(message, context, &rnd)
    }

    /// Deterministic signature (FIPS 204 with the 32-byte randomness set to zero): the same key,
    /// message and context always give the same bytes.
    ///
    /// # Errors
    ///
    /// As [`KeyPair::sign`].
    pub fn sign_deterministic(&self, message: &[u8], context: &[u8]) -> Result<[u8; SIGNATURE_LEN], CryptoError> {
        self.sign_with_randomness(message, context, &[0u8; 32])
    }

    /// Signature with caller-supplied signing randomness (used by the NIST known-answer tests).
    ///
    /// # Errors
    ///
    /// As [`KeyPair::sign`].
    pub fn sign_with_randomness(
        &self,
        message: &[u8],
        context: &[u8],
        randomness: &[u8; 32],
    ) -> Result<[u8; SIGNATURE_LEN], CryptoError> {
        if context.len() > MAX_CONTEXT_LEN {
            return Err(CryptoError::ContextTooLong);
        }
        // The library wants its own signing-key value. It is built empty and filled in place, so that no by-value copy of the secret
        // (a 4 KB array moved into the call) is made here; it is wiped as soon as the signature is made.
        let mut key = MLDSASigningKey::<SECRET_KEY_LEN>::new([0u8; SECRET_KEY_LEN]);
        key.as_ref_mut().copy_from_slice(&self.secret[..]);
        let result = ml_dsa_65::sign(&key, message, context, *randomness);
        key.as_ref_mut().zeroize();
        match result {
            Ok(sig) => Ok(*sig.as_ref()),
            Err(libcrux_ml_dsa::SigningError::ContextTooLongError) => Err(CryptoError::ContextTooLong),
            Err(libcrux_ml_dsa::SigningError::RejectionSamplingError) => Err(CryptoError::SigningFailed),
        }
    }
}

/// Verifies an ML-DSA-65 signature of `message` under `context` (FIPS 204, `ML-DSA.Verify`).
///
/// A context longer than 255 bytes is a rejection, like any other invalid input.
///
/// # Errors
///
/// [`CryptoError::InvalidSignature`] when the signature does not verify.
pub fn verify(
    public_key: &[u8; PUBLIC_KEY_LEN],
    message: &[u8],
    context: &[u8],
    signature: &[u8; SIGNATURE_LEN],
) -> Result<(), CryptoError> {
    let vk = MLDSAVerificationKey::<PUBLIC_KEY_LEN>::new(*public_key);
    let sig = MLDSASignature::<SIGNATURE_LEN>::new(*signature);
    ml_dsa_65::verify(&vk, message, context, &sig).map_err(|_| CryptoError::InvalidSignature)
}

#[cfg(test)]
mod tests {
    use rand::SeedableRng;

    use super::*;

    const SEED: [u8; 32] = [7; 32];

    #[test]
    fn sizes_match_fips_204() {
        let kp = KeyPair::from_seed(&SEED);
        assert_eq!(kp.public_key().len(), 1952);
        let sig = kp.sign_deterministic(b"m", b"").unwrap();
        assert_eq!(sig.len(), 3309);
        assert_eq!(kp.secret.len(), 4032);
    }

    #[test]
    fn sign_then_verify() {
        let kp = KeyPair::from_seed(&SEED);
        let sig = kp.sign_deterministic(b"message", b"ctx").unwrap();
        assert!(verify(&kp.public_key(), b"message", b"ctx", &sig).is_ok());
    }

    #[test]
    fn deterministic_is_repeatable() {
        let kp = KeyPair::from_seed(&SEED);
        assert_eq!(kp.sign_deterministic(b"m", b"c").unwrap(), kp.sign_deterministic(b"m", b"c").unwrap());
    }

    #[test]
    fn hedged_signature_verifies_and_differs() {
        let kp = KeyPair::from_seed(&SEED);
        let mut rng = rand::rngs::StdRng::seed_from_u64(1);
        let a = kp.sign(b"m", b"c", &mut rng).unwrap();
        let b = kp.sign(b"m", b"c", &mut rng).unwrap();
        assert_ne!(a, b);
        assert!(verify(&kp.public_key(), b"m", b"c", &a).is_ok());
        assert!(verify(&kp.public_key(), b"m", b"c", &b).is_ok());
    }

    #[test]
    fn tampering_is_rejected() {
        let kp = KeyPair::from_seed(&SEED);
        let sig = kp.sign_deterministic(b"message", b"ctx").unwrap();
        let pk = kp.public_key();
        assert_eq!(verify(&pk, b"messagf", b"ctx", &sig), Err(CryptoError::InvalidSignature));
        assert_eq!(verify(&pk, b"message", b"cty", &sig), Err(CryptoError::InvalidSignature));
        let mut bad = sig;
        bad[100] ^= 1;
        assert_eq!(verify(&pk, b"message", b"ctx", &bad), Err(CryptoError::InvalidSignature));
        let other = KeyPair::from_seed(&[8; 32]).public_key();
        assert_eq!(verify(&other, b"message", b"ctx", &sig), Err(CryptoError::InvalidSignature));
    }

    #[test]
    fn context_length_limit() {
        let kp = KeyPair::from_seed(&SEED);
        let long = [0u8; 256];
        assert_eq!(kp.sign_deterministic(b"m", &long), Err(CryptoError::ContextTooLong));
        let ok = [0u8; 255];
        let sig = kp.sign_deterministic(b"m", &ok).unwrap();
        assert!(verify(&kp.public_key(), b"m", &ok, &sig).is_ok());
        assert_eq!(verify(&kp.public_key(), b"m", &long, &sig), Err(CryptoError::InvalidSignature));
    }
}
