//! Conformance probe of a pool: plays one worker against a running pool and checks how it answers a good, a repeated, a forged, a
//! stale and a misdirected share. For an operator who wrote their own pool server from `PROTOCOL.md`, or changed this one.
//!
//! ```text
//! cargo run --release -p swanomaly-pool --example pool_probe -- <pool url> <worker address>
//! ```
//!
//! It sends one share that fails the replay: run it against a test pool, or once. Exit code 1 when a check fails.
#![allow(clippy::print_stdout, clippy::too_many_lines, clippy::unwrap_used, clippy::expect_used, missing_docs)]

use std::time::Duration;

use swanomaly_consensus::lottery::{attempt_seed, ticket, trace_digest};
use swanomaly_node::replay::ReferenceReplay;
use swanomaly_primitives::block::{ShareLeaf, Template};
use swanomaly_primitives::hash::{Hash, encode};
use swanomaly_primitives::{Address, Network};
use swanomaly_rpc::grpc::pb;
use swanomaly_rpc::grpc::pb::node_client::NodeClient;
use swanomaly_rpc::grpc::pb::pool_client::PoolClient;
use swanomaly_state::replay::AttemptReplay;
use tonic::{Code, Request, Status};

fn as_worker<T>(body: T, worker: Option<&str>) -> Request<T> {
    let mut r = Request::new(body);
    if let Some(w) = worker {
        r.metadata_mut().insert("x-swanomaly-worker", w.parse().expect("header text"));
    }
    r
}

fn show(result: &Result<String, Status>) -> String {
    match result {
        Ok(status) => format!("status {status}"),
        Err(e) => format!("error {:?}: {}", e.code(), e.message()),
    }
}

struct Checks {
    failed: u32,
}

impl Checks {
    fn check(&mut self, what: &str, ok: bool, got: &str) {
        println!("{} {what} ({got})", if ok { "PASS" } else { "FAIL" });
        self.failed += u32::from(!ok);
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [url, worker] = args.as_slice() else {
        return Err("usage: pool_probe <pool url> <worker address>".into());
    };
    let channel = tonic::transport::Endpoint::from_shared(url.clone())?.connect().await?;
    let mut node = NodeClient::new(channel.clone());
    let mut pool = PoolClient::new(channel);
    let mut checks = Checks { failed: 0 };

    let info = pool.get_pool_info(pb::Empty {}).await?.into_inner();
    let network = [Network::Mainnet, Network::Testnet, Network::Devnet]
        .into_iter()
        .find(|n| Address::decode(&info.pool_address, *n).is_ok())
        .ok_or("the pool address is of no known network")?;
    let pool_address = Address::decode(&info.pool_address, network)?;
    println!(
        "pool {} share_bits {} fee_bps {} min_payout {} scheme \"{}\"",
        info.pool_address, info.pool_share_bits, info.fee_bps, info.min_payout, info.scheme
    );

    let anonymous = node
        .subscribe_work(as_worker(pb::TemplateRequest { miner: info.pool_address.clone(), ..Default::default() }, None))
        .await
        .map(|_| "stream".to_string());
    checks.check(
        "work without a worker header is refused",
        anonymous.as_ref().is_err_and(|e| e.code() == Code::Unauthenticated),
        &show(&anonymous),
    );
    let other = node
        .subscribe_work(as_worker(pb::TemplateRequest { miner: worker.clone(), ..Default::default() }, Some(worker)))
        .await
        .map(|_| "stream".to_string());
    checks.check("work for another address than the pool's is refused", other.is_err(), &show(&other));

    // A good share on the current template: try nonces with the reference simulator until one meets the pool threshold.
    let engine = ReferenceReplay;
    // Two probes (two workers, or the same one run again) must not search the same nonces within a round: the second would be
    // answered "already_known" for a share the first one sent, and report a failure that is not one.
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?;
    let worker_tail = worker.as_bytes().last_chunk::<8>().ok_or("the worker address is too short")?;
    let mut submit = async |leaf: &ShareLeaf, who: Option<&str>| {
        let raw = encode(leaf).expect("encodes");
        pool.submit_pool_share(as_worker(pb::RawRequest { raw }, who)).await.map(|r| r.into_inner().status)
    };
    let mut accepted: Option<ShareLeaf> = None;
    'search: for attempt in 0..20u8 {
        let mut stream = node
            .subscribe_work(as_worker(
                pb::TemplateRequest { miner: info.pool_address.clone(), ..Default::default() },
                Some(worker),
            ))
            .await?
            .into_inner();
        let reply = stream.message().await?.ok_or("no work")?;
        let t: Template = borsh::from_slice(&reply.template)?;
        if t.miner != pool_address {
            return Err("the pool hands out a template that does not pay its own address".into());
        }
        let template_hash = t.hash()?;
        let started = std::time::Instant::now();
        for i in 0..2_000_000u32 {
            let mut nonce = [0u8; 32];
            nonce[..4].copy_from_slice(&i.to_le_bytes());
            nonce[4] = attempt;
            nonce[8..16].copy_from_slice(worker_tail);
            nonce[16..24].copy_from_slice(&now.as_secs().to_le_bytes());
            nonce[24..28].copy_from_slice(&now.subsec_nanos().to_le_bytes());
            nonce[31] = 0x5a;
            let seed = attempt_seed(&template_hash, &nonce);
            let out = engine.replay(t.table_id, t.table_version, &seed, t.rarity_bits)?;
            let tk = ticket(&out.trace_digest, &template_hash);
            if out.wins_share
                && miner_core::ticket_wins_pool_share(&tk, t.difficulty_bits, t.rarity_bits, info.pool_share_bits)
            {
                let leaf = ShareLeaf { template: t.clone(), nonce, trace_digest: out.trace_digest, ticket: tk };
                let answer = submit(&leaf, Some(worker)).await;
                if answer.as_ref().is_ok_and(|s| s == "stale") {
                    continue 'search;
                }
                println!("share found on table {} at height {} after {} attempts", t.table_id, t.height, i + 1);
                checks.check(
                    "a good share is counted",
                    answer.as_ref().is_ok_and(|s| s == "pool_share" || s == "kept"),
                    &show(&answer),
                );
                accepted = Some(leaf);
                break 'search;
            }
            if started.elapsed() > Duration::from_secs(20) {
                continue 'search;
            }
        }
    }
    let Some(leaf) = accepted else { return Err("no share found in 20 rounds".into()) };

