//! PRIVATE, do not publish. Who gets the share pool when the builder of a block lists only its own shares (ADR 0177).
//!
//! Everything here goes through a node: the shares are submitted to the share endpoint, the honest block is the node's own template, and the
//! other block is accepted by the same `accept_block` a peer's block goes through.

use std::sync::Arc;

use rand::rngs::StdRng;
use rand::{RngExt, SeedableRng};
use swanomaly_consensus::lottery::{attempt_seed, ticket, ticket_wins_share, trace_digest};
use swanomaly_consensus::rules::select_paid_shares;
use swanomaly_primitives::Address;
use swanomaly_primitives::block::{ShareLeaf, Template};
use swanomaly_primitives::params::{BPS_DENOMINATOR, SHARE_POOL_SLOTS, SHARE_PRODUCER_BPS};
use swanomaly_rpc::Backend;
use swanomaly_state::Overlay;
use swanomaly_state::genesis;
use swanomaly_state::transition::TemplateRequest;

use crate::chain::Accepted;
use crate::devnet::{DEVNET_GENESIS_TIME, DevnetKeys};
use crate::replay::TestReplay;
use crate::service::{Node, Shared};

const CLOCK: u64 = DEVNET_GENESIS_TIME + 10_000_000;

fn addr(n: u8) -> Address {
    let mut a = [n; 21];
    a[0] = 0;
    Address(a)
}

fn node(dir: &std::path::Path) -> (DevnetKeys, Shared) {
    let keys = DevnetKeys::derive().unwrap();
    let g = genesis::build(&keys.genesis_config().unwrap()).unwrap();
    let mut n = Node::open(dir, Some(&g)).unwrap();
    n.schedule_time = true;
    let shared = Shared::new(n, None);
    shared.use_replay(Arc::new(TestReplay));
    (keys, shared)
}

/// `count` shares of the round the tip closed, for `miner`, found from nonce counter `from`.
fn shares_of(tip: &Template, miner: Address, from: u64, count: usize) -> Vec<ShareLeaf> {
    let template = Template { miner, ..tip.clone() };
    let hash = template.hash().unwrap();
    (from..)
        .filter_map(|n| {
            let mut nonce = [7u8; 32];
            nonce[..8].copy_from_slice(&n.to_le_bytes());
            let digest = trace_digest(&attempt_seed(&hash, &nonce));
            let t = ticket(&digest, &hash);
            ticket_wins_share(&t, template.difficulty_bits, template.rarity_bits).then(|| ShareLeaf {
                template: template.clone(),
                nonce,
                trace_digest: digest,
                ticket: t,
            })
        })
        .take(count)
        .collect()
}

/// Mines one block. `only` = `None`: the node's own template (it lists every share it holds, lowest tickets first). `Some(miner)`: a block
/// whose list holds only that miner's shares, taken from `own`.
fn step(shared: &Shared, keys: &DevnetKeys, only: Option<&[ShareLeaf]>) {
    step_as(shared, keys, keys.miner_address(), only);
}

fn step_as(shared: &Shared, keys: &DevnetKeys, winner: Address, only: Option<&[ShareLeaf]>) {
    let block = {
        let node = shared.lock().unwrap();
        let (assembled, list) = match only {
            None => node.template_and_shares(winner, CLOCK).unwrap(),
            Some(own) => {
                let list = select_paid_shares(own.to_vec());
                let parent_time = node.chain.tip().timestamp;
                let req = TemplateRequest {
                    miner: winner,
                    timestamp: parent_time + swanomaly_primitives::params::TARGET_BLOCK_TIME,
                    candidates: vec![],
                    share_payouts: list.clone(),
                };
                (node.chain.template(&req).unwrap(), list)
            }
        };
        keys.mine(&assembled, list, &TestReplay).unwrap()
    };
    let outcome = shared.lock().unwrap().accept_block(block, CLOCK).unwrap();
    assert!(matches!(outcome, Accepted::Extended { .. }), "{outcome:?}");
}

fn balance(shared: &Shared, a: Address) -> u64 {
    Overlay::new(shared.lock().unwrap().chain.store()).account(&a).unwrap().balance
}

fn pool(shared: &Shared) -> u64 {
    Overlay::new(shared.lock().unwrap().chain.store()).chain_totals().unwrap().round_pool
}

/// The template of the round the next block competes for.
fn open_template(shared: &Shared, keys: &DevnetKeys) -> Template {
    shared.lock().unwrap().template_and_shares(keys.miner_address(), CLOCK).unwrap().0.template
}

