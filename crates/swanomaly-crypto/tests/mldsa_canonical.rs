//! Canonical encoding of an ML-DSA-65 signature (FIPS 204, `SigDecode` and `HintBitUnpack`): a signature
//! has exactly one valid encoding, so nobody can turn a valid signature into a different valid one
//! (strong unforgeability), and a malformed one is refused whatever the rest says.
//!
//! The layout of a signature is the commitment hash `c~` (48 bytes), `z` (5 polynomials of 640 bytes)
//! and the hint (55 index slots, then 6 running counts). Every mutation below is applied to a valid
//! signature and must be refused by both `libcrux-ml-dsa` (the node) and `fips204` (the second
//! implementation, dev-only), so the two implementations also agree on these rejections.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::arithmetic_side_effects)]

use fips204::ml_dsa_65;
use fips204::traits::{KeyGen, Signer, Verifier};
use swanomaly_crypto::mldsa::{KeyPair, PUBLIC_KEY_LEN, SIGNATURE_LEN, verify};

const C_TILDE_LEN: usize = 48;
const Z_LEN: usize = 5 * 640;
const HINT_START: usize = C_TILDE_LEN + Z_LEN; // 3,248
const OMEGA: usize = 55;
const ROWS: usize = 6;
const COUNTS_START: usize = HINT_START + OMEGA; // 3,303
const CONTEXT: &[u8] = b"swanomaly/v1/tx-ml-dsa-65";

struct Fixture {
    ours: KeyPair,
    theirs: ml_dsa_65::PublicKey,
    message: Vec<u8>,
    signature: [u8; SIGNATURE_LEN],
}

impl Fixture {
    /// Both implementations accept or refuse `signature` for the fixture's message.
    fn verdicts(&self, signature: &[u8; SIGNATURE_LEN]) -> (bool, bool) {
        let pk: [u8; PUBLIC_KEY_LEN] = self.ours.public_key();
        (verify(&pk, &self.message, CONTEXT, signature).is_ok(), self.theirs.verify(&self.message, signature, CONTEXT))
    }

    fn hint_counts(&self) -> [usize; ROWS] {
        let mut counts = [0usize; ROWS];
        for (i, c) in counts.iter_mut().enumerate() {
            *c = usize::from(self.signature[COUNTS_START + i]);
        }
        counts
    }
}

/// A valid signature with room in the hint (fewer than 55 ones) and at least two hints in one
/// polynomial, so that every mutation below has something to act on.
fn fixture() -> Fixture {
    let seed = [0x5a; 32];
    let ours = KeyPair::from_seed(&seed);
    let (other_public, other_secret) = ml_dsa_65::KG::keygen_from_seed(&seed);
    let found = (0u32..2_000).find_map(|n| {
        let message = n.to_le_bytes().to_vec();
        let signature = ours.sign_deterministic(&message, CONTEXT).unwrap();
        let counts: Vec<usize> = (0..ROWS).map(|i| usize::from(signature[COUNTS_START + i])).collect();
        let two_in_a_row = (0..ROWS).any(|i| counts[i] - if i == 0 { 0 } else { counts[i - 1] } >= 2);
        (counts[ROWS - 1] < OMEGA && two_in_a_row).then_some((message, signature))
    });
    let (message, signature) = found.expect("a suitable signature among 2,000 messages");
    // The second implementation signs the same bytes: a free cross-check of the fixture.
    let other: [u8; SIGNATURE_LEN] = other_secret.try_sign_with_seed(&[0u8; 32], &message, CONTEXT).unwrap();
    assert_eq!(signature, other);
    Fixture { ours, theirs: other_public, message, signature }
}

fn assert_refused(f: &Fixture, what: &str, mutate: impl FnOnce(&mut [u8; SIGNATURE_LEN])) {
    let mut bad = f.signature;
    mutate(&mut bad);
    assert_ne!(bad, f.signature, "{what}: the mutation changed nothing");
    assert_eq!(f.verdicts(&bad), (false, false), "{what}: both implementations must refuse");
}

#[test]
fn the_unmodified_signature_is_accepted_by_both() {
    let f = fixture();
    assert_eq!(f.verdicts(&f.signature), (true, true));
}

#[test]
fn a_nonzero_unused_hint_slot_is_refused() {
    let f = fixture();
    let total = f.hint_counts()[ROWS - 1];
    // Slots after the last used one must be zero: a second encoding of the same hint is not allowed.
    assert_refused(&f, "padding after the last hint", |s| s[HINT_START + OMEGA - 1] = 1);
    assert_refused(&f, "padding right after the last hint", |s| s[HINT_START + total] = 7);
}

#[test]
fn hint_counts_must_not_decrease_or_exceed_omega() {
    let f = fixture();
    let c = f.hint_counts();
    assert_refused(&f, "total above omega", |s| s[COUNTS_START + ROWS - 1] = u8::try_from(OMEGA + 1).unwrap());
    assert_refused(&f, "last count below the one before", |s| {
        s[COUNTS_START + ROWS - 1] = u8::try_from(c[ROWS - 2].saturating_sub(1)).unwrap();
    });
    assert_refused(&f, "first count above the second", |s| s[COUNTS_START] = s[COUNTS_START + 1] + 1);
}

#[test]
fn hint_indexes_of_a_polynomial_must_strictly_increase() {
    let f = fixture();
    let c = f.hint_counts();
    let row = (0..ROWS).find(|&i| c[i] - if i == 0 { 0 } else { c[i - 1] } >= 2).unwrap();
    let first = if row == 0 { 0 } else { c[row - 1] };
    assert_refused(&f, "two hints swapped", |s| s.swap(HINT_START + first, HINT_START + first + 1));
    assert_refused(&f, "a hint repeated", |s| s[HINT_START + first + 1] = s[HINT_START + first]);
}

#[test]
fn a_response_outside_the_bound_is_refused() {
    let f = fixture();
    // The first coefficient of z set to the largest 20-bit value decodes to -(2^19 - 1), beyond the
    // bound gamma1 - beta = 524,092.
    assert_refused(&f, "z coefficient out of bound", |s| {
        s[C_TILDE_LEN..C_TILDE_LEN + 3].copy_from_slice(&[0xff, 0xff, 0x0f]);
    });
}

#[test]
fn every_single_bit_of_the_hint_and_the_commitment_hash_matters() {
    let f = fixture();
    // The commitment hash and the whole hint region: flipping any one bit must break the signature,
    // in both implementations (3,309 - 3,200 = 109 bytes, 872 bits).
    let mut flipped = 0;
    for byte in (0..C_TILDE_LEN).chain(HINT_START..SIGNATURE_LEN) {
        for bit in 0..8 {
            let mut bad = f.signature;
            bad[byte] ^= 1 << bit;
            assert_eq!(f.verdicts(&bad), (false, false), "byte {byte} bit {bit}");
            flipped += 1;
        }
    }
    assert_eq!(flipped, (C_TILDE_LEN + (SIGNATURE_LEN - HINT_START)) * 8);
}
