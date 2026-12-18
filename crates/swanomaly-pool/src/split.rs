//! The accounting rule: **proportional per round**.
//!
//! The pool address receives rewards on the chain: the winner reward of a block the pool's workers found (credited in that block), and the
//! pay of the pool's paid shares of a round (credited in the next block, one equal amount per paid share). The pool splits each reward
//! among the workers in proportion to the pool shares each worker had in the round that produced it, after its fee:
//!
//! ```text
//! fee      = floor(amount x fee_bps / 10,000)            (fee_bps is capped at 1,000 = 10 %)
//! net      = amount - fee
//! owed(w)  = floor(net x shares(w) / total_shares)        for every worker w of the round
//! remainder = net - sum of owed(w)                         (stays with the pool, and is logged)
//! ```
//!
//! A reward that cannot be attributed (no pool share recorded for that round, or an amount that does not reconcile with the block) is
//! booked as `unattributed` and stays with the pool; the log says so. Nothing is ever distributed that the chain did not credit.
//!
//! **Known weakness.** A proportional scheme pays by shares of one round, so a worker can profit from joining a pool only for the rounds
//! that turn out lucky and leaving after (pool hopping), and a worker who finds blocks and withholds them (block withholding) keeps the pool
//! shares he earned while the pool loses the block reward; the pool cannot see the difference. Pool shares are 2^k times more frequent
//! than network shares, which lowers the variance a worker sees, not these effects. This is a reference scheme, not a claim of optimality.

use crate::ledger::{Counts, Kind, Part, RoundKey, Settled};

/// Name of the accounting scheme, as the pool states it to its workers.
pub const SCHEME: &str = "proportional per round (pool shares)";

/// Hard cap of the pool fee, in basis points: 10 %.
pub const MAX_FEE_BPS: u32 = 1_000;

/// A pool fee that respects the cap.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fee(u32);

/// The fee asked is above the hard cap.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the pool fee is capped at 10 % (1000 basis points); {0} was asked")]
pub struct FeeAboveCap(pub u32);

impl Fee {
    /// A fee in basis points (100 bps = 1 %).
    pub const fn new(bps: u32) -> Result<Fee, FeeAboveCap> {
        if bps > MAX_FEE_BPS { Err(FeeAboveCap(bps)) } else { Ok(Fee(bps)) }
    }

    /// The basis points.
    #[must_use]
    pub const fn bps(self) -> u32 {
        self.0
    }
}

/// How one reward is split.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Distribution {
    /// The fee, kept by the pool.
    pub fee: u64,
    /// The rounding remainder, kept by the pool.
    pub remainder: u64,
    /// What each worker is owed, in worker order; workers owed nothing are left out.
    pub parts: Vec<Part>,
}

/// Splits `amount` among the workers of a round by their share counts. `None` when the round has no share (nothing to divide by).
#[must_use]
pub fn distribute(amount: u64, fee: Fee, counts: &Counts) -> Option<Distribution> {
    let total: u128 = counts.values().map(|c| u128::from(*c)).sum();
    if total == 0 {
        return None;
    }
    let fee_amount = u64::try_from(u128::from(amount) * u128::from(fee.0) / 10_000).unwrap_or(0).min(amount);
    let net = amount - fee_amount;
    let mut parts = Vec::new();
    let mut given: u64 = 0;
    for (worker, count) in counts {
        // net x count / total never exceeds net.
        let part = u64::try_from(u128::from(net) * u128::from(*count) / total).unwrap_or(0);
        if part > 0 {
            given += part;
            parts.push(Part { worker: worker.clone(), amount: part });
        }
    }
    Some(Distribution { fee: fee_amount, remainder: net - given, parts })
}

/// What the pool saw of one block that credited its address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockObservation {
    /// Height of the block (the height the credit joined the balance).
    pub height: u64,
    /// Hash of the block (hex).
    pub hash: String,
    /// The pool address is the miner of the block: the winner reward is in the credit.
    pub winner_is_pool: bool,
    /// Paid shares of the previous round that pay the pool address.
    pub pool_leaves: u32,
    /// The net credit of the pool address in this block (balance change with its own transfers taken out).
    pub credit: u64,
    /// The winner reward the consensus formulas give for this block, when it is needed to split a credit that holds both parts.
    pub winner_expected: Option<u64>,
    /// Round of the winner reward: this block's own round, as (height, hex of parent).
    pub winner_round: RoundKey,
    /// Round of the share pay: the previous block's round, as (height, hex of parent).
    pub share_round: RoundKey,
}

