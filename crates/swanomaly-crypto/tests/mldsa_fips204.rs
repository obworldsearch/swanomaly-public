//! Two independent ML-DSA-65 implementations must agree (ADR 0134): `libcrux-ml-dsa`, which the node
//! uses, and `fips204`, a separate pure-Rust implementation kept as a dev-only dependency. Same seed,
//! same public key; same randomness, same signature bytes; each accepts what the other signs; and both
//! reject the same corrupted signatures.

#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::arithmetic_side_effects)]

use fips204::ml_dsa_65;
use fips204::traits::{KeyGen, SerDes, Signer, Verifier};
use swanomaly_crypto::mldsa::{KeyPair, PUBLIC_KEY_LEN, SIGNATURE_LEN, verify};

/// Bytes from a seed, so the cases are the same on every run.
fn stream(seed: u64, len: usize) -> Vec<u8> {
    let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    (0..len)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x.to_le_bytes()[3]
        })
        .collect()
}

fn array<const N: usize>(bytes: &[u8]) -> [u8; N] {
    bytes.try_into().unwrap()
}

#[test]
fn the_two_implementations_agree() {
    let mut corrupted = 0;
    for case in 0..24u64 {
        let seed = array::<32>(&stream(case, 32));
        let message = stream(1_000 + case, usize::try_from(case * 37).unwrap());
        let context = stream(2_000 + case, usize::try_from(case % 5 * 60).unwrap()); // 0 to 240 bytes
        let rnd = array::<32>(&stream(3_000 + case, 32));

        let ours = KeyPair::from_seed(&seed);
        let (other_key, other_secret) = ml_dsa_65::KG::keygen_from_seed(&seed);
        let other_key_bytes: [u8; PUBLIC_KEY_LEN] = other_key.clone().into_bytes();
        assert_eq!(ours.public_key(), other_key_bytes, "case {case}: public key from the same seed");

        let our_sig = ours.sign_with_randomness(&message, &context, &rnd).unwrap();
        let their_sig: [u8; SIGNATURE_LEN] = other_secret.try_sign_with_seed(&rnd, &message, &context).unwrap();
        assert_eq!(our_sig, their_sig, "case {case}: same randomness, same signature bytes");

        // Each accepts what the other signed.
        assert!(verify(&ours.public_key(), &message, &context, &their_sig).is_ok(), "case {case}: ours accepts theirs");
        assert!(other_key.verify(&message, &our_sig, &context), "case {case}: theirs accepts ours");

        // Both reject the same corruptions: a bit of the signature, the message, the context.
        for (n, flip) in [0usize, 47, 48, 1_000, 3_247, 3_248, SIGNATURE_LEN - 1].into_iter().enumerate() {
            let mut bad = our_sig;
            bad[flip] ^= 1 << (n % 8);
            let a = verify(&ours.public_key(), &message, &context, &bad).is_ok();
            let b = other_key.verify(&message, &bad, &context);
            assert_eq!(a, b, "case {case}: a flipped bit at byte {flip}");
            assert!(!a, "case {case}: a flipped bit at byte {flip} must not verify");
            corrupted += 1;
        }
        let mut other = message.clone();
        other.push(0);
        assert!(verify(&ours.public_key(), &other, &context, &our_sig).is_err());
        assert!(!other_key.verify(&other, &our_sig, &context));
        let mut other_ctx = context.clone();
        other_ctx.push(0);
        assert!(verify(&ours.public_key(), &message, &other_ctx, &our_sig).is_err());
        assert!(!other_key.verify(&message, &our_sig, &other_ctx));
    }
    assert_eq!(corrupted, 24 * 7);
}
