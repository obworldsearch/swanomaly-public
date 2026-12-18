//! Differential test of the two ML-DSA-65 implementations (ADR 0144, gate D5.3; plan M11): `libcrux-ml-dsa`, which the node verifies with,
//! against `fips204`, a separate pure-Rust implementation kept as a dev-only dependency.
//!
//! For random keys, messages and contexts, and for valid and corrupted signatures, public keys, messages and contexts, **the verdicts must
//! agree**: any input one implementation accepts and the other refuses is a consensus split waiting to happen. The same seeds also give the
//! same key pairs, and the same signing randomness gives the same signature bytes.
//!
//! The cases are drawn from a seeded generator, so a failure replays. The size of the run is set by the environment (the gate script
//! `tools/pqc-gates.sh` runs it larger, and once more with a fresh seed):
//!
//! * `PQC_DIFF_CASES`: number of random cases (default 300);
//! * `PQC_DIFF_SEED`: the generator seed, decimal or `0x` hex (default `0x0144_5EED`).

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation
)]

use fips204::ml_dsa_65;
use fips204::traits::{KeyGen, SerDes, Signer, Verifier};
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use swanomaly_crypto::mldsa::{KeyPair, MAX_CONTEXT_LEN, PUBLIC_KEY_LEN, SIGNATURE_LEN, verify};

const CONSENSUS_CONTEXT: &[u8] = b"swanomaly/v1/tx-ml-dsa-65";

fn env_u64(name: &str, default: u64) -> u64 {
    match std::env::var(name) {
        Ok(v) => {
            let v = v.trim();
            v.strip_prefix("0x").map_or_else(|| v.parse(), |h| u64::from_str_radix(&h.replace('_', ""), 16)).unwrap()
        }
        Err(_) => default,
    }
}

fn below(rng: &mut StdRng, n: usize) -> usize {
    usize::try_from(rng.next_u64() % u64::try_from(n).unwrap()).unwrap()
}

fn bytes(rng: &mut StdRng, len: usize) -> Vec<u8> {
    let mut v = vec![0u8; len];
    rng.fill_bytes(&mut v);
    v
}

/// What the second implementation says: a public key that does not decode, or a signature that does not verify, is a rejection.
fn theirs(pk: &[u8; PUBLIC_KEY_LEN], message: &[u8], signature: &[u8; SIGNATURE_LEN], context: &[u8]) -> bool {
    match ml_dsa_65::PublicKey::try_from_bytes(*pk) {
        Ok(key) => key.verify(message, signature, context),
        Err(_) => false,
    }
}

#[derive(Default)]
struct Tally {
    comparisons: u64,
    accepted_by_both: u64,
    rejected_by_both: u64,
}

impl Tally {
    /// Both verdicts must be the same; `must_reject` marks inputs that differ from a valid signature, which both must refuse.
    fn compare(&mut self, what: &str, case: u64, ours: bool, other: bool, must_reject: bool) {
        assert_eq!(
            ours, other,
            "case {case}: {what}: libcrux says {ours}, fips204 says {other}: the implementations DISAGREE"
        );
        if must_reject {
            assert!(!ours, "case {case}: {what}: a corrupted input was accepted by both");
        }
        self.comparisons += 1;
        if ours {
            self.accepted_by_both += 1;
        } else {
            self.rejected_by_both += 1;
        }
    }
}

