//! NIST ACVP known-answer tests for ML-DSA-65 (FIPS 204, pure external interface). The vector file
//! is a trimmed copy of three official NIST files; its header records their git blob and SHA-256
//! hashes. See an internal working paper.
//!
//! - keyGen: our `KeyPair::from_seed` against the NIST public key; the wrapper's signature under that
//!   seed against the library signing with NIST's expanded secret key.
//! - sigGen: the library with NIST's expanded secret keys (the vectors give no seed).
//! - sigVer: our `verify` against NIST's accept or reject.

#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::arithmetic_side_effects)]

use libcrux_ml_dsa::{MLDSASigningKey, ml_dsa_65};
use swanomaly_crypto::mldsa::{KeyPair, PUBLIC_KEY_LEN, SECRET_KEY_LEN, SIGNATURE_LEN, verify};

const VECTORS: &str = include_str!("data/ml-dsa-65-acvp.txt");

fn unhex(s: &str) -> Vec<u8> {
    if s == "-" { Vec::new() } else { hex::decode(s).unwrap() }
}

fn array<const N: usize>(s: &str) -> [u8; N] {
    unhex(s).try_into().unwrap()
}

fn cases(tag: &str) -> Vec<Vec<&'static str>> {
    VECTORS.lines().filter(|l| !l.starts_with('#') && l.starts_with(tag)).map(|l| l.split(' ').collect()).collect()
}

#[test]
fn key_generation() {
    let cases = cases("K ");
    assert_eq!(cases.len(), 25);
    for (n, f) in cases.iter().enumerate() {
        let seed = array::<32>(f[2]);
        let kp = KeyPair::from_seed(&seed);
        assert_eq!(kp.public_key().to_vec(), unhex(f[3]), "keyGen case {n}: public key");
        // The secret key is not exposed: it is checked through a signature made with it, compared
        // with the signature the library makes with NIST's expected secret key.
        let nist_sk = MLDSASigningKey::<SECRET_KEY_LEN>::new(array::<SECRET_KEY_LEN>(f[4]));
        let msg = format!("swanomaly keyGen case {n}");
        let expected = ml_dsa_65::sign(&nist_sk, msg.as_bytes(), b"ctx", [0u8; 32]).unwrap();
        let got = kp.sign_deterministic(msg.as_bytes(), b"ctx").unwrap();
        assert_eq!(got, *expected.as_ref(), "keyGen case {n}: secret key");
        assert!(verify(&kp.public_key(), msg.as_bytes(), b"ctx", &got).is_ok());
    }
}

#[test]
fn signature_generation() {
    let cases = cases("S ");
    assert_eq!(cases.len(), 30);
    let mut deterministic = 0;
    for (n, f) in cases.iter().enumerate() {
        let sk = MLDSASigningKey::<SECRET_KEY_LEN>::new(array::<SECRET_KEY_LEN>(f[2]));
        let sig = ml_dsa_65::sign(&sk, &unhex(f[3]), &unhex(f[4]), array::<32>(f[5])).unwrap();
        assert_eq!(sig.as_slice(), unhex(f[6]).as_slice(), "sigGen case {n}");
        if f[5].bytes().all(|b| b == b'0') {
            deterministic += 1;
        }
    }
    assert_eq!(deterministic, 15);
}

#[test]
fn signature_verification() {
    let cases = cases("V ");
    assert_eq!(cases.len(), 15);
    let (mut accepted, mut rejected) = (0, 0);
    for (n, f) in cases.iter().enumerate() {
        let expected = f[6] == "1";
        let sig = unhex(f[5]);
        // A signature of the wrong length is a rejection by construction (fixed-size type).
        let got = match <[u8; SIGNATURE_LEN]>::try_from(sig.as_slice()) {
            Ok(sig) => verify(&array::<PUBLIC_KEY_LEN>(f[2]), &unhex(f[3]), &unhex(f[4]), &sig).is_ok(),
            Err(_) => false,
        };
        assert_eq!(got, expected, "sigVer case {n}");
        if expected { accepted += 1 } else { rejected += 1 }
    }
    assert!(accepted > 0 && rejected > 0, "{accepted} accepted, {rejected} rejected");
}

/// ADR 0144, gate D5.3. The file holds **every** pure external-interface ML-DSA-65 case of the three NIST files named in its header
/// (25 key generation, 30 signature generation, 15 signature verification: the per-parameter-set counts of those files; the pre-hash and
/// internal-interface cases are not used by the scheme). Pinning its hash means an edited or truncated copy cannot pass for the full set.
/// Line endings are ignored, so a checkout that converts them still matches. To compare with upstream, see an internal working paper.
#[test]
fn the_vector_file_is_the_one_that_was_checked() {
    use sha2::{Digest, Sha256};
    let bytes: Vec<u8> = VECTORS.bytes().filter(|b| *b != b'\r').collect();
    assert_eq!(
        hex::encode(Sha256::digest(&bytes)),
        "682dfd57e31e817e477553e771ee31151ae43ba26b66bef1d13765a1ba70f649",
        "tests/data/ml-dsa-65-acvp.txt changed: if it was refreshed from the NIST files on purpose, update this hash and the header"
    );
    assert_eq!((cases("K ").len(), cases("S ").len(), cases("V ").len()), (25, 30, 15));
}