/// Turns one observed credit into the entries to book: one for the winner reward, one for the share pay, as the block holds them.
/// `counts_of` gives the pool-share counts of a round.
pub fn settle_block(obs: &BlockObservation, fee: Fee, counts_of: &dyn Fn(&RoundKey) -> Counts) -> Vec<Settled> {
    if obs.credit == 0 || (!obs.winner_is_pool && obs.pool_leaves == 0) {
        return Vec::new();
    }
    let leaves = u64::from(obs.pool_leaves);
    // A credit with both parts is split by the consensus formula; one that does not reconcile (the divisor is the paid shares) is not guessed at.
    let (winner, shares) = match (obs.winner_is_pool, leaves) {
        (true, 0) => (obs.credit, 0),
        (false, _) => (0, obs.credit),
        (true, _) => match obs.winner_expected {
            Some(w) if obs.credit >= w && (obs.credit - w).is_multiple_of(leaves) => (w, obs.credit - w),
            _ => (0, 0),
        },
    };
    if winner == 0 && shares == 0 {
        return vec![unattributed(obs, obs.credit, &obs.winner_round)];
    }
    let mut out = Vec::new();
    for (kind, amount, round) in [(Kind::Winner, winner, &obs.winner_round), (Kind::Shares, shares, &obs.share_round)] {
        if amount == 0 {
            continue;
        }
        match distribute(amount, fee, &counts_of(round)) {
            Some(d) => out.push(Settled {
                height: obs.height,
                hash: obs.hash.clone(),
                kind,
                round: round.0,
                amount,
                fee: d.fee,
                remainder: d.remainder,
                parts: d.parts,
            }),
            None => out.push(unattributed(obs, amount, round)),
        }
    }
    out
}

