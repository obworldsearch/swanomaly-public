//! Pool shares: what they are and how the pool checks one.
//!
//! A pool share is a [`ShareLeaf`] of the open round whose template pays the pool address and whose ticket meets the pool threshold:
//! `2 + k` bits easier than a block (`k` = `pool_share_bits`, 10 by default). A network share is 6 bits easier than a block in the open
//! lottery (`b` = 0, mainnet from block 300) and is taken whatever `k` is: with the default a pool share is 64 times more frequent. The
//! other half of the condition (the replayed attempt counts) is the one of a network share. Every network share is therefore a pool share,
//! and a pool share that is also a network share is forwarded to the node, which may pay it.
//!
//! The pool checks a share the way a node checks a paid one (`swanomaly_state::transition::check_share`): same round, same table and
//! difficulty, the nonce replays to the trace digest the leaf names, the score reaches the share rarity, the ticket is the hash of the
//! digest and the template, and the ticket meets the threshold. Only the ticket threshold differs, through
//! [`miner_core::ticket_wins_pool_share`], the same function the miner uses to decide what to send.

use swanomaly_consensus::lottery::{attempt_seed, ticket, ticket_wins_share};
use swanomaly_primitives::Address;
use swanomaly_primitives::block::ShareLeaf;
use swanomaly_primitives::hash::Hash;
use swanomaly_state::replay::AttemptReplay;
use swanomaly_state::transition::RoundParams;

/// The round the pool is working on, and the terms of its shares.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PoolRound {
    /// Chain id.
    pub chain_id: u32,
    /// Protocol version of the node's template. The node applies an upgrade at its height: the pool follows its templates and keeps no
    /// constant of its own, which would refuse every share from that height on.
    pub version: u32,
    /// Header flags of the node's template.
    pub flags: u32,
    /// The open round: height, parent, drawn table, L and b of the next block.
    pub round: RoundParams,
    /// The pool address: the miner of every template the pool serves.
    pub pool: Address,
    /// `pool_share_bits`.
    pub bits: u32,
}

/// Why a share was not taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ShareError {
    /// The share belongs to another round (the tip moved): not a fault of the worker.
    #[error("the share is not of the open round")]
    Stale,
    /// The share is wrong.
    #[error("{0}")]
    Invalid(&'static str),
}

/// What a share that passed the checks is worth on the chain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShareClass {
    /// It also meets the network share threshold: forward it to the node.
    Network,
    /// It meets the pool threshold only.
    PoolOnly,
}

/// The cheap checks, with no replay: template of the round and paying the pool, ticket recomputed, ticket under the pool threshold.
/// Returns the key of the attempt (its seed, unique per template and nonce) and the class.
pub fn precheck(round: &PoolRound, leaf: &ShareLeaf) -> Result<(Hash, ShareClass), ShareError> {
    let t = &leaf.template;
    if t.chain_id != round.chain_id {
        return Err(ShareError::Invalid("share template is not of this chain"));
    }
    let r = &round.round;
    if t.height != r.height
        || t.prev_hash != r.prev_hash
        || t.table_id != r.table_id
        || t.table_version != r.table_version
        || t.difficulty_bits != r.difficulty_bits
        || t.rarity_bits != r.rarity_bits
    {
        return Err(ShareError::Stale);
    }
    // After the round: a late share of the round before an upgrade is stale, not wrong.
    if t.version != round.version || t.flags != round.flags {
        return Err(ShareError::Invalid("share template is not of the version the node serves"));
    }
    if t.miner != round.pool {
        return Err(ShareError::Invalid("share does not pay the pool address"));
    }
    let template_hash = t.hash().map_err(|_| ShareError::Invalid("share template does not encode"))?;
    let expected = ticket(&leaf.trace_digest, &template_hash);
    if leaf.ticket != expected {
        return Err(ShareError::Invalid("share ticket does not match its trace digest"));
    }
    if !miner_core::ticket_wins_pool_share(&expected, t.difficulty_bits, t.rarity_bits, round.bits) {
        return Err(ShareError::Invalid("share ticket is above the pool threshold"));
    }
    let class = if ticket_wins_share(&expected, t.difficulty_bits, t.rarity_bits) {
        ShareClass::Network
    } else {
        ShareClass::PoolOnly
    };
    Ok((attempt_seed(&template_hash, &leaf.nonce), class))
}

