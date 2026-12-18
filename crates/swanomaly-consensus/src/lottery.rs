//! Attempt derivation and the two-part lottery (§6.6, §6.7).
//!
//! 1. `template_hash` = H("swanomaly/v1/template", borsh(T)) (see `swanomaly_primitives::block`).
//! 2. A fresh 32-byte secret nonce n per attempt, from a CSPRNG.
//! 3. seed = BLAKE3 `derive_key("swanomaly/v1/seed", template_hash ‖ n)`.
//! 4. The table simulator runs from seed and returns checkpoints, S and the descriptor.
//! 5. D = H("swanomaly/v1/trace", canonical checkpoint bytes).
//! 6. ticket = H("swanomaly/v1/ticket", D ‖ `template_hash`), read as a 256-bit big-endian integer.
//!
//! Block: S ≥ `Cal_t(b)` and ticket < `T_hash(L − b)`.
//! Share: S ≥ `Cal_t(b − 4)` and ticket < `T_hash(L − b − 2)`. A share is 64 times easier.
//! The rarity half (S against the private curve) is evaluated inside obfuscated engines and by
//! the committee; consensus code only sees D, the ticket and the evidence.

use swanomaly_primitives::{Hash, tagged_hash_parts, tags};

use crate::difficulty::{block_target, meets, share_target};

/// Attempt seed (§6.6 step 3).
#[must_use]
pub fn attempt_seed(template_hash: &Hash, nonce: &[u8; 32]) -> [u8; 32] {
    tagged_hash_parts(tags::SEED, &[template_hash, nonce])
}

/// Trace digest D over the canonical checkpoint bytes (§6.6 step 5, §9.5).
#[must_use]
pub fn trace_digest(checkpoint_bytes: &[u8]) -> Hash {
    tagged_hash_parts(tags::TRACE, &[checkpoint_bytes])
}

/// Ticket (§6.6 step 6).
#[must_use]
pub fn ticket(trace_digest: &Hash, template_hash: &Hash) -> Hash {
    tagged_hash_parts(tags::TICKET, &[trace_digest, template_hash])
}

/// The public half of the block condition: ticket < `T_hash(L − b)`.
#[must_use]
pub fn ticket_wins_block(ticket: &Hash, l: i64, rarity_bits: i64) -> bool {
    meets(ticket, &block_target(l, rarity_bits))
}

/// The public half of the share condition: ticket < `T_hash(L − b − 2 bits)`.
#[must_use]
pub fn ticket_wins_share(ticket: &Hash, l: i64, rarity_bits: i64) -> bool {
    meets(ticket, &share_target(l, rarity_bits))
}

/// Golden-vector seed i of a table version (Appendix C.12):
/// `seed_i` = H("swanomaly/v1/golden", `table_id` ‖ version ‖ i), u32 little-endian fields.
#[must_use]
pub fn golden_seed(table_id: u32, version: u32, i: u32) -> [u8; 32] {
    tagged_hash_parts(tags::GOLDEN, &[&table_id.to_le_bytes(), &version.to_le_bytes(), &i.to_le_bytes()])
}

#[cfg(test)]
mod tests {
    use super::*;
    use swanomaly_primitives::params::BIT_UNIT;

    #[test]
    fn seed_binds_template_and_nonce() {
        let a = attempt_seed(&[1; 32], &[2; 32]);
        assert_ne!(a, attempt_seed(&[1; 32], &[3; 32]));
        assert_ne!(a, attempt_seed(&[4; 32], &[2; 32]));
        assert_eq!(a, blake3::derive_key("swanomaly/v1/seed", &[[1u8; 32], [2u8; 32]].concat()));
    }

    #[test]
    fn ticket_binds_template() {
        // Stolen work cannot be re-targeted: the miner address is inside the template.
        assert_ne!(ticket(&[9; 32], &[1; 32]), ticket(&[9; 32], &[2; 32]));
    }

    #[test]
    fn share_hits_about_four_times_as_often_as_block_on_hash() {
        let (l, b) = (14 * BIT_UNIT, 6 * BIT_UNIT); // block hash bits = 8
        let (mut blocks, mut shares) = (0u32, 0u32);
        for i in 0u32..40_000 {
            let t = ticket(&trace_digest(&i.to_le_bytes()), &[0; 32]);
            blocks += u32::from(ticket_wins_block(&t, l, b));
            shares += u32::from(ticket_wins_share(&t, l, b));
        }
        // Expected 156 blocks and 625 shares.
        assert!(blocks > 100 && blocks < 220, "{blocks}");
        assert!(shares > 520 && shares < 730, "{shares}");
    }

    #[test]
    fn golden_seeds_are_distinct() {
        assert_ne!(golden_seed(1011, 1, 0), golden_seed(1011, 1, 1));
        assert_ne!(golden_seed(1011, 1, 0), golden_seed(1011, 2, 0));
    }
}