/// One random corruption of a valid signature. Returns a description and the corrupted bytes.
fn corrupt(
    rng: &mut StdRng,
    sig: &[u8; SIGNATURE_LEN],
    other_valid: &[u8; SIGNATURE_LEN],
) -> (&'static str, [u8; SIGNATURE_LEN]) {
    let mut s = *sig;
    let name = match below(rng, 9) {
        0 => {
            let i = below(rng, SIGNATURE_LEN);
            s[i] ^= 1 << below(rng, 8);
            "one bit flipped"
        }
        1 => {
            for _ in 0..=below(rng, 8) {
                let i = below(rng, SIGNATURE_LEN);
                s[i] ^= 1 << below(rng, 8);
            }
            "several bits flipped"
        }
        2 => {
            let (start, len) = (below(rng, SIGNATURE_LEN), 1 + below(rng, 64));
            let end = (start + len).min(SIGNATURE_LEN);
            let noise = bytes(rng, end - start);
            s[start..end].copy_from_slice(&noise);
            "a range overwritten with noise"
        }
        3 => {
            let (start, len) = (below(rng, SIGNATURE_LEN), 1 + below(rng, 200));
            let end = (start + len).min(SIGNATURE_LEN);
            s[start..end].fill(0);
            "a range zeroed"
        }
        4 => {
            // The hint area (55 slots and 6 running counts, the last 61 bytes): where the canonical-encoding rules live.
            let i = SIGNATURE_LEN - 61 + below(rng, 61);
            s[i] = rng.next_u32().to_le_bytes()[0];
            "a hint byte replaced"
        }
        5 => {
            let (i, j) = (below(rng, SIGNATURE_LEN), below(rng, SIGNATURE_LEN));
            s.swap(i, j);
            "two bytes swapped"
        }
        6 => {
            let from = SIGNATURE_LEN - 1 - below(rng, 120);
            s[from..].fill(0xFF);
            "a tail of 0xFF"
        }
        7 => {
            s = *other_valid;
            "the valid signature of another message"
        }
        _ => {
            s.copy_from_slice(&bytes(rng, SIGNATURE_LEN));
            "random bytes"
        }
    };
    (name, s)
}