    let again = submit(&leaf, Some(worker)).await;
    checks.check(
        "the same share again is not counted twice",
        again.as_ref().is_ok_and(|s| s == "already_known" || s == "stale"),
        &show(&again),
    );
    let anonymous = submit(&leaf, None).await;
    checks.check(
        "a share without a worker header is refused",
        anonymous.as_ref().is_err_and(|e| e.code() == Code::Unauthenticated),
        &show(&anonymous),
    );
    let as_pool = submit(&leaf, Some(&info.pool_address)).await;
    checks.check("a worker may not call itself the pool", as_pool.is_err(), &show(&as_pool));

    let mut forged = leaf.clone();
    forged.nonce[30] ^= 1;
    forged.ticket = [0; 32];
    let answer = submit(&forged, Some(worker)).await;
    checks.check(
        "a ticket that does not match its trace digest is refused",
        answer.as_ref().is_err_and(|e| e.code() == Code::InvalidArgument),
        &show(&answer),
    );

    // A digest the simulator never produced, with a matching ticket under the threshold: only a replay can tell.
    let template_hash = leaf.template.hash()?;
    let fake: Option<(Hash, Hash)> = (0..4_000_000u32).find_map(|i| {
        let digest = trace_digest(&i.to_le_bytes());
        let tk = ticket(&digest, &template_hash);
        miner_core::ticket_wins_pool_share(
            &tk,
            leaf.template.difficulty_bits,
            leaf.template.rarity_bits,
            info.pool_share_bits,
        )
        .then_some((digest, tk))
    });
    if let Some((digest, tk)) = fake {
        let mut lie = leaf.clone();
        lie.nonce[29] ^= 1;
        lie.trace_digest = digest;
        lie.ticket = tk;
        let answer = submit(&lie, Some(worker)).await;
        checks.check(
            "an invented trace digest is refused by the replay",
            answer.as_ref().is_ok_and(|s| s == "stale")
                || answer.as_ref().is_err_and(|e| e.code() == Code::InvalidArgument),
            &show(&answer),
        );
    }

    let mut misdirected = leaf.clone();
    misdirected.template.miner = Address::decode(worker, network)?;
    misdirected.ticket = ticket(&misdirected.trace_digest, &misdirected.template.hash()?);
    let answer = submit(&misdirected, Some(worker)).await;
    checks.check("a share that pays another address is refused", answer.is_err(), &show(&answer));

    let mut old = leaf.clone();
    old.template.height = old.template.height.saturating_sub(1);
    old.ticket = ticket(&old.trace_digest, &old.template.hash()?);
    let answer = submit(&old, Some(worker)).await;
    checks.check("a share of a closed round is stale", answer.as_ref().is_ok_and(|s| s == "stale"), &show(&answer));

    let answer = pool
        .submit_pool_share(as_worker(pb::RawRequest { raw: vec![1, 2, 3] }, Some(worker)))
        .await
        .map(|r| r.into_inner().status);
    checks.check("bytes that do not decode are refused", answer.is_err(), &show(&answer));

    println!("{} check(s) failed", checks.failed);
    std::process::exit(i32::from(checks.failed > 0));
}