/// The value of one listed share, and the part of it its miner gets.
fn value_and_sharer_part(pool: u64) -> (u64, u64) {
    let value = pool / SHARE_POOL_SLOTS;
    (value, value - value * SHARE_PRODUCER_BPS / BPS_DENOMINATOR)
}

/// 80 shares in one round, 20 of them the builder's. Listing the 60 others pays their miners and pays the builder a part of each; leaving
/// them out costs the builder that part.
#[test]
fn a_builder_earns_more_by_listing_every_share_than_by_listing_its_own() {
    let others = addr(0xB2);
    let mut earned = Vec::new();
    for selfish in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let (keys, shared) = node(dir.path());
        let builder = keys.miner_address();
        step(&shared, &keys, None);
        step(&shared, &keys, None);
        let open = open_template(&shared, &keys);
        let own = shares_of(&open, builder, 0, 20);
        for leaf in own.iter().cloned().chain(shares_of(&open, others, 1 << 40, 60)) {
            assert_eq!(shared.submit_share(leaf).unwrap().1, "kept");
        }
        let (value, miner_part) = value_and_sharer_part(pool(&shared));
        let before = balance(&shared, builder);
        step(&shared, &keys, selfish.then_some(own.as_slice()));
        let gain = balance(&shared, builder) - before;
        println!("MEASURE selfish={selfish} value={value} builder_gain={gain} others={}", balance(&shared, others));
        assert_eq!(balance(&shared, others), if selfish { 0 } else { 60 * miner_part });
        earned.push((gain, value, miner_part));
    }
    let (value, miner_part) = (earned[0].1, earned[0].2);
    assert_eq!(
        earned[0].0 - earned[1].0,
        60 * (value - miner_part),
        "listing the others pays the builder its part of each"
    );
}

/// A share of the round a block closed is refused: the node does not keep it and a block that lists it is invalid.
#[test]
fn a_share_of_a_closed_round_can_no_longer_be_paid() {
    let paid_miner = addr(0xC3);
    let dir = tempfile::tempdir().unwrap();
    let (keys, shared) = node(dir.path());
    step(&shared, &keys, None);
    let open = open_template(&shared, &keys);
    let listed_late = shares_of(&open, paid_miner, 0, 1);
    step(&shared, &keys, None);
    assert_ne!(shared.submit_share(listed_late[0].clone()).map_or_else(|_| "refused".into(), |r| r.1), "kept");
    let req = TemplateRequest {
        miner: keys.miner_address(),
        timestamp: shared.lock().unwrap().chain.tip().timestamp + swanomaly_primitives::params::TARGET_BLOCK_TIME,
        candidates: vec![],
        share_payouts: listed_late,
    };
    let refused = shared.lock().unwrap().chain.template(&req);
    assert!(refused.is_err(), "a list with a share of the closed round is not a block");
}

/// The winning attempt of a block cannot be listed by that block (its list is part of what the attempt is computed on) nor later.
#[test]
fn the_winning_attempt_of_a_block_cannot_be_paid_as_a_share_too() {
    let dir = tempfile::tempdir().unwrap();
    let (keys, shared) = node(dir.path());
    step(&shared, &keys, None);
    step(&shared, &keys, None);
    let header = shared.lock().unwrap().chain.tip().clone();
    let template = header.template();
    let leaf = ShareLeaf {
        ticket: ticket(&header.trace_digest, &template.hash().unwrap()),
        trace_digest: header.trace_digest,
        nonce: header.nonce,
        template,
    };
    assert_ne!(shared.submit_share(leaf).map_or_else(|_| "refused".into(), |r| r.1), "kept");
}

