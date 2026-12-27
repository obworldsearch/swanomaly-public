//! The accounting rule, chosen by the operator with `--scheme`: **proportional per round** (the default) or **solo**. This file is the
//! whole redistribution rule of the pool. It is the extension point: an operator who wants another rule adds a [`Scheme`] variant (or
//! fields to one), splits in [`settle_block`], and keeps the conservation test (fee + parts + remainder = what the chain credited). The
//! loyalty rule of the solo scheme is the worked example: [`Scheme::Solo`] with `loyalty_rounds`.
//!
//! **Proportional.** A block lists and pays paid shares of its own round (ADR 0177). The pool address receives rewards on the chain: the
//! winner reward of a block the pool's workers found, with the part its builder keeps of every share the block lists, and the miner's part
//! of the pool's own paid shares listed by that block (one equal amount per paid share). The pool splits each reward among the workers in
//! proportion to the pool shares each worker had in the round of the block, after its fee:
//!
//! ```text
//! fee      = floor(amount x fee_bps / 10,000)            (fee_bps is capped at 1,000 = 10 %)
//! net      = amount - fee
//! owed(w)  = floor(net x shares(w) / total_shares)        for every worker w of the round
//! remainder = net - sum of owed(w)                         (stays with the pool, and is logged)
//! ```
//!
//! **Solo** ([`Scheme::Solo`]). The winner reward goes to the worker who found the block: after the fee, `finder_bps` of it (all of it
//! by default) is the finder's and the rest, if any, is split among the pool shares of that round, or, with `loyalty_rounds` > 1,
//! among the pool shares of the last `loyalty_rounds` rounds (a "solo loyalty" rule: who stays earns a part of every block). The pay of
//! each of the pool's paid shares goes to the worker who sent that share. Nothing in this rule is known to the chain: who found a block or sent a share is what
//! the pool recorded.
//!
//! A reward that cannot be attributed (no pool share recorded for that round, or an amount that does not reconcile with the block) is
//! booked as `unattributed` and stays with the pool; the log says so. Nothing is ever distributed that the chain did not credit.
//!
//! **Known weakness.** A proportional scheme pays by shares of one round, so a worker can profit from joining a pool only for the rounds
//! that turn out lucky and leaving after (pool hopping), and a worker who finds blocks and withholds them (block withholding) keeps the pool
//! shares he earned while the pool loses the block reward; the pool cannot see the difference. Pool shares are 2^k times more frequent
//! than network shares, which lowers the variance a worker sees, not these effects. This is a reference scheme, not a claim of optimality.

use swanomaly_primitives::params::{BPS_DENOMINATOR, SHARE_PRODUCER_BPS};

use crate::ledger::{Counts, Kind, Part, RoundKey, Settled};

/// Name of the proportional scheme, as the pool states it to its workers.
pub const SCHEME: &str = "proportional per round (pool shares)";

/// The whole of a reward, in basis points.
pub const ALL_BPS: u32 = 10_000;

/// The accounting scheme of a pool.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Scheme {
    /// Every reward is split by the pool shares of the round that produced it.
    #[default]
    Proportional,
    /// A block's reward to its finder, the pay of a paid share to its sender.
    Solo {
        /// The part of the winner reward (after the fee) that goes to the finder, in basis points; the rest is split by the pool
        /// shares of the round. 10,000 is a plain solo pool.
        finder_bps: u32,
        /// The rounds (the block's own and the ones before it) whose pool shares split the rest of the winner reward; 0 or 1: the
        /// block's own round. At most [`MAX_LOYALTY_ROUNDS`].
        loyalty_rounds: u32,
    },
}

/// The longest loyalty window: the rounds the pool keeps in memory (the reward maturity, 720 blocks).
pub const MAX_LOYALTY_ROUNDS: u32 = 720;

