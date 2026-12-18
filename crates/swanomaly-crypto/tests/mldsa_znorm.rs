//! The ML-DSA-65 response-norm corpus (gate 4 of ADR 0144, finding S1) through the three verifiers: `libcrux-ml-dsa` (the node, via
//! `swanomaly_crypto::mldsa::verify`), `fips204` (a second Rust implementation, dev-only) and the Python verifier of the specification
//! executor (`spec-exec/tests/test_mldsa_znorm.py` reads the same file). **All three must agree on every case.** A disagreement is a
//! consensus split: stop and report it, do not adjust the corpus.
//!
//! A verifier must refuse a signature whose response `z` has `||z||inf >= gamma1 - beta = 524,092` and accept `<= 524,091` (FIPS 204,
//! Algorithm 8, line 13). Corrupting `z` of an ordinary signature also breaks the commitment-hash equation, so no other test can tell a
//! wrong bound from the right one. The signatures in `data/mldsa-znorm-corpus.txt` come from a FIPS 204 signer that skips exactly one
//! rejection check (`spec-exec/tests/mldsa_signer.py`, generator `spec-exec/tests/gen_mldsa_znorm_corpus.py`), so their hash equation
//! holds and `z` sits at, just under and just over the bound. The file's header documents its format.

#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing, clippy::arithmetic_side_effects)]

use fips204::ml_dsa_65;
use fips204::traits::{SerDes, Verifier};
use swanomaly_crypto::mldsa::{KeyPair, PUBLIC_KEY_LEN, SIGNATURE_LEN, verify};

const CORPUS: &str = include_str!("data/mldsa-znorm-corpus.txt");

const GAMMA1: i64 = 1 << 19;
const BETA: i64 = 196;
/// A signature with a larger `||z||inf` than this must be accepted if everything else is right; one with `Z_BOUND` or more is refused.
const Z_BOUND: i64 = GAMMA1 - BETA; // 524,092
const C_TILDE_LEN: usize = 48;
const Z_POLY_LEN: usize = 640;

struct Case {
    label: String,
    kind: String,
    expect: bool,
    max_z: i64,
    rnd: [u8; 32],
    kappa: u32,
    signature: [u8; SIGNATURE_LEN],
}

struct Corpus {
    seed: [u8; 32],
    public_key: [u8; PUBLIC_KEY_LEN],
    context: Vec<u8>,
    message: Vec<u8>,
    cases: Vec<Case>,
}

fn array<const N: usize>(s: &str) -> [u8; N] {
    hex::decode(s).unwrap().try_into().unwrap()
}

fn corpus() -> Corpus {
    let (mut seed, mut public_key, mut context, mut message, mut cases) = (None, None, None, None, Vec::new());
    for line in CORPUS.lines().filter(|l| !l.starts_with('#')) {
        let f: Vec<&str> = line.split(' ').collect();
        match f[0] {
            "SEED" => seed = Some(array::<32>(f[1])),
            "PK" => public_key = Some(array::<PUBLIC_KEY_LEN>(f[1])),
            "CONTEXT" => context = Some(hex::decode(f[1]).unwrap()),
            "M" => message = Some(hex::decode(f[1]).unwrap()),
            "C" => cases.push(Case {
                label: f[1].to_owned(),
                kind: f[2].to_owned(),
                expect: f[3] == "1",
                max_z: f[4].parse().unwrap(),
                rnd: array(f[5]),
                kappa: f[6].parse().unwrap(),
                signature: array(f[7]),
            }),
            other => panic!("unknown line tag {other}"),
        }
    }
    Corpus {
        seed: seed.unwrap(),
        public_key: public_key.unwrap(),
        context: context.unwrap(),
        message: message.unwrap(),
        cases,
    }
}

