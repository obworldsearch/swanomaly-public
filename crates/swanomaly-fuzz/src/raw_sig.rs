//! Raw-bytes targets on the signature verifiers (gate 4 of ADR 0144, finding S2): `mldsa::verify` and `auth::verify` are fed raw keys
//! (1,952 bytes of ML-DSA-65, 32 of Ed25519) and raw signatures (3,309 and 64 bytes), mutated. Every other target decodes Borsh first and
//! so never reaches the verifier with a key or a signature the decoder would refuse; these two skip the decoder.
//!
//! The verifiers must never panic, whatever the bytes. They must also never accept anything but a known-valid signature: an accepted
//! input that is not one of the seeds' own (key, signature, context, message) is a forgery or a malleability bug and fails the target.
//!
//! Layouts (a field that is cut short is zero-padded, so deleting a byte shifts the later fields instead of ending the input):
//!
//! * `mldsa-verify`: `public key (1,952) | signature (3,309) | selector (1) | rest`. Selector 0: the context is the consensus one
//!   (`swanomaly/v1/tx-ml-dsa-65`) and the message is `rest`; selector `n` > 0: the context is the first `min(n, len)` bytes of `rest`
//!   and the message is the remainder.
//! * `auth-verify`: `flags (1) | Ed25519 key (32) | ML-DSA key (1,952) | Ed25519 signature (64) | ML-DSA signature (3,309) | message`.
//!   Bit 0 of `flags` makes the key hybrid (else Ed25519 only), bit 1 the signature (so the scheme-mismatch refusal is reached).
//!
//! The mutations are the generic ones of the framework plus region-aware ones: the commitment hash `c~` (48 bytes), the response `z`
//! (set a coefficient to the values around the bound `gamma1 - beta`), the hint (counts, slots, order, padding) and the public key
//! (`rho`, the `t1` rows). The seeds include the response-norm corpus of the gate 4 tests (signatures at the bound).

use std::collections::HashSet;

use swanomaly_crypto::auth;
use swanomaly_crypto::ed25519;
use swanomaly_crypto::mldsa::{self, KeyPair, PUBLIC_KEY_LEN, SIGNATURE_LEN};
use swanomaly_primitives::tags::TX_ML_DSA_65;
use swanomaly_primitives::transaction::{AuthKey, AuthSig};

use crate::{Outcome, Rng, Target};

/// The response-norm corpus of `swanomaly-crypto`'s tests (signatures whose `z` is at the bound).
const ZNORM_CORPUS: &str = include_str!("../../swanomaly-crypto/tests/data/mldsa-znorm-corpus.txt");

const C_TILDE_LEN: usize = 48;
const Z_LEN: usize = 5 * 640;
const HINT_START: usize = C_TILDE_LEN + Z_LEN; // 3,248
const OMEGA: usize = 55;
const COUNTS_START: usize = HINT_START + OMEGA; // 3,303
const ROW_LEN: usize = 320;

/// Where the ML-DSA key and signature sit in an input of a raw target.
#[derive(Clone, Copy)]
pub struct Layout {
    pk_at: usize,
    sig_at: usize,
    /// Total length of the fixed fields.
    fixed: usize,
}

const MLDSA_LAYOUT: Layout = Layout { pk_at: 0, sig_at: PUBLIC_KEY_LEN, fixed: PUBLIC_KEY_LEN + SIGNATURE_LEN + 1 };
const AUTH_LAYOUT: Layout =
    Layout { pk_at: 1 + 32, sig_at: 1 + 32 + PUBLIC_KEY_LEN + 64, fixed: 1 + 32 + PUBLIC_KEY_LEN + 64 + SIGNATURE_LEN };

/// The layout of the target called `name`, when it is a raw target.
#[must_use]
pub fn layout(name: &str) -> Option<Layout> {
    match name {
        "mldsa-verify" => Some(MLDSA_LAYOUT),
        "auth-verify" => Some(AUTH_LAYOUT),
        _ => None,
    }
}