impl Scheme {
    /// The name the pool states to its workers (`GetPoolInfo.scheme`).
    #[must_use]
    pub fn name(self) -> String {
        match self {
            Scheme::Proportional => SCHEME.to_string(),
            Scheme::Solo { finder_bps, loyalty_rounds } => {
                let rest = match loyalty_rounds {
                    0 | 1 => String::new(),
                    n => format!("rest by the shares of the last {n} rounds, "),
                };
                format!(
                    "solo (block finder {}.{:02} %, {rest}share pay to its sender)",
                    finder_bps / 100,
                    finder_bps % 100
                )
            }
        }
    }
}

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
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BlockObservation {
    /// Height of the block (the height the credit joined the balance).
    pub height: u64,
    /// Hash of the block (hex).
    pub hash: String,
    /// The pool address is the miner of the block: the winner reward is in the credit.
    pub winner_is_pool: bool,
    /// Paid shares the block lists that pay the pool address.
    pub pool_leaves: u32,
    /// All the paid shares the block lists, of every miner: the builder of a block keeps a part of each.
    pub listed_leaves: u32,
    /// The net credit of the pool address in this block (balance change with its own transfers taken out).
    pub credit: u64,
    /// The winner reward the consensus formulas give for this block, when it is needed to split a credit that holds both parts.
    pub winner_expected: Option<u64>,
    /// The round of this block, as (height, hex of parent): it produced the winner reward and the shares the block lists.
    pub round: RoundKey,
    /// The worker who sent the winning attempt of this block, when the pool recorded it. Used by the solo scheme.
    pub finder: Option<String>,
    /// The sender of each of the pool's paid shares, one entry per paid share, `None` for one the pool did not record. Used by the
    /// solo scheme.
    pub leaf_owners: Vec<Option<String>>,
    /// The pool shares of the loyalty window of this block, when the solo scheme has one: it splits what the finder does not get.
    /// `None`: the block's own round does.
    pub loyalty: Option<Counts>,
}

/// Solo, the winner reward: `finder_bps` of the net to the finder, the rest by the shares of the round. `None` without a finder.
fn solo_winner(amount: u64, fee: Fee, finder: Option<&str>, finder_bps: u32, counts: &Counts) -> Option<Distribution> {
    let finder = finder?;
    let fee_amount = distribute(amount, fee, &Counts::from([(finder.to_string(), 1)]))?.fee;
    let net = amount - fee_amount;
    let first = u64::try_from(u128::from(net) * u128::from(finder_bps.min(ALL_BPS)) / u128::from(ALL_BPS)).unwrap_or(0);
    let rest = net - first;
    let mut owed = std::collections::BTreeMap::<String, u64>::new();
    owed.insert(finder.to_string(), first);
    if rest > 0
        && let Some(shared) = distribute(rest, Fee(0), counts)
    {
        for part in shared.parts {
            *owed.entry(part.worker).or_insert(0) += part.amount;
        }
    }
    Some(of_parts(fee_amount, net, owed))
}

/// Solo, the share pay: each paid share's part of the net to the worker who sent it. `None` when no sender is known.
fn solo_shares(amount: u64, fee: Fee, owners: &[Option<String>]) -> Option<Distribution> {
    let total = u128::try_from(owners.len()).unwrap_or(u128::MAX);
    let mut counts = Counts::new();
    for owner in owners.iter().flatten() {
        *counts.entry(owner.clone()).or_insert(0) += 1;
    }
    if counts.is_empty() {
        return None;
    }
    let fee_amount = distribute(amount, fee, &counts)?.fee;
    let net = amount - fee_amount;
    // A paid share whose sender is not known keeps its part in the pool (the remainder).
    let owed = counts
        .into_iter()
        .map(|(w, n)| (w, u64::try_from(u128::from(net) * u128::from(n) / total).unwrap_or(0)))
        .collect();
    Some(of_parts(fee_amount, net, owed))
}

fn of_parts(fee: u64, net: u64, owed: std::collections::BTreeMap<String, u64>) -> Distribution {
    let parts: Vec<Part> =
        owed.into_iter().filter(|(_, amount)| *amount > 0).map(|(worker, amount)| Part { worker, amount }).collect();
    let given: u64 = parts.iter().map(|p| p.amount).sum();
    Distribution { fee, remainder: net - given, parts }
}