/// `max |z|` read from the bytes of a signature: five polynomials of 256 coefficients, 20 bits each, little endian, stored as `gamma1 - z`.
fn max_z(signature: &[u8; SIGNATURE_LEN]) -> i64 {
    let mut max = 0;
    for poly in 0..5 {
        let bytes = &signature[C_TILDE_LEN + poly * Z_POLY_LEN..C_TILDE_LEN + (poly + 1) * Z_POLY_LEN];
        for i in 0..256 {
            let bit = 20 * i;
            let mut v = 0i64;
            for b in 0..20 {
                let at = bit + b;
                v |= i64::from((bytes[at / 8] >> (at % 8)) & 1) << b;
            }
            max = max.max((GAMMA1 - v).abs());
        }
    }
    max
}

/// What `fips204` says: a public key that does not decode, or a signature that does not verify, is a refusal.
fn fips204_verdict(pk: &[u8; PUBLIC_KEY_LEN], message: &[u8], signature: &[u8; SIGNATURE_LEN], context: &[u8]) -> bool {
    ml_dsa_65::PublicKey::try_from_bytes(*pk).is_ok_and(|key| key.verify(message, signature, context))
}

#[test]
fn the_corpus_is_the_one_the_generator_describes() {
    let c = corpus();
    assert_eq!(KeyPair::from_seed(&c.seed).public_key(), c.public_key, "the file's public key is the seed's");
    assert_eq!(c.context, b"swanomaly/v1/tx-ml-dsa-65");
    let kinds = |k: &str| c.cases.iter().filter(|x| x.kind == k).count();
    assert_eq!((kinds("Z"), kinds("R"), kinds("F")), (9, 4, 2));
    // The boundary itself is covered on both sides, with both signs of the extreme coefficient being in the set.
    for wanted in [524_090, 524_091, 524_092, 524_093, 524_287, 524_288] {
        assert!(c.cases.iter().any(|x| x.kind == "Z" && x.max_z == wanted), "no case with max|z| = {wanted}");
    }
    assert_eq!(c.cases.iter().filter(|x| x.kind == "Z" && x.max_z == 524_091).count(), 2);
    assert_eq!(c.cases.iter().filter(|x| x.kind == "Z" && x.max_z == 524_092).count(), 2);
    assert!(c.cases.iter().any(|x| x.kind == "R" && x.expect) && c.cases.iter().any(|x| x.kind == "R" && !x.expect));
}

#[test]
fn the_three_verifiers_agree_on_every_case_and_on_the_bound() {
    let c = corpus();
    let (mut accepted, mut refused) = (0, 0);
    for case in &c.cases {
        let label = &case.label;
        assert_eq!(max_z(&case.signature), case.max_z, "{label}: max|z| read from the bytes");
        let libcrux = verify(&c.public_key, &c.message, &c.context, &case.signature).is_ok();
        let fips = fips204_verdict(&c.public_key, &c.message, &case.signature, &c.context);
        assert_eq!(
            libcrux, fips,
            "{label}: libcrux says {libcrux}, fips204 says {fips}: the implementations DISAGREE (consensus split: stop and report)"
        );
        assert_eq!(
            libcrux, case.expect,
            "{label}: both verifiers say {libcrux}, the corpus (Python verifier) says {}",
            case.expect
        );
        if case.kind == "Z" {
            // The rule of FIPS 204, independent of the file's `expect` column.
            assert_eq!(libcrux, case.max_z < Z_BOUND, "{label}: max|z| = {} against the bound {Z_BOUND}", case.max_z);
        }
        if libcrux {
            accepted += 1;
        } else {
            refused += 1;
        }
    }
    eprintln!(
        "ml-dsa z-norm corpus: {} cases, libcrux, fips204 and the corpus (Python verifier) agree on all: {accepted} accepted, {refused} refused",
        c.cases.len()
    );
    assert!(accepted >= 6 && refused >= 6);
}

#[test]
fn the_conforming_signer_gives_the_corpus_bytes() {
    let c = corpus();
    let key = KeyPair::from_seed(&c.seed);
    for case in c.cases.iter().filter(|x| x.kind == "F") {
        let ours = key.sign_with_randomness(&c.message, &c.context, &case.rnd).unwrap();
        assert_eq!(
            ours, case.signature,
            "{}: the Rust signer and the test-only Python signer give the same bytes",
            case.label
        );
        assert!(case.kappa % 5 == 0, "{}: kappa is a multiple of l", case.label);
    }
}