/// `N` bytes of `d` from `at`, zero-padded when `d` ends first.
fn field<const N: usize>(d: &[u8], at: usize) -> [u8; N] {
    let mut out = [0u8; N];
    if let Some(tail) = d.get(at..) {
        let n = tail.len().min(N);
        if let (Some(dst), Some(src)) = (out.get_mut(..n), tail.get(..n)) {
            dst.copy_from_slice(src);
        }
    }
    out
}

/// Everything the `mldsa-verify` target reads from an input.
struct MlDsaInput {
    pk: [u8; PUBLIC_KEY_LEN],
    sig: [u8; SIGNATURE_LEN],
    context: Vec<u8>,
    message: Vec<u8>,
}

fn parse_mldsa(d: &[u8]) -> MlDsaInput {
    let rest = d.get(PUBLIC_KEY_LEN + SIGNATURE_LEN..).unwrap_or_default();
    let (selector, rest) = rest.split_first().map_or((0u8, &[][..]), |(s, r)| (*s, r));
    let (context, message) = if selector == 0 {
        (TX_ML_DSA_65.as_bytes(), rest)
    } else {
        rest.split_at_checked(usize::from(selector)).unwrap_or((rest, &[]))
    };
    MlDsaInput { pk: field(d, 0), sig: field(d, PUBLIC_KEY_LEN), context: context.to_vec(), message: message.to_vec() }
}

fn mldsa_input(pk: &[u8; PUBLIC_KEY_LEN], sig: &[u8; SIGNATURE_LEN], context: &[u8], message: &[u8]) -> Vec<u8> {
    let mut d = Vec::with_capacity(PUBLIC_KEY_LEN + SIGNATURE_LEN + 1 + context.len() + message.len());
    d.extend_from_slice(pk);
    d.extend_from_slice(sig);
    if context == TX_ML_DSA_65.as_bytes() {
        d.push(0);
    } else {
        d.push(u8::try_from(context.len()).unwrap_or(u8::MAX));
        d.extend_from_slice(context);
    }
    d.extend_from_slice(message);
    d
}

/// A key pair from a one-byte seed and its valid signatures of a few messages under a few contexts.
fn mldsa_seeds() -> (Vec<Vec<u8>>, HashSet<Vec<u8>>) {
    let mut seeds = Vec::new();
    for (n, key_seed) in [[1u8; 32], [2u8; 32]].iter().enumerate() {
        let key = KeyPair::from_seed(key_seed);
        let pk = key.public_key();
        let long_context = vec![0xA5u8; 255];
        let messages: [&[u8]; 4] = [b"", b"m", &[9u8; 32], &[7u8; 300]];
        let contexts: [&[u8]; 3] = [TX_ML_DSA_65.as_bytes(), b"ctx", &long_context];
        for (i, message) in messages.iter().enumerate() {
            let context = contexts.get((i + n) % 3).copied().unwrap_or_default();
            if let Ok(sig) = key.sign_deterministic(message, context) {
                seeds.push(mldsa_input(&pk, &sig, context, message));
            }
        }
    }
    // The response-norm corpus: signatures at the bound (accepted just under it, refused at it) and the conforming ones.
    let (mut pk, mut message) = (None, Vec::new());
    for line in ZNORM_CORPUS.lines().filter(|l| !l.starts_with('#')) {
        let f: Vec<&str> = line.split(' ').collect();
        match f.first().copied() {
            Some("PK") => {
                pk = f.get(1).and_then(|h| hex::decode(h).ok()).and_then(|v| <[u8; PUBLIC_KEY_LEN]>::try_from(v).ok());
            }
            Some("M") => message = f.get(1).and_then(|h| hex::decode(h).ok()).unwrap_or_default(),
            Some("C") => {
                let sig =
                    f.get(7).and_then(|h| hex::decode(h).ok()).and_then(|v| <[u8; SIGNATURE_LEN]>::try_from(v).ok());
                if let (Some(pk), Some(sig)) = (pk.as_ref(), sig) {
                    seeds.push(mldsa_input(pk, &sig, TX_ML_DSA_65.as_bytes(), &message));
                }
            }
            _ => {}
        }
    }
    // The inputs that verify are the only ones that may ever be accepted.
    let known = seeds.iter().filter(|d| accepts_mldsa(d)).map(|d| canonical_mldsa(d)).collect();
    (seeds, known)
}