#[test]
#[allow(clippy::too_many_lines, reason = "one loop body: key, message, signatures, corruptions, verdict comparison")]
fn the_two_implementations_give_the_same_verdicts() {
    let cases = env_u64("PQC_DIFF_CASES", 300);
    let seed = env_u64("PQC_DIFF_SEED", 0x0144_5EED);
    let mut rng = StdRng::seed_from_u64(seed);
    let mut tally = Tally::default();

    for case in 0..cases {
        // A random key from a random seed; both implementations must derive the same public key.
        let key_seed: [u8; 32] = bytes(&mut rng, 32).try_into().unwrap();
        let ours = KeyPair::from_seed(&key_seed);
        let (ref_public, ref_secret) = ml_dsa_65::KG::keygen_from_seed(&key_seed);
        let pk: [u8; PUBLIC_KEY_LEN] = ours.public_key();
        assert_eq!(pk, ref_public.clone().into_bytes(), "case {case}: public key from the same seed");

        // A random message (from empty to a few KB) and a random context (0 to 255 bytes, the consensus one in a quarter of the cases).
        let big = below(&mut rng, 8) == 0;
        let message_len = if big { below(&mut rng, 5_000) } else { below(&mut rng, 300) };
        let message = bytes(&mut rng, message_len);
        let context_len = below(&mut rng, MAX_CONTEXT_LEN + 1);
        let context = if below(&mut rng, 4) == 0 { CONSENSUS_CONTEXT.to_vec() } else { bytes(&mut rng, context_len) };
        let rnd: [u8; 32] = bytes(&mut rng, 32).try_into().unwrap();

        // Same randomness, same signature bytes; each accepts what the other made.
        let sig = ours.sign_with_randomness(&message, &context, &rnd).unwrap();
        let their_sig: [u8; SIGNATURE_LEN] = ref_secret.try_sign_with_seed(&rnd, &message, &context).unwrap();
        assert_eq!(sig, their_sig, "case {case}: same randomness, same signature bytes");
        tally.compare(
            "valid signature",
            case,
            verify(&pk, &message, &context, &sig).is_ok(),
            theirs(&pk, &message, &sig, &context),
            false,
        );
        assert!(verify(&pk, &message, &context, &their_sig).is_ok(), "case {case}: ours accepts theirs");

        // The valid signature of another message, to be used as a corruption.
        let other_len = below(&mut rng, 64) + 1;
        let other_message = bytes(&mut rng, other_len);
        let other_valid = ours.sign_with_randomness(&other_message, &context, &rnd).unwrap();

        // Corrupted signatures: both must refuse, and agree.
        for _ in 0..12 {
            let (what, bad) = corrupt(&mut rng, &sig, &other_valid);
            let differs = bad != sig && !(what.starts_with("the valid signature") && other_message == message);
            tally.compare(
                what,
                case,
                verify(&pk, &message, &context, &bad).is_ok(),
                theirs(&pk, &message, &bad, &context),
                differs,
            );
        }

        // A corrupted message, a corrupted context (changed, extended, emptied), a context past 255 bytes.
        let mut m = message.clone();
        if m.is_empty() {
            m.push(1);
        } else {
            let i = below(&mut rng, m.len());
            m[i] ^= 1 << below(&mut rng, 8);
        }
        tally.compare(
            "message changed",
            case,
            verify(&pk, &m, &context, &sig).is_ok(),
            theirs(&pk, &m, &sig, &context),
            true,
        );
        let mut c = context.clone();
        c.push(rng.next_u32().to_le_bytes()[0]);
        if c.len() <= MAX_CONTEXT_LEN {
            tally.compare(
                "context extended",
                case,
                verify(&pk, &message, &c, &sig).is_ok(),
                theirs(&pk, &message, &sig, &c),
                true,
            );
        }
        if !context.is_empty() {
            tally.compare(
                "context emptied",
                case,
                verify(&pk, &message, &[], &sig).is_ok(),
                theirs(&pk, &message, &sig, &[]),
                true,
            );
        }
        let long_len = MAX_CONTEXT_LEN + 1 + below(&mut rng, 40);
        let long = bytes(&mut rng, long_len);
        tally.compare(
            "context over 255 bytes",
            case,
            verify(&pk, &message, &long, &sig).is_ok(),
            theirs(&pk, &message, &sig, &long),
            true,
        );

        // A corrupted public key, and the public key of another seed.
        let mut bad_pk = pk;
        let i = below(&mut rng, PUBLIC_KEY_LEN);
        bad_pk[i] ^= 1 << below(&mut rng, 8);
        tally.compare(
            "public key bit flipped",
            case,
            verify(&bad_pk, &message, &context, &sig).is_ok(),
            theirs(&bad_pk, &message, &sig, &context),
            true,
        );
        let stranger = KeyPair::from_seed(&bytes(&mut rng, 32).try_into().unwrap()).public_key();
        tally.compare(
            "another public key",
            case,
            verify(&stranger, &message, &context, &sig).is_ok(),
            theirs(&stranger, &message, &sig, &context),
            true,
        );
    }

    // Fixed edge cases: all-zero and all-one signatures and keys, empty message, the longest context.
    let key = KeyPair::from_seed(&[0x5a; 32]);
    let pk = key.public_key();
    let longest = vec![0xA5u8; MAX_CONTEXT_LEN];
    let edge_sig = key.sign_with_randomness(&[], &longest, &[0; 32]).unwrap();
    tally.compare(
        "empty message, longest context",
        u64::MAX,
        verify(&pk, &[], &longest, &edge_sig).is_ok(),
        theirs(&pk, &[], &edge_sig, &longest),
        false,
    );
    for fill in [0x00u8, 0xFF] {
        let junk = [fill; SIGNATURE_LEN];
        tally.compare(
            "constant signature",
            u64::MAX,
            verify(&pk, b"m", b"c", &junk).is_ok(),
            theirs(&pk, b"m", &junk, b"c"),
            true,
        );
        let junk_pk = [fill; PUBLIC_KEY_LEN];
        tally.compare(
            "constant public key",
            u64::MAX,
            verify(&junk_pk, b"m", b"c", &edge_sig).is_ok(),
            theirs(&junk_pk, b"m", &edge_sig, b"c"),
            true,
        );
    }

    eprintln!(
        "ml-dsa differential: seed {seed:#x}, {cases} random cases, {} verdict comparisons, 0 disagreements ({} accepted by both, {} rejected by both)",
        tally.comparisons, tally.accepted_by_both, tally.rejected_by_both
    );
    assert!(tally.accepted_by_both >= cases, "every valid signature was accepted");
    assert!(tally.rejected_by_both > 10 * cases, "the corruptions were refused");
}