/// The same chain twice, with the same shares and the same builders: once every builder lists all shares, once the builder with 30 % of the
/// power lists only its own in the blocks it builds. Geometric law of the number of shares of a round, mean 62. Prints what the 30 % miner
/// earned both times (block rewards and shares).
#[test]
#[ignore = "measurement (a few minutes): what a builder gains by listing only its own shares"]
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    reason = "a measurement: rounded figures"
)]
fn measure_what_a_builder_with_30_percent_gains_over_many_blocks() {
    const BLOCKS: u64 = 600;
    const POWER: f64 = 0.30;
    const MEAN: f64 = 62.0;
    for seed in [1u64, 2, 3] {
        let (cheater, others) = (addr(0xA1), addr(0xB2));
        let mut income = Vec::new();
        for selfish in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let (keys, shared) = node(dir.path());
            let mut rng = StdRng::seed_from_u64(seed);
            step(&shared, &keys, None);
            for round in 0..BLOCKS {
                let u: f64 = rng.random_range(f64::EPSILON..1.0);
                let count = ((u.ln() / (MEAN / (MEAN + 1.0)).ln()) as usize).min(400);
                let mine = (0..count).filter(|_| rng.random_bool(POWER)).count();
                let builds = rng.random_bool(POWER);
                let winner = if builds { cheater } else { others };
                let open = shared.lock().unwrap().template_and_shares(winner, CLOCK).unwrap().0.template;
                let own = shares_of(&open, cheater, round << 32, mine);
                for leaf in own.iter().cloned().chain(shares_of(&open, others, (round << 32) + (1 << 31), count - mine))
                {
                    assert_eq!(shared.submit_share(leaf).unwrap().1, "kept");
                }
                step_as(&shared, &keys, winner, (selfish && builds).then_some(own.as_slice()));
            }
            income.push((balance(&shared, cheater), balance(&shared, others), pool(&shared)));
        }
        let (honest, selfish) = (income[0], income[1]);
        println!(
            "MEASURE seed={seed} blocks={BLOCKS} power={POWER} honest={honest:?} selfish={selfish:?} gain={:+.1}% others={:+.1}%",
            (selfish.0 as f64 / honest.0 as f64 - 1.0) * 100.0,
            (selfish.1 as f64 / honest.1 as f64 - 1.0) * 100.0,
        );
        assert!(selfish.0 < honest.0, "with a power under the builder part, leaving shares out costs money");
    }
}

/// The effective split of the miner portion, read from the balances of a node: builders that never submit a share against share miners
/// that never build, once the pool is in its steady state. Also the two accounts of the Development Fund.
#[test]
#[ignore = "measurement (a few minutes): effective split between block builders and share miners, and the Development Fund"]
#[allow(clippy::cast_precision_loss, reason = "a measurement: rounded figures")]
fn measure_the_split_between_builders_and_share_miners() {
    const WARMUP: u64 = 150;
    const BLOCKS: u64 = 400;
    let builder = addr(0xA1);
    let miners = [addr(0xB1), addr(0xB2), addr(0xB3), addr(0xB4)];
    let dir = tempfile::tempdir().unwrap();
    let (keys, shared) = node(dir.path());
    let mut rng = StdRng::seed_from_u64(1);
    step(&shared, &keys, None);
    let totals = |shared: &Shared| {
        let supply = Overlay::new(shared.lock().unwrap().chain.store()).chain_totals().unwrap().mined_supply;
        let paid: u64 = miners.iter().map(|m| balance(shared, *m)).sum();
        (balance(shared, builder), paid, supply, pool(shared))
    };
    let mut start = totals(&shared);
    let mut listed = 0u64;
    for round in 0..WARMUP + BLOCKS {
        if round == WARMUP {
            start = totals(&shared);
        }
        let count = rng.random_range(40..=120usize);
        let open = shared.lock().unwrap().template_and_shares(builder, CLOCK).unwrap().0.template;
        for (i, m) in miners.iter().enumerate() {
            let from = (round << 32) + ((i as u64) << 24);
            for leaf in shares_of(&open, *m, from, count / miners.len()) {
                assert_eq!(shared.submit_share(leaf).unwrap().1, "kept");
            }
        }
        if round >= WARMUP {
            listed += (count / miners.len() * miners.len()) as u64;
        }
        step_as(&shared, &keys, builder, None);
    }
    let end = totals(&shared);
    let (built, shared_out, supply) = (end.0 - start.0, end.1 - start.1, end.2 - start.2);
    let portion = (built + shared_out) as f64;
    println!(
        "MEASURE split blocks={BLOCKS} shares_per_block={:.1} supply={supply} builders={built} share_miners={shared_out} \
         builders_of_miners={:.4} miners_of_miners={:.4} of_supply_paid={:.4} pool_start={} pool_end={}",
        listed as f64 / BLOCKS as f64,
        built as f64 / portion,
        shared_out as f64 / portion,
        portion / supply as f64,
        start.3,
        end.3,
    );
    // Development Fund: operations and vesting accounts over the whole run.
    let node = shared.lock().unwrap();
    let view = Overlay::new(node.chain.store());
    let mined = view.chain_totals().unwrap().mined_supply;
    for (name, account) in [
        ("operations", Address::protocol_account(swanomaly_primitives::address::protocol_accounts::DEV_FUND)),
        ("vesting", Address::protocol_account(swanomaly_primitives::address::protocol_accounts::DEV_FUND_VESTING)),
    ] {
        let held = view.account(&account).unwrap().balance;
        println!("MEASURE fund {name} balance={held} mined={mined} share={:.6}", held as f64 / mined as f64);
    }
}