fn accepts_mldsa(d: &[u8]) -> bool {
    let i = parse_mldsa(d);
    mldsa::verify(&i.pk, &i.message, &i.context, &i.sig).is_ok()
}

/// The effective (key, signature, context, message) of an input, flattened: two inputs that mean the same tuple are equal.
fn canonical_mldsa(d: &[u8]) -> Vec<u8> {
    let i = parse_mldsa(d);
    let mut v = i.pk.to_vec();
    v.extend_from_slice(&i.sig);
    v.extend_from_slice(&u32::try_from(i.context.len()).unwrap_or(u32::MAX).to_le_bytes());
    v.extend_from_slice(&i.context);
    v.extend_from_slice(&i.message);
    v
}

fn mldsa_target() -> Target {
    let (seeds, known) = mldsa_seeds();
    Target {
        name: "mldsa-verify",
        seeds,
        run: Box::new(move |d| {
            if accepts_mldsa(d) {
                assert!(
                    known.contains(&canonical_mldsa(d)),
                    "mldsa-verify: accepted an input that is not a known-valid signature (forgery or malleability)"
                );
                Outcome::Accepted
            } else {
                Outcome::Rejected
            }
        }),
    }
}

/// The key, signature and message of an `auth-verify` input.
fn parse_auth(d: &[u8]) -> (AuthKey, AuthSig, Vec<u8>) {
    let flags = d.first().copied().unwrap_or(0);
    let ed_key: [u8; 32] = field(d, 1);
    let ml_key: [u8; PUBLIC_KEY_LEN] = field(d, 33);
    let ed_sig: [u8; 64] = field(d, 33 + PUBLIC_KEY_LEN);
    let ml_sig: [u8; SIGNATURE_LEN] = field(d, 33 + PUBLIC_KEY_LEN + 64);
    let message = d.get(AUTH_LAYOUT.fixed..).unwrap_or_default().to_vec();
    let key = if flags & 1 == 0 {
        AuthKey::Ed25519(ed_key)
    } else {
        AuthKey::Hybrid { ed25519: ed_key, ml_dsa_65: Box::new(ml_key) }
    };
    let sig = if flags & 2 == 0 {
        AuthSig::Ed25519(ed_sig)
    } else {
        AuthSig::Hybrid { ed25519: ed_sig, ml_dsa_65: Box::new(ml_sig) }
    };
    (key, sig, message)
}

fn auth_input(
    flags: u8,
    ed_key: &[u8; 32],
    ml_key: &[u8; PUBLIC_KEY_LEN],
    ed_sig: &[u8; 64],
    ml_sig: &[u8; SIGNATURE_LEN],
    msg: &[u8],
) -> Vec<u8> {
    let mut d = vec![flags];
    d.extend_from_slice(ed_key);
    d.extend_from_slice(ml_key);
    d.extend_from_slice(ed_sig);
    d.extend_from_slice(ml_sig);
    d.extend_from_slice(msg);
    d
}

/// A valid (key, signature, message) of the `auth-verify` target.
type AuthTuple = (AuthKey, AuthSig, Vec<u8>);

fn auth_seeds() -> (Vec<Vec<u8>>, Vec<AuthTuple>) {
    let mut seeds = Vec::new();
    for seed in [[3u8; 32], [4u8; 32]] {
        let pair = auth::HybridKeyPair::from_ed25519_seed(&seed);
        let ed = ed25519::KeyPair::from_secret(&seed);
        let message = [0x42u8; 32];
        let (
            AuthKey::Hybrid { ed25519: ed_key, ml_dsa_65: ml_key },
            Ok(AuthSig::Hybrid { ed25519: ed_sig, ml_dsa_65: ml_sig }),
        ) = (pair.public_key(), pair.sign_deterministic(&message))
        else {
            continue;
        };
        // Valid hybrid, valid Ed25519-only, and the two scheme mismatches.
        seeds.push(auth_input(3, &ed_key, &ml_key, &ed_sig, &ml_sig, &message));
        seeds.push(auth_input(
            0,
            &ed.public_key(),
            &[0; PUBLIC_KEY_LEN],
            &ed.sign(&message),
            &[0; SIGNATURE_LEN],
            &message,
        ));
        seeds.push(auth_input(1, &ed_key, &ml_key, &ed_sig, &ml_sig, &message));
        seeds.push(auth_input(2, &ed_key, &ml_key, &ed_sig, &ml_sig, &message));
    }
    let known = seeds.iter().map(|d| parse_auth(d)).filter(|(k, s, m)| auth::verify(k, m, s).is_ok()).collect();
    (seeds, known)
}