/// What a block the pool built pays the pool's own paid shares. `rest` is its credit without the winner reward: the builder's part of each
/// of the `listed` shares and the miner's part of the `own` ones, every share being worth the same. `None` when no worth gives `rest`.
fn own_share_pay(rest: u64, listed: u64, own: u64) -> Option<u64> {
    // The builder's part and the miner's part of a share worth `value`, rounded as the chain rounds them.
    let parts = |value: u128| {
        let builder = value * u128::from(SHARE_PRODUCER_BPS) / u128::from(BPS_DENOMINATOR);
        (builder, value - builder)
    };
    let credit = |value: u128| {
        let (builder, miner) = parts(value);
        builder * u128::from(listed) + miner * u128::from(own)
    };
    // `credit` grows with the worth of a share and, the pool's shares being among the listed ones, reaches `rest` by `rest`.
    let (mut low, mut high) = (0u128, u128::from(rest));
    while low < high {
        let mid = u128::midpoint(low, high);
        if credit(mid) < u128::from(rest) {
            low = mid + 1;
        } else {
            high = mid;
        }
    }
    if credit(low) != u128::from(rest) {
        return None;
    }
    u64::try_from(parts(low).1 * u128::from(own)).ok()
}

/// Turns one observed credit into the entries to book: one for the winner reward, one for the share pay, as the block holds them.
/// `counts_of` gives the pool-share counts of a round.
pub fn settle_block(
    obs: &BlockObservation,
    fee: Fee,
    scheme: Scheme,
    counts_of: &dyn Fn(&RoundKey) -> Counts,
) -> Vec<Settled> {
    if obs.credit == 0 || (!obs.winner_is_pool && obs.pool_leaves == 0) {
        return Vec::new();
    }
    let leaves = u64::from(obs.pool_leaves);
    // A credit with both parts is split by the consensus formulas; one that does not reconcile with them is not guessed at. The builder's
    // part of the listed shares belongs to the block, so it goes with the winner reward.
    let (winner, shares) = match (obs.winner_is_pool, leaves) {
        (true, 0) => (obs.credit, 0),
        (false, _) => (0, obs.credit),
        (true, _) => obs
            .winner_expected
            .and_then(|w| own_share_pay(obs.credit.checked_sub(w)?, u64::from(obs.listed_leaves), leaves))
            .map_or((0, 0), |shares| (obs.credit - shares, shares)),
    };
    if winner == 0 && shares == 0 {
        return vec![unattributed(obs, obs.credit, &obs.round)];
    }
    let mut out = Vec::new();
    let round = &obs.round;
    for (kind, amount) in [(Kind::Winner, winner), (Kind::Shares, shares)] {
        if amount == 0 {
            continue;
        }
        let split = match (scheme, kind) {
            (Scheme::Solo { finder_bps, .. }, Kind::Winner) => {
                let rest = obs.loyalty.clone().unwrap_or_else(|| counts_of(round));
                solo_winner(amount, fee, obs.finder.as_deref(), finder_bps, &rest)
            }
            (Scheme::Solo { .. }, _) => solo_shares(amount, fee, &obs.leaf_owners),
            (Scheme::Proportional, _) => distribute(amount, fee, &counts_of(round)),
        };
        match split {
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
            listed_leaves: leaves,
            credit,
            winner_expected: expected,
            round: (100, "p100".into()),
            ..BlockObservation::default()
        }
    }

    fn book(round: &RoundKey) -> Counts {
        match round.0 {
            100 => counts(&[("a", 3), ("b", 1)]),
            _ => Counts::new(),
        }
    }

    #[test]
    fn a_share_credit_goes_to_the_shares_of_the_round_of_the_block() {
        let s = settle_block(&obs(false, 2, 800, None), Fee::new(0).unwrap(), Scheme::Proportional, &book);
        assert_eq!(s.len(), 1);
        assert_eq!((s[0].kind, s[0].round, s[0].amount), (Kind::Shares, 100, 800));
        assert_eq!(s[0].parts, vec![part("a", 600), part("b", 200)]);
    }

    #[test]
    fn a_winner_credit_goes_to_the_shares_of_the_round_of_the_block() {
        let s = settle_block(&obs(true, 0, 270, None), Fee::new(0).unwrap(), Scheme::Proportional, &book);
        assert_eq!((s[0].kind, s[0].round), (Kind::Winner, 100));
        assert_eq!(s[0].parts.len(), 2);
    }

    #[test]
    fn a_credit_with_both_parts_is_split_by_the_consensus_formula() {
        // Winner 270, two paid shares worth 400 each, both of the pool: it has both halves of each.
        let s = settle_block(&obs(true, 2, 1_070, Some(270)), Fee::new(0).unwrap(), Scheme::Proportional, &book);
        assert_eq!(s.len(), 2);
        assert_eq!((s[0].kind, s[0].amount, s[0].round), (Kind::Winner, 670, 100));
        assert_eq!((s[1].kind, s[1].amount, s[1].round), (Kind::Shares, 400, 100));
        // A formula that does not reconcile with the credit books it unattributed: it stays with the pool.
        let s = settle_block(&obs(true, 2, 1_071, Some(270)), Fee::new(0).unwrap(), Scheme::Proportional, &book);
        assert_eq!(s.len(), 1);
        assert_eq!((s[0].kind, s[0].amount, s[0].remainder), (Kind::Unattributed, 1_071, 1_071));
        assert_eq!(s[0].parts.len(), 0);
        let s = settle_block(&obs(true, 2, 1_070, None), Fee::new(0).unwrap(), Scheme::Proportional, &book);
        assert_eq!(s[0].kind, Kind::Unattributed);
    }

    #[test]
    fn the_builders_part_of_every_listed_share_goes_with_the_block() {
        // A share worth 1,001 is 500 for the builder and 501 for its miner. The pool built a block listing three shares, two of its own.
        let credit = 270 + 500 * 3 + 501 * 2;
        let o = BlockObservation { listed_leaves: 3, ..obs(true, 2, credit, Some(270)) };
        let s = settle_block(&o, Fee::new(0).unwrap(), Scheme::Proportional, &book);
        assert_eq!((s[0].kind, s[0].amount, s[1].kind, s[1].amount), (Kind::Winner, 1_770, Kind::Shares, 1_002));
        // A credit that no worth of a share gives is not split.
        let o = BlockObservation { credit: credit + 1, ..o };
        let s = settle_block(&o, Fee::new(0).unwrap(), Scheme::Proportional, &book);
        assert_eq!((s.len(), s[0].kind), (1, Kind::Unattributed));
        // None of the listed shares is the pool's: the whole credit is the block's.
        let o = BlockObservation { listed_leaves: 3, ..obs(true, 0, 1_770, Some(270)) };
        let s = settle_block(&o, Fee::new(0).unwrap(), Scheme::Proportional, &book);
        assert_eq!((s.len(), s[0].kind, s[0].amount), (1, Kind::Winner, 1_770));
    }

    #[test]
    fn nothing_for_a_block_that_paid_the_pool_nothing_and_unattributed_when_no_shares_are_known() {
        assert_eq!(settle_block(&obs(false, 0, 500, None), Fee::new(0).unwrap(), Scheme::Proportional, &book).len(), 0);
        assert_eq!(settle_block(&obs(true, 0, 0, None), Fee::new(0).unwrap(), Scheme::Proportional, &book).len(), 0);
        let mut o = obs(false, 1, 400, None);
        o.round = (50, "x".into());
        let s = settle_block(&o, Fee::new(0).unwrap(), Scheme::Proportional, &book);
        assert_eq!((s[0].kind, s[0].remainder), (Kind::Unattributed, 400));
    }

    fn solo_obs(
        winner: bool,
        leaves: u32,
        credit: u64,
        finder: Option<&str>,
        owners: &[Option<&str>],
    ) -> BlockObservation {
        BlockObservation {
            finder: finder.map(str::to_string),
            leaf_owners: owners.iter().map(|o| o.map(str::to_string)).collect(),
            ..obs(winner, leaves, credit, Some(270))
        }
    }

    fn part(worker: &str, amount: u64) -> Part {
        Part { worker: worker.into(), amount }
    }

    #[test]
    fn solo_pays_the_block_to_its_finder_and_each_paid_share_to_its_sender() {
        let solo = Scheme::Solo { finder_bps: ALL_BPS, loyalty_rounds: 0 };
        // Winner 270 and two paid shares of 400: the finder is "b", the shares were sent by "a" and "c".
        let o = solo_obs(true, 2, 1_070, Some("b"), &[Some("a"), Some("c")]);
        let s = settle_block(&o, Fee::new(0).unwrap(), solo, &book);
        assert_eq!((s[0].kind, s[0].parts.clone()), (Kind::Winner, vec![part("b", 670)]));
        assert_eq!((s[1].kind, s[1].parts.clone()), (Kind::Shares, vec![part("a", 200), part("c", 200)]));
        // With a 2 % fee.
        let s = settle_block(&o, Fee::new(200).unwrap(), solo, &book);
        assert_eq!((s[0].fee, s[0].parts.clone()), (13, vec![part("b", 657)]));
        assert_eq!((s[1].fee, s[1].parts.clone()), (8, vec![part("a", 196), part("c", 196)]));
    }

    #[test]
    fn solo_with_a_finder_part_splits_the_rest_by_the_shares_of_the_round() {
        // 90 % of 1,000 to the finder "c" (who has no share), 100 split between "a" and "b" (one share each in round 100).
        let s = settle_block(
            &solo_obs(true, 0, 1_000, Some("c"), &[]),
            Fee::new(0).unwrap(),
            Scheme::Solo { finder_bps: 9_000, loyalty_rounds: 0 },
            &book,
        );
        assert_eq!(s[0].parts, vec![part("a", 75), part("b", 25), part("c", 900)]);
        // The finder with shares of the round gets both parts in one line.
        let s = settle_block(
            &solo_obs(true, 0, 1_001, Some("a"), &[]),
            Fee::new(0).unwrap(),
            Scheme::Solo { finder_bps: 9_000, loyalty_rounds: 0 },
            &book,
        );
        assert_eq!(s[0].parts, vec![part("a", 975), part("b", 25)]);
        assert_eq!(s[0].parts.iter().map(|p| p.amount).sum::<u64>() + s[0].fee + s[0].remainder, 1_001);
    }

    #[test]
    fn solo_keeps_what_it_cannot_attribute_and_says_so() {
        let solo = Scheme::Solo { finder_bps: ALL_BPS, loyalty_rounds: 0 };
        // No finder on record: the winner reward is unattributed, not shared out.
        let s = settle_block(&solo_obs(true, 0, 270, None, &[]), Fee::new(0).unwrap(), solo, &book);
        assert_eq!((s[0].kind, s[0].remainder), (Kind::Unattributed, 270));
        // One of two paid shares has no known sender: its half stays with the pool.
        let s = settle_block(&solo_obs(false, 2, 800, None, &[Some("a"), None]), Fee::new(0).unwrap(), solo, &book);
        assert_eq!((s[0].parts.clone(), s[0].remainder), (vec![part("a", 400)], 400));
        let s = settle_block(&solo_obs(false, 2, 800, None, &[None, None]), Fee::new(0).unwrap(), solo, &book);
        assert_eq!((s[0].kind, s[0].remainder), (Kind::Unattributed, 800));
    }

    #[test]
    fn a_scheme_states_its_name() {
        assert_eq!(Scheme::default().name(), SCHEME);
        assert_eq!(
            Scheme::Solo { finder_bps: 9_000, loyalty_rounds: 0 }.name(),
            "solo (block finder 90.00 %, share pay to its sender)"
        );
        assert_eq!(
            Scheme::Solo { finder_bps: 9_000, loyalty_rounds: 100 }.name(),
            "solo (block finder 90.00 %, rest by the shares of the last 100 rounds, share pay to its sender)"
        );
    }

    /// The two worked examples given to pool operators (a credit of 1,000,000,000 cygnets, shares a = 3 and b = 1).
    #[test]
    fn the_worked_examples_of_the_operator_documents() {
        let shares = |_: &RoundKey| counts(&[("a", 3), ("b", 1)]);
        let block = BlockObservation { finder: Some("c".into()), ..obs(true, 0, 1_000_000_000, None) };
        let prop = settle_block(&block, Fee::new(100).unwrap(), Scheme::Proportional, &shares);
        assert_eq!(prop[0].fee, 10_000_000);
        assert_eq!(prop[0].parts, vec![part("a", 742_500_000), part("b", 247_500_000)]);
        let loyalty = Scheme::Solo { finder_bps: 9_184, loyalty_rounds: 100 };
        let block = BlockObservation { loyalty: Some(counts(&[("a", 3), ("b", 1)])), ..block };
        let solo = settle_block(&block, Fee::new(200).unwrap(), loyalty, &shares);
        assert_eq!(solo[0].fee, 20_000_000);
        assert_eq!(solo[0].parts, vec![part("a", 59_976_000), part("b", 19_992_000), part("c", 900_032_000)]);
    }
}