/// The replay: the nonce gives the seed, the table's reference engine gives the trace digest and the score, and the leaf must agree and
/// reach the share rarity. This is the costly step (one simulator run, at most about 10 ms).
pub fn replay_check(leaf: &ShareLeaf, key: &Hash, replay: &dyn AttemptReplay) -> Result<(), ShareError> {
    let t = &leaf.template;
    let replayed = replay
        .replay(t.table_id, t.table_version, key, t.rarity_bits)
        .map_err(|_| ShareError::Invalid("the pool cannot replay this table"))?;
    if replayed.trace_digest != leaf.trace_digest || !replayed.wins_share {
        return Err(ShareError::Invalid("share does not replay to its trace or misses the rarity threshold"));
    }
    Ok(())
}

/// Both steps.
pub fn verify(
    round: &PoolRound,
    leaf: &ShareLeaf,
    replay: &dyn AttemptReplay,
) -> Result<(Hash, ShareClass), ShareError> {
    let (key, class) = precheck(round, leaf)?;
    replay_check(leaf, &key, replay)?;
    Ok((key, class))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use swanomaly_consensus::lottery::trace_digest;
    use swanomaly_primitives::block::Template;
    use swanomaly_primitives::params::{BIT_UNIT, PROTOCOL_VERSION};
    use swanomaly_state::replay::{ReplayError, Replayed};

    /// Every attempt reaches both rarity thresholds; the digest is a hash of the seed. Lets the tests build shares without a simulator.
    pub(crate) struct Stand;
    impl AttemptReplay for Stand {
        fn replay(&self, _: u32, _: u32, seed: &Hash, _: i64) -> Result<Replayed, ReplayError> {
            Ok(Replayed { trace_digest: trace_digest(seed), wins_block: true, wins_share: true })
        }
    }

    struct Weak;
    impl AttemptReplay for Weak {
        fn replay(&self, _: u32, _: u32, seed: &Hash, _: i64) -> Result<Replayed, ReplayError> {
            Ok(Replayed { trace_digest: trace_digest(seed), wins_block: false, wins_share: false })
        }
    }

    const L: i64 = 20 * BIT_UNIT;
    const B: i64 = 6 * BIT_UNIT;

    pub(crate) fn pool_address() -> Address {
        Address::from_ed25519_public_key(&[9; 32])
    }

    pub(crate) fn round(bits: u32) -> PoolRound {
        PoolRound {
            chain_id: 3,
            version: PROTOCOL_VERSION,
            flags: 0,
            round: RoundParams {
                height: 10,
                prev_hash: [1; 32],
                table_id: 1011,
                table_version: 1,
                difficulty_bits: L,
                rarity_bits: B,
            },
            pool: pool_address(),
            bits,
        }
    }

    pub(crate) fn template(r: &PoolRound) -> Template {
        Template {
            version: PROTOCOL_VERSION,
            chain_id: r.chain_id,
            height: r.round.height,
            prev_hash: r.round.prev_hash,
            timestamp: 5,
            table_id: r.round.table_id,
            table_version: r.round.table_version,
            difficulty_bits: r.round.difficulty_bits,
            rarity_bits: r.round.rarity_bits,
            flags: 0,
            tx_root: [0; 32],
            share_root: [0; 32],
            state_root: [0; 32],
            miner: r.pool,
        }
    }

    pub(crate) fn leaf_with(t: &Template, nonce: [u8; 32]) -> ShareLeaf {
        let th = t.hash().unwrap();
        let digest = trace_digest(&attempt_seed(&th, &nonce));
        ShareLeaf { template: t.clone(), nonce, trace_digest: digest, ticket: ticket(&digest, &th) }
    }

    /// Searches nonces until a leaf of the wanted class turns up.
    pub(crate) fn find(r: &PoolRound, want: ShareClass, from: u32) -> ShareLeaf {
        let t = template(r);
        for i in from..2_000_000u32 {
            let mut nonce = [0u8; 32];
            nonce[..4].copy_from_slice(&i.to_le_bytes());
            let leaf = leaf_with(&t, nonce);
            if let Ok((_, class)) = precheck(r, &leaf)
                && class == want
            {
                return leaf;
            }
        }
        panic!("no share found");
    }

    #[test]
    fn a_pool_only_share_and_a_network_share_are_told_apart() {
        let r = round(6);
        let pool_only = find(&r, ShareClass::PoolOnly, 0);
        assert_eq!(verify(&r, &pool_only, &Stand).unwrap().1, ShareClass::PoolOnly);
        let network = find(&r, ShareClass::Network, 0);
        assert_eq!(verify(&r, &network, &Stand).unwrap().1, ShareClass::Network);
        // The attempt key is the seed: distinct nonces, distinct keys; same attempt, same key.
        assert_ne!(precheck(&r, &pool_only).unwrap().0, precheck(&r, &network).unwrap().0);
        assert_eq!(precheck(&r, &pool_only).unwrap().0, precheck(&r, &pool_only).unwrap().0);
    }

    #[test]
    fn in_the_open_lottery_a_network_share_is_taken_with_every_setting() {
        let open = |bits| {
            let mut r = round(bits);
            (r.round.difficulty_bits, r.round.rarity_bits) = (14 * BIT_UNIT, 0);
            r
        };
        for bits in 0..=miner_core::MAX_POOL_SHARE_BITS {
            let r = open(bits);
            // Shares the old threshold (2 bits, then `bits`) refused below 4 bits.
            let t = template(&r);
            let mut seen = 0;
            for i in 0..3_000u32 {
                let mut nonce = [0u8; 32];
                nonce[..4].copy_from_slice(&i.to_le_bytes());
                let leaf = leaf_with(&t, nonce);
                if ticket_wins_share(&leaf.ticket, r.round.difficulty_bits, 0) {
                    assert_eq!(verify(&r, &leaf, &Stand).map(|v| v.1), Ok(ShareClass::Network), "{bits} bits");
                    seen += 1;
                }
            }
            assert!(seen >= 4, "{seen} network shares tried");
        }
        // Above 4 bits there are pool shares that are not network shares; they count for the pool and are not sent to the node.
        let r = open(crate::DEFAULT_POOL_SHARE_BITS);
        assert_eq!(verify(&r, &find(&r, ShareClass::PoolOnly, 0), &Stand).unwrap().1, ShareClass::PoolOnly);
    }

    #[test]
    fn a_share_of_another_round_is_stale_and_a_share_for_another_address_is_invalid() {
        let r = round(6);
        let leaf = find(&r, ShareClass::PoolOnly, 0);
        let mut later = r;
        later.round.height = 11;
        assert_eq!(precheck(&later, &leaf), Err(ShareError::Stale));
        let mut forked = r;
        forked.round.prev_hash = [2; 32];
        assert_eq!(precheck(&forked, &leaf), Err(ShareError::Stale));
        let mut other_pool = r;
        other_pool.pool = Address::from_ed25519_public_key(&[8; 32]);
        assert_eq!(precheck(&other_pool, &leaf), Err(ShareError::Invalid("share does not pay the pool address")));
        // A worker's own payout address in the template would pay the worker, not the pool.
        let mut t = template(&r);
        t.miner = Address::from_ed25519_public_key(&[7; 32]);
        let mut hijack = leaf_with(&t, [3; 32]);
        hijack.template = t;
        assert!(matches!(precheck(&r, &hijack), Err(ShareError::Invalid(_))));
    }

    #[test]
    fn tampering_is_refused() {
        let r = round(6);
        let leaf = find(&r, ShareClass::PoolOnly, 0);
        let mut ticket_forged = leaf.clone();
        ticket_forged.ticket = [0; 32];
        assert_eq!(
            precheck(&r, &ticket_forged),
            Err(ShareError::Invalid("share ticket does not match its trace digest"))
        );
        // A forged digest whose ticket is recomputed to be under the threshold still fails the replay.
        let t = template(&r);
        let th = t.hash().unwrap();
        for i in 0..2_000_000u32 {
            let digest = trace_digest(&i.to_le_bytes());
            let tk = ticket(&digest, &th);
            if miner_core::ticket_wins_pool_share(&tk, L, B, 6) {
                let forged = ShareLeaf { template: t.clone(), nonce: [5; 32], trace_digest: digest, ticket: tk };
                assert!(precheck(&r, &forged).is_ok(), "the cheap checks pass");
                assert_eq!(
                    verify(&r, &forged, &Stand),
                    Err(ShareError::Invalid("share does not replay to its trace or misses the rarity threshold"))
                );
                break;
            }
        }
        // A score under the share rarity is refused even with a good ticket.
        assert!(matches!(verify(&r, &leaf, &Weak), Err(ShareError::Invalid(_))));
    }

    #[test]
    fn a_ticket_above_the_threshold_is_refused_and_an_easier_threshold_takes_it() {
        let strict = round(0);
        let easy = round(12);
        // A share that only the easy threshold takes.
        let leaf = find(&easy, ShareClass::PoolOnly, 0);
        assert_eq!(precheck(&strict, &leaf), Err(ShareError::Invalid("share ticket is above the pool threshold")));
        assert!(precheck(&easy, &leaf).is_ok());
    }
}