fn auth_target() -> Target {
    let (seeds, known) = auth_seeds();
    Target {
        name: "auth-verify",
        seeds,
        run: Box::new(move |d| {
            let (key, sig, message) = parse_auth(d);
            if auth::verify(&key, &message, &sig).is_ok() {
                assert!(
                    known.iter().any(|(k, s, m)| *k == key && *s == sig && *m == message),
                    "auth-verify: accepted an input that is not a known-valid signature (forgery or malleability)"
                );
                Outcome::Accepted
            } else {
                Outcome::Rejected
            }
        }),
    }
}

/// The two raw targets.
#[must_use]
pub fn targets() -> Vec<Target> {
    vec![mldsa_target(), auth_target()]
}

// ---------------------------------------------------------------------------------------------------------------------------------
// Region-aware mutations

fn put(out: &mut [u8], at: usize, byte: u8) {
    if let Some(b) = out.get_mut(at) {
        *b = byte;
    }
}

/// Sets the 20-bit field `index` (0..1280) of the packed `z` of the signature at `sig_at` to `value`.
fn set_z_field(out: &mut [u8], sig_at: usize, index: usize, value: u32) {
    for bit in 0..20 {
        let at = (index * 20 + bit) / 8 + sig_at + C_TILDE_LEN;
        // `index * 20 + bit` is the bit position within the 1,280-coefficient stream: the polynomials are laid out one after the other.
        let mask = 1u8 << ((index * 20 + bit) % 8);
        if let Some(b) = out.get_mut(at) {
            if (value >> bit) & 1 == 1 {
                *b |= mask;
            } else {
                *b &= !mask;
            }
        }
    }
}

/// Packed `gamma1 - z` for the values of `z` around the bound `gamma1 - beta = 524,092`, and the extremes of the 20-bit field.
const Z_FIELDS: [u32; 14] = [
    0,         // z = 524,288
    1,         // 524,287
    195,       // 524,093 (refused)
    196,       // 524,092 (refused, the bound)
    197,       // 524,091 (accepted)
    198,       // 524,090
    524_288,   // z = 0
    1_048_379, // z = -524,091 (accepted)
    1_048_380, // z = -524,092 (refused)
    1_048_381, // z = -524,093
    1_048_574, // z = -524,286
    1_048_575, // z = -524,287 (the extreme of the field)
    0xF_FFFF,  // all ones
    0x8_0000,  // the middle
];