fn unattributed(obs: &BlockObservation, amount: u64, round: &RoundKey) -> Settled {
    Settled {
        height: obs.height,
        hash: obs.hash.clone(),
        kind: Kind::Unattributed,
        round: round.0,
        amount,
        fee: 0,
        remainder: amount,
        parts: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counts(v: &[(&str, u64)]) -> Counts {
        v.iter().map(|(w, c)| ((*w).to_string(), *c)).collect()
    }

    #[test]
    fn the_fee_cap_is_hard() {
        assert!(Fee::new(0).is_ok());
        assert_eq!(Fee::new(1_000).unwrap().bps(), 1_000);
        assert_eq!(Fee::new(1_001), Err(FeeAboveCap(1_001)));
        assert!(Fee::new(u32::MAX).is_err());
    }

    #[test]
    fn a_reward_is_split_in_proportion_to_the_shares_of_the_round() {
        let c = counts(&[("a", 1), ("b", 3)]);
        let d = distribute(1_000, Fee::new(0).unwrap(), &c).unwrap();
        assert_eq!(d.fee, 0);
        assert_eq!(d.remainder, 0);
        assert_eq!(d.parts, vec![Part { worker: "a".into(), amount: 250 }, Part { worker: "b".into(), amount: 750 }]);
    }

    #[test]
    fn the_fee_comes_off_first_and_the_remainder_stays_with_the_pool() {
        let c = counts(&[("a", 1), ("b", 1), ("c", 1)]);
        // 10 % of 1,000 = 100 fee; 900 net / 3 = 300 each.
        let d = distribute(1_000, Fee::new(1_000).unwrap(), &c).unwrap();
        assert_eq!((d.fee, d.remainder), (100, 0));
        // 1,001: fee 100, net 901, 300 each, remainder 1.
        let d = distribute(1_001, Fee::new(1_000).unwrap(), &c).unwrap();
        assert_eq!((d.fee, d.remainder), (100, 1));
        assert_eq!(d.parts.iter().map(|p| p.amount).sum::<u64>() + d.fee + d.remainder, 1_001);
    }

    #[test]
    fn nothing_is_created_or_lost_for_any_split() {
        for amount in [0u64, 1, 7, 999, 1_000_003, u64::MAX / 3] {
            for bps in [0u32, 1, 250, 1_000] {
                let c = counts(&[("a", 5), ("b", 1), ("c", 1_000_000)]);
                let d = distribute(amount, Fee::new(bps).unwrap(), &c).unwrap();
                let total: u128 = d.parts.iter().map(|p| u128::from(p.amount)).sum::<u128>()
                    + u128::from(d.fee)
                    + u128::from(d.remainder);
                assert_eq!(total, u128::from(amount), "amount {amount} fee {bps}");
                assert!(u128::from(d.fee) <= u128::from(amount) * 1_000 / 10_000);
            }
        }
    }

    #[test]
    fn a_round_without_shares_cannot_be_split() {
        assert_eq!(distribute(1_000, Fee::new(0).unwrap(), &Counts::new()), None);
        assert_eq!(distribute(1_000, Fee::new(0).unwrap(), &counts(&[("a", 0)])), None);
    }

    fn obs(winner: bool, leaves: u32, credit: u64, expected: Option<u64>) -> BlockObservation {
        BlockObservation {
            height: 100,
            hash: "h100".into(),
            winner_is_pool: winner,
            pool_leaves: leaves,
            credit,
            winner_expected: expected,
            winner_round: (100, "p100".into()),
            share_round: (99, "p99".into()),
        }
    }

    fn book(round: &RoundKey) -> Counts {
        match round.0 {
            100 => counts(&[("a", 1), ("b", 1)]),
            99 => counts(&[("a", 3), ("c", 1)]),
            _ => Counts::new(),
        }
    }

    #[test]
    fn a_share_credit_goes_to_the_shares_of_the_previous_round() {
        let s = settle_block(&obs(false, 2, 800, None), Fee::new(0).unwrap(), &book);
        assert_eq!(s.len(), 1);
        assert_eq!((s[0].kind, s[0].round, s[0].amount), (Kind::Shares, 99, 800));
        assert_eq!(
            s[0].parts,
            vec![Part { worker: "a".into(), amount: 600 }, Part { worker: "c".into(), amount: 200 }]
        );
    }

    #[test]
    fn a_winner_credit_goes_to_the_shares_of_the_round_of_the_block() {
        let s = settle_block(&obs(true, 0, 270, None), Fee::new(0).unwrap(), &book);
        assert_eq!((s[0].kind, s[0].round), (Kind::Winner, 100));
        assert_eq!(s[0].parts.len(), 2);
    }

    #[test]
    fn a_credit_with_both_parts_is_split_by_the_consensus_formula() {
        // Winner 270, two paid pool shares of 400 each.
        let s = settle_block(&obs(true, 2, 1_070, Some(270)), Fee::new(0).unwrap(), &book);
        assert_eq!(s.len(), 2);
        assert_eq!((s[0].kind, s[0].amount, s[0].round), (Kind::Winner, 270, 100));
        assert_eq!((s[1].kind, s[1].amount, s[1].round), (Kind::Shares, 800, 99));
        // A formula that does not reconcile with the credit books it unattributed: it stays with the pool.
        let s = settle_block(&obs(true, 2, 1_071, Some(270)), Fee::new(0).unwrap(), &book);
        assert_eq!(s.len(), 1);
        assert_eq!((s[0].kind, s[0].amount, s[0].remainder), (Kind::Unattributed, 1_071, 1_071));
        assert_eq!(s[0].parts.len(), 0);
        let s = settle_block(&obs(true, 2, 1_070, None), Fee::new(0).unwrap(), &book);
        assert_eq!(s[0].kind, Kind::Unattributed);
    }

    #[test]
    fn nothing_for_a_block_that_paid_the_pool_nothing_and_unattributed_when_no_shares_are_known() {
        assert_eq!(settle_block(&obs(false, 0, 500, None), Fee::new(0).unwrap(), &book).len(), 0);
        assert_eq!(settle_block(&obs(true, 0, 0, None), Fee::new(0).unwrap(), &book).len(), 0);
        let mut o = obs(false, 1, 400, None);
        o.share_round = (50, "x".into());
        let s = settle_block(&o, Fee::new(0).unwrap(), &book);
        assert_eq!((s[0].kind, s[0].remainder), (Kind::Unattributed, 400));
    }
}