/// One region-aware mutation of `input` (a raw-target input laid out as `layout`).
#[must_use]
pub fn mutate_regions(rng: &mut Rng, input: &[u8], other: &[u8], layout: Layout) -> Vec<u8> {
    let mut out = input.to_vec();
    if out.len() < layout.fixed {
        out.resize(layout.fixed, 0);
    }
    let sig = layout.sig_at;
    match rng.below(14) {
        // c~: the commitment hash.
        0 => {
            let (i, bit) = (rng.below(C_TILDE_LEN), rng.below(8));
            if let Some(b) = out.get_mut(sig + i) {
                *b ^= 1 << bit;
            }
        }
        1 => (0..C_TILDE_LEN).for_each(|i| put(&mut out, sig + i, rng.byte())),
        2 => {
            let fill = [0x00, 0xFF][rng.below(2)];
            (0..C_TILDE_LEN).for_each(|i| put(&mut out, sig + i, fill));
        }
        3 => {
            // c~ of another seed on this response and hint.
            for i in 0..C_TILDE_LEN {
                put(&mut out, sig + i, other.get(sig + i).copied().unwrap_or(0));
            }
        }
        // z: a coefficient at the values around the bound.
        4 | 5 => {
            let index = rng.below(5 * 256);
            let value = Z_FIELDS.get(rng.below(Z_FIELDS.len())).copied().unwrap_or(0);
            set_z_field(&mut out, sig, index, value);
        }
        // The hint: running counts.
        6 => {
            let row = rng.below(6);
            let value = [0, 1, 54, 55, 56, 0xFF, rng.byte()][rng.below(7)];
            put(&mut out, sig + COUNTS_START + row, value);
        }
        // The hint: index slots (not ascending, repeated, past the polynomial, in the padding).
        7 => put(&mut out, sig + HINT_START + rng.below(OMEGA), rng.byte()),
        8 => {
            let i = rng.below(OMEGA - 1);
            let (a, b) = (
                out.get(sig + HINT_START + i).copied().unwrap_or(0),
                out.get(sig + HINT_START + i + 1).copied().unwrap_or(0),
            );
            put(&mut out, sig + HINT_START + i, b);
            put(&mut out, sig + HINT_START + i + 1, a);
        }
        9 => {
            let i = rng.below(OMEGA - 1);
            let a = out.get(sig + HINT_START + i).copied().unwrap_or(0);
            put(&mut out, sig + HINT_START + i + 1, a);
        }
        10 => {
            // A hint that is full and ascending in the first row, with matching counts: the largest legal encoding.
            for i in 0..OMEGA {
                put(&mut out, sig + HINT_START + i, u8::try_from(i * 4).unwrap_or(0));
            }
            for row in 0..6 {
                put(&mut out, sig + COUNTS_START + row, u8::try_from(OMEGA).unwrap_or(0));
            }
        }
        // The public key: rho, and the rows of t1.
        11 => {
            let (i, bit) = (rng.below(32), rng.below(8));
            if let Some(b) = out.get_mut(layout.pk_at + i) {
                *b ^= 1 << bit;
            }
        }
        12 => {
            let start = layout.pk_at + 32 + rng.below(6) * ROW_LEN;
            match rng.below(3) {
                0 => (0..ROW_LEN).for_each(|i| put(&mut out, start + i, 0)),
                1 => (0..ROW_LEN).for_each(|i| put(&mut out, start + i, 0xFF)),
                _ => {
                    // The same row twice.
                    let from = layout.pk_at + 32 + rng.below(6) * ROW_LEN;
                    for i in 0..ROW_LEN {
                        let byte = out.get(from + i).copied().unwrap_or(0);
                        put(&mut out, start + i, byte);
                    }
                }
            }
        }
        _ => {
            let at = layout.pk_at + 32 + rng.below(6 * ROW_LEN);
            if let Some(b) = out.get_mut(at) {
                *b ^= 1 << rng.below(8);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Budget, execute, fuzz, install_quiet_hook};

    #[test]
    fn the_seeds_are_accepted_or_refused_as_expected() {
        install_quiet_hook();
        for t in targets() {
            let accepted = t.seeds.iter().filter(|s| matches!(execute(&t, s), Ok(Outcome::Accepted))).count();
            assert!(execute(&t, &[]).is_ok(), "{}: the empty input", t.name);
            assert!(
                accepted >= 4 && accepted < t.seeds.len(),
                "{}: {accepted} of {} seeds accepted",
                t.name,
                t.seeds.len()
            );
        }
    }

    #[test]
    fn mutations_keep_the_layout() {
        let mut rng = Rng::new(5);
        for (name, seed) in
            [("mldsa-verify", targets()[0].seeds[0].clone()), ("auth-verify", targets()[1].seeds[0].clone())]
        {
            let l = layout(name).unwrap();
            for _ in 0..2_000 {
                let m = mutate_regions(&mut rng, &seed, &seed, l);
                assert_eq!(m.len(), seed.len().max(l.fixed));
            }
        }
    }

    #[test]
    fn a_short_run_finds_nothing() {
        install_quiet_hook();
        for (i, t) in (1u64..).zip(targets()) {
            let report = fuzz(&t, &mut Rng::new(i), Budget::Execs(300));
            assert!(report.crashes.is_empty(), "{}: {:?}", t.name, report.crashes.first().map(|c| &c.message));
        }
    }
}
