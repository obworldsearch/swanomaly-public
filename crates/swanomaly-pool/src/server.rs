//! The pool server: a gRPC proxy in front of one node, for the miners of the pool.
//!
//! It serves the miner-facing subset of the node service (`GetNetworkInfo`, `GetTableRegistry`, `GetTemplate`, `SubscribeWork`,
//! `SubmitShare`, `SubmitBlock`) and the pool-only `Pool` service (`SubmitPoolShare`, `GetPoolInfo`). Everything else answers
//! `UNIMPLEMENTED`: the pool is not a general gateway to the node and sends no transaction for anybody.
//!
//! Work: the pool calls the node's `SubscribeWork` once, for the pool address, and fans the templates out to every worker. A worker is
//! identified by its payout address, which it sends as the metadata `x-swanomaly-worker` on every call; the identity is a claim, not a
//! login (see `docs/POOL-OPERATORS.md` for what that means).
//!
//! Shares: a pool share is verified by the pool itself (replay, see [`crate::rule`]) and counted once per attempt. A pool share that is also
//! a network share is forwarded to the node. A block is forwarded at once; when the node takes it, the finder gets a pool share for it.
//!
//! Stale work: the node sends a template at least every 30 seconds. When none has come for `stale_after`, the pool stops handing out the
//! last one and ends the workers' streams with `UNAVAILABLE`, so that they reconnect instead of mining a round that is over.

use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use futures::{Stream, StreamExt};
use swanomaly_consensus::lottery::attempt_seed;
use swanomaly_primitives::block::{Block, ShareLeaf, Template};
use swanomaly_primitives::{Address, Network};
use swanomaly_rpc::TemplateInfo;
use swanomaly_rpc::delta::{IdCache, Sent};
use swanomaly_rpc::grpc::pb;
use swanomaly_rpc::grpc::pb::node_server::{Node, NodeServer};
use swanomaly_rpc::grpc::pb::pool_server::{Pool, PoolServer};
use swanomaly_rpc::server::RateLimiter;
use swanomaly_rpc::silent::Guard;
use swanomaly_state::replay::AttemptReplay;
use swanomaly_state::transition::RoundParams;
use tokio::sync::{Semaphore, watch};
use tonic::{Request, Response, Status};

use crate::WORKER_HEADER;
use crate::gate::{Gate, Turned};
use crate::ledger::{Journal, RoundKey, ShareBook, ShareEntry};
use crate::rule::{self, PoolRound, ShareClass, ShareError};
use crate::settle::{Upstream, retry};
use crate::split::{Fee, Scheme};

/// What the operator sets.
#[derive(Debug, Clone)]
pub struct ServerConfig {
    /// The pool address, as text.
    pub pool_text: String,
    /// The pool address.
    pub pool: Address,
    /// The network.
    pub network: Network,
    /// `pool_share_bits`: pool shares are 2^bits times more frequent than network shares.
    pub bits: u32,
    /// The fee.
    pub fee: Fee,
    /// The accounting scheme, stated to the workers.
    pub scheme: Scheme,
    /// How long the pool keeps handing out a template when the node sends no new one.
    pub stale_after: Duration,
    /// The smallest payout, cygnets (stated to the workers).
    pub min_payout: u64,
    /// Calls a client IP may make per second (burst: twice that); a share that costs a replay counts four.
    pub rate_per_second: u32,
    /// Most work streams open at once.
    pub max_workers: usize,
    /// Most work streams one client address (the /64 of an IPv6 client) keeps open (review 2026-12-19, P-2).
    pub max_streams_per_client: usize,
    /// Most replays at once (CPU bound).
    pub max_replays: usize,
    /// Reverse proxies whose `x-forwarded-for` the rate limit believes; none: the peer is the client (review finding A-1).
    pub proxies: swanomaly_rpc::TrustedProxies,
}

/// Counters, for the log.
#[derive(Debug, Default)]
pub struct Counters {
    /// Pool shares counted.
    pub pool_shares: AtomicU64,
    /// Of them, network shares forwarded to the node.
    pub network_shares: AtomicU64,
    /// Blocks the node took from workers.
    pub blocks: AtomicU64,
    /// Shares refused.
    pub refused: AtomicU64,
}

/// The template being handed out: as the node sent it, and decoded for the streams that send only what changed.
struct Current {
    reply: pb::TemplateReply,
    info: TemplateInfo,
}

/// How long the node's answer to `GetNetworkInfo` is handed to the workers before it is asked again.
const INFO_KEPT: Duration = Duration::from_secs(2);
/// The same for `GetTableRegistry`: tables change with a release or a sponsorship, not from one block to the next.
const REGISTRY_KEPT: Duration = Duration::from_secs(10);

/// An answer of the node kept for a short time. The node allows one address a limited number of calls a second, and the pool is one
/// address: its blocks, its shares and its booking come out of the same budget as anything it passes on for a worker.
struct Kept<T>(tokio::sync::Mutex<Option<(Instant, T)>>);

impl<T: Clone> Kept<T> {
    fn new() -> Kept<T> {
        Kept(tokio::sync::Mutex::new(None))
    }

    /// The kept answer while it is younger than `ttl`, else a new one. Callers that arrive while it is fetched wait for it.
    async fn get<Fut>(&self, ttl: Duration, fetch: impl FnOnce() -> Fut) -> Result<T, Status>
    where
        Fut: Future<Output = Result<T, Status>>,
    {
        let mut kept = self.0.lock().await;
        if let Some((at, value)) = kept.as_ref()
            && at.elapsed() < ttl
        {
            return Ok(value.clone());
        }
        let value = fetch().await?;
        *kept = Some((Instant::now(), value.clone()));
        Ok(value)
    }
}

/// The state shared by every call.
pub struct PoolState {
    cfg: ServerConfig,
    upstream: Upstream,
    replay: Arc<dyn AttemptReplay>,
    work: watch::Sender<Option<Arc<Current>>>,
    /// Short ids of the current transaction list, shared by the workers' streams.
    ids: IdCache,
    round: RwLock<Option<PoolRound>>,
    info: Kept<pb::NetworkInfoReply>,
    registry: Kept<pb::RegistryReply>,
    /// When the node last sent a template.
    last_template: Mutex<Instant>,
    shares: Arc<Mutex<ShareBook>>,
    journal: Journal,
    limiter: RateLimiter,
    replays: Arc<Semaphore>,
    /// Who holds the replay slots (review 2026-12-19, P-4).
    gate: Arc<Gate>,
    workers: AtomicUsize,
    /// Work streams per client.
    streams: Arc<swanomaly_rpc::connections::ConnectionCap>,
    /// What happened so far.
    pub counters: Counters,
}

/// Holds one open work stream against the cap.
struct WorkerSlot(Arc<PoolState>);

impl Drop for WorkerSlot {
    fn drop(&mut self) {
        self.0.workers.fetch_sub(1, Ordering::Relaxed);
    }
}

fn reply(hash: Vec<u8>, status: &str) -> pb::SubmitReply {
    pb::SubmitReply { hash, status: status.to_string() }
}

fn round_key(round: &RoundParams) -> RoundKey {
    (round.height, hex::encode(round.prev_hash))
}

impl PoolState {
    /// The state of a pool in front of `upstream`; `shares` is the book rebuilt from disk, `journal` the shares file.
    pub fn new(
        cfg: ServerConfig,
        upstream: Upstream,
        replay: Arc<dyn AttemptReplay>,
        shares: Arc<Mutex<ShareBook>>,
        journal: Journal,
    ) -> Arc<PoolState> {
        let cfg_streams_per_client = cfg.max_streams_per_client.max(1);
        let burst = cfg.rate_per_second.saturating_mul(2).max(8);
        let limiter = RateLimiter::new(burst, cfg.rate_per_second.max(1));
        let replays = Arc::new(Semaphore::new(cfg.max_replays.max(1)));
        // One client may hold half the slots, and at least one.
        let gate = Gate::new((cfg.max_replays / 2).max(1));
        Arc::new(PoolState {
            cfg,
            upstream,
            replay,
            work: watch::channel(None).0,
            ids: IdCache::default(),
            round: RwLock::new(None),
            info: Kept::new(),
            registry: Kept::new(),
            last_template: Mutex::new(Instant::now()),
            shares,
            journal,
            limiter,
            replays,
            gate,
            workers: AtomicUsize::new(0),
            streams: swanomaly_rpc::connections::ConnectionCap::new(usize::MAX, cfg_streams_per_client),
            counters: Counters::default(),
        })
    }

    /// The round the pool is working on, when it has had a template.
    #[must_use]
    pub fn current_round(&self) -> Option<PoolRound> {
        self.round.read().ok().and_then(|r| *r)
    }

    /// Takes a template from the node: it must pay the pool address, or the pool does not hand it out.
    pub fn adopt(&self, template: &pb::TemplateReply) -> anyhow::Result<()> {
        let t: Template = borsh::from_slice(&template.template)?;
        anyhow::ensure!(
            t.hash()?.as_slice() == template.template_hash.as_slice(),
            "template hash does not match the template"
        );
        anyhow::ensure!(
            t.miner == self.cfg.pool,
            "the node's template does not pay the pool address: not handing it out"
        );
        let round = PoolRound {
            chain_id: t.chain_id,
            version: t.version,
            flags: t.flags,
            round: RoundParams {
                height: t.height,
                prev_hash: t.prev_hash,
                table_id: t.table_id,
                table_version: t.table_version,
                difficulty_bits: t.difficulty_bits,
                rarity_bits: t.rarity_bits,
            },
            pool: self.cfg.pool,
            bits: self.cfg.bits,
        };
        if let Ok(mut r) = self.round.write() {
            *r = Some(round);
        }
        if let Ok(mut at) = self.last_template.lock() {
            *at = Instant::now();
        }
        let info = TemplateInfo {
            transactions: borsh::from_slice(&template.transactions)?,
            share_payouts: borsh::from_slice(&template.share_payouts)?,
            hash_bits: template.hash_bits,
            template: t,
        };
        self.work.send_replace(Some(Arc::new(Current { reply: template.clone(), info })));
        Ok(())
    }

    /// Drops the work when the node has sent no template for `stale_after`: the round it is of is most likely over.
    fn drop_stale_work(&self) {
        let silent = self.last_template.lock().map_or(Duration::ZERO, |at| at.elapsed());
        if silent < self.cfg.stale_after || self.current_round().is_none() {
            return;
        }
        tracing::error!(
            seconds = silent.as_secs(),
            "no template from the node: the workers get no work until it sends one"
        );
        if let Ok(mut r) = self.round.write() {
            *r = None;
        }
        self.work.send_replace(None);
    }

    /// Follows the node's work stream for the pool address for ever, reconnecting with a growing pause.
    pub async fn follow_upstream(self: Arc<Self>) {
        let mut pause = 1u64;
        loop {
            let mut node = self.upstream.clone();
            match node
                .subscribe_work(pb::TemplateRequest { miner: self.cfg.pool_text.clone(), ..Default::default() })
                .await
            {
                Ok(stream) => {
                    let mut stream = stream.into_inner();
                    tracing::info!("work stream from the node open");
                    pause = 1;
                    loop {
                        let Ok(message) = tokio::time::timeout(self.cfg.stale_after, stream.message()).await else {
                            tracing::warn!("the work stream from the node is silent; opening it again");
                            break;
                        };
                        match message {
                            Ok(Some(template)) => {
                                if let Err(e) = self.adopt(&template) {
                                    tracing::error!(error = %e, "template refused");
                                }
                            }
                            Ok(None) => break,
                            Err(e) => {
                                tracing::warn!(error = %e.message(), "work stream from the node failed");
                                break;
                            }
                        }
                    }
                }
                Err(e) => tracing::warn!(error = %e.message(), "cannot open the work stream from the node"),
            }
            tokio::time::sleep(Duration::from_secs(pause)).await;
            pause = (pause * 2).min(15);
        }
    }

    /// Syncs the shares file about once a second and logs the counters every minute, for ever.
    pub async fn housekeeping(self: Arc<Self>) {
        let mut ticks = 0u64;
        loop {
            tokio::time::sleep(Duration::from_secs(1)).await;
            self.drop_stale_work();
            if let Err(e) = self.journal.sync() {
                tracing::error!(error = %e, "cannot sync the shares file");
            }
            ticks += 1;
            if ticks.is_multiple_of(60) {
                tracing::info!(
                    pool_shares = self.counters.pool_shares.load(Ordering::Relaxed),
                    network_shares = self.counters.network_shares.load(Ordering::Relaxed),
                    blocks = self.counters.blocks.load(Ordering::Relaxed),
                    refused = self.counters.refused.load(Ordering::Relaxed),
                    workers = self.workers.load(Ordering::Relaxed),
                    "pool stats"
                );
            }
        }
    }

    fn limit<T>(&self, request: &Request<T>, cost: u32) -> Result<(), Status> {
        // A cost above the burst would never be served: cap it there.
        let cost = cost.min(self.cfg.rate_per_second.saturating_mul(2).max(8));
        let client = request.remote_addr().map(|a| self.cfg.proxies.client_ip_grpc(a.ip(), request.metadata()));
        match client {
            Some(ip) if !self.limiter.allow_many(ip, cost, Instant::now()) => {
                Err(Status::resource_exhausted("rate limited"))
            }
            _ => Ok(()),
        }
    }

    /// The worker of a call: the payout address in `x-swanomaly-worker`, on this network, and not the pool's own.
    fn worker_of<T>(&self, request: &Request<T>) -> Result<String, Status> {
        let value = request.metadata().get(WORKER_HEADER).ok_or_else(|| {
            Status::unauthenticated("x-swanomaly-worker is required: the payout address of the worker")
        })?;
        let text = value.to_str().map_err(|_| Status::invalid_argument("x-swanomaly-worker is not text"))?.trim();
        let address = Address::decode(text, self.cfg.network).map_err(|e| {
            Status::invalid_argument(format!("x-swanomaly-worker is not an address of this network: {e}"))
        })?;
        if address == self.cfg.pool {
            return Err(Status::invalid_argument("the worker address must not be the pool address"));
        }
        address.encode(self.cfg.network).map_err(|_| Status::invalid_argument("x-swanomaly-worker does not encode"))
    }

    /// Counts a verified share for the worker, on disk first.
    fn credit(&self, round: &RoundKey, worker: &str, key: &[u8; 32]) -> Result<(), Status> {
        self.write_share(round, worker, key, false).map_err(|e| {
            tracing::error!(error = %e, "cannot write the shares file");
            Status::internal("the pool cannot record the share")
        })?;
        let mut book = self.shares.lock().map_err(|_| Status::internal("share book"))?;
        book.assign(round, key, worker);
        book.mark_counted(round, key);
        book.credit(round, worker);
        Ok(())
    }

    /// Writes who sent an attempt that counts for nothing (see [`ShareEntry::uncounted`]).
    fn record_sender(&self, round: &RoundKey, worker: &str, key: &[u8; 32]) {
        if let Err(e) = self.write_share(round, worker, key, true) {
            tracing::error!(error = %e, "cannot write the shares file");
        }
    }

    fn write_share(&self, round: &RoundKey, worker: &str, key: &[u8; 32], uncounted: bool) -> std::io::Result<()> {
        let entry = ShareEntry {
            h: round.0,
            prev: round.1.clone(),
            worker: worker.to_string(),
            key: hex::encode(key),
            uncounted,
        };
        self.journal.append(&[entry], false)
    }

    fn forget(&self, round: &RoundKey, key: &[u8; 32]) {
        if let Ok(mut book) = self.shares.lock() {
            book.release(round, key);
        }
    }

    /// A pool share from a worker.
    pub async fn take_share(
        self: &Arc<Self>,
        worker: &str,
        client: Option<std::net::IpAddr>,
        raw: &[u8],
    ) -> Result<pb::SubmitReply, Status> {
        let leaf: ShareLeaf = borsh::from_slice(raw).map_err(|_| Status::invalid_argument("raw does not decode"))?;
        let round = self.current_round().ok_or_else(|| Status::unavailable("the pool has no work yet"))?;
        let (key, class) = match rule::precheck(&round, &leaf) {
            Ok(v) => v,
            Err(ShareError::Stale) => return Ok(reply(Vec::new(), "stale")),
            Err(ShareError::Invalid(why)) => {
                self.counters.refused.fetch_add(1, Ordering::Relaxed);
                return Err(Status::invalid_argument(why));
            }
        };
        let rkey = round_key(&round.round);
        let new = self.shares.lock().map_err(|_| Status::internal("share book"))?.reserve(&rkey, key);
        if !new {
            return Ok(reply(key.to_vec(), "already_known"));
        }
        // The replay is the costly step: at most `max_replays` at once, never queued, and no one client holds them all (P-4).
        let slot = match self.gate.enter(client, Instant::now()) {
            Ok(slot) => slot,
            Err(why) => {
                self.forget(&rkey, &key);
                return Err(match why {
                    Turned::Banned => {
                        Status::resource_exhausted("too many refused shares from this address: try again later")
                    }
                    Turned::TooMany => Status::resource_exhausted("this address already has shares being replayed"),
                });
            }
        };
        let Ok(permit) = Arc::clone(&self.replays).try_acquire_owned() else {
            self.forget(&rkey, &key);
            return Err(Status::resource_exhausted("the pool is busy replaying shares"));
        };
        let (engine, replayed) = (Arc::clone(&self.replay), leaf.clone());
        let verdict = tokio::task::spawn_blocking(move || {
            let verdict = rule::replay_check(&replayed, &key, engine.as_ref());
            drop(permit);
            verdict
        })
        .await;
        match verdict {
            Ok(Ok(())) => self.gate.forgive(&slot),
            Ok(Err(e)) => {
                self.forget(&rkey, &key);
                self.gate.strike(&slot, Instant::now());
                self.counters.refused.fetch_add(1, Ordering::Relaxed);
                return Err(Status::invalid_argument(e.to_string()));
            }
            Err(_) => {
                self.forget(&rkey, &key);
                return Err(Status::internal("replay task failed"));
            }
        }
        // The tip may have moved while the share was replayed: a share of a closed round counts for nobody.
        if self.current_round().map(|r| round_key(&r.round)) != Some(rkey.clone()) {
            self.forget(&rkey, &key);
            return Ok(reply(key.to_vec(), "stale"));
        }
        if let Err(e) = self.credit(&rkey, worker, &key) {
            // The share is not recorded: its key is released, so that the worker's retry is replayed and credited and not told "already known".
            self.forget(&rkey, &key);
            return Err(e);
        }
        self.counters.pool_shares.fetch_add(1, Ordering::Relaxed);
        if class == ShareClass::Network {
            self.counters.network_shares.fetch_add(1, Ordering::Relaxed);
            let upstream = self.upstream.clone();
            let sent = retry(|| {
                let mut node = upstream.clone();
                let req = pb::RawRequest { raw: raw.to_vec() };
                async move { node.submit_share(req).await }
            })
            .await;
            return match sent {
                Ok(r) => Ok(r),
                Err(s) => {
                    // The share counts for the workers; the node's refusal only means the chain will not pay this one.
                    tracing::warn!(error = %s.message(), "the node refused a network share");
                    Ok(reply(key.to_vec(), "pool_share"))
                }
            };
        }
        Ok(reply(key.to_vec(), "pool_share"))
    }

    /// A block from a worker: it must pay the pool; the node takes it or refuses it, and the finder gets a pool share for it.
    pub async fn take_block(self: &Arc<Self>, worker: &str, raw: &[u8]) -> Result<pb::SubmitReply, Status> {
        let block: Block = borsh::from_slice(raw).map_err(|_| Status::invalid_argument("raw does not decode"))?;
        if block.header.miner != self.cfg.pool {
            return Err(Status::invalid_argument("the block does not pay the pool address"));
        }
        let template_hash = block.header.template().hash().map_err(|_| Status::internal("encoding"))?;
        let key = attempt_seed(&template_hash, &block.header.nonce);
        let rkey: RoundKey = (block.header.height, hex::encode(block.header.prev_hash));
        // Who sent the attempt is on record before the node sees it: a lost answer or a side chain must not lose the finder.
        let claimed = {
            let mut book = self.shares.lock().map_err(|_| Status::internal("share book"))?;
            let new = book.reserve(&rkey, key);
            if new {
                book.assign(&rkey, &key, worker);
            }
            new
        };
        let upstream = self.upstream.clone();
        let answer = retry(|| {
            let mut node = upstream.clone();
            let req = pb::RawRequest { raw: raw.to_vec() };
            async move { node.submit_block(req).await }
        })
        .await;
        let taken = answer.as_ref().is_ok_and(|a| matches!(a.status.as_str(), "extended" | "reorganised"));
        if taken {
            self.counters.blocks.fetch_add(1, Ordering::Relaxed);
            let awaits =
                self.shares.lock().map_err(|_| Status::internal("share book"))?.awaits_count(&rkey, &key, worker);
            if awaits {
                self.credit(&rkey, worker, &key)?;
            }
            tracing::info!(height = block.header.height, %worker, "a worker's block was taken by the node");
        } else if claimed {
            let refused = answer.as_ref().is_err_and(|s| {
                matches!(
                    s.code(),
                    tonic::Code::InvalidArgument | tonic::Code::FailedPrecondition | tonic::Code::NotFound
                )
            });
            if refused {
                self.forget(&rkey, &key);
            } else {
                // Not on the best chain now, or the answer was lost: the sender is kept, and no share is counted.
                self.record_sender(&rkey, worker, &key);
            }
        }
        answer
    }
}

/// Tokens a submitted block costs: the pool forwards it to the node, which checks it and shares one rate limit with every call of the pool (review
/// 2026-12-19, P-1). A miner finds a block rarely; a client that sends junk is stopped after a few.
const BLOCK_COST: u32 = 20;

type WorkStream = Pin<Box<dyn Stream<Item = Result<pb::TemplateReply, Status>> + Send>>;
type TipStream = Pin<Box<dyn Stream<Item = Result<pb::Tip, Status>> + Send>>;

/// The gRPC services of the pool.
#[derive(Clone)]
pub struct PoolNode(pub Arc<PoolState>);

fn not_served<T>(what: &str) -> Result<Response<T>, Status> {
    Err(Status::unimplemented(format!("{what} is not served by the pool: ask the node")))
}

#[tonic::async_trait]
impl Node for PoolNode {
    async fn get_block(&self, _: Request<pb::BlockRequest>) -> Result<Response<pb::BlockReply>, Status> {
        not_served("get_block")
    }
    async fn get_header(&self, _: Request<pb::BlockRequest>) -> Result<Response<pb::HeaderReply>, Status> {
        not_served("get_header")
    }
    async fn get_account(&self, _: Request<pb::AccountRequest>) -> Result<Response<pb::AccountReply>, Status> {
        not_served("get_account")
    }
    async fn get_balance_at(&self, _: Request<pb::BalanceAtRequest>) -> Result<Response<pb::BalanceAtReply>, Status> {
        not_served("get_balance_at")
    }
    async fn send_transaction(&self, _: Request<pb::RawRequest>) -> Result<Response<pb::TransactionReply>, Status> {
        not_served("send_transaction")
    }

    async fn get_template(&self, request: Request<pb::TemplateRequest>) -> Result<Response<pb::TemplateReply>, Status> {
        self.0.limit(&request, 1)?;
        self.0.worker_of(&request)?;
        self.0
            .work
            .borrow()
            .as_ref()
            .map(|t| Response::new(t.reply.clone()))
            .ok_or_else(|| Status::unavailable("the pool has no work yet"))
    }

    type SubscribeWorkStream = WorkStream;

    async fn subscribe_work(&self, request: Request<pb::TemplateRequest>) -> Result<Response<WorkStream>, Status> {
        let state = Arc::clone(&self.0);
        state.limit(&request, 1)?;
        let worker = state.worker_of(&request)?;
        if request.get_ref().miner != state.cfg.pool_text {
            return Err(Status::invalid_argument(format!(
                "this pool pays {}: ask for work with that address (swanomaly-miner --pool {})",
                state.cfg.pool_text, state.cfg.pool_text
            )));
        }
        // One client cannot hold every stream: the permit is kept for the life of the stream.
        let permit = request
            .remote_addr()
            .map(|a| state.cfg.proxies.client_ip_grpc(a.ip(), request.metadata()))
            .map(|ip| {
                state
                    .streams
                    .try_open(ip)
                    .ok_or_else(|| Status::resource_exhausted("too many work streams from this address"))
            })
            .transpose()?;
        if state.workers.fetch_add(1, Ordering::Relaxed) >= state.cfg.max_workers {
            state.workers.fetch_sub(1, Ordering::Relaxed);
            return Err(Status::resource_exhausted("the pool has all the workers it takes"));
        }
        let slot = WorkerSlot(Arc::clone(&state));
        let (short_body, ids) = (request.get_ref().short_body, state.ids.clone());
        let mut rx = state.work.subscribe();
        let (tx, out) = tokio::sync::mpsc::channel(4);
        tracing::info!(%worker, "worker subscribed");
        tokio::spawn(async move {
            let _slot = slot;
            let _permit = permit;
            let mut sent = Sent::default();
            let mut had_work = false;
            loop {
                let current = rx.borrow_and_update().clone();
                match current {
                    Some(t) => {
                        let full = t.reply.clone();
                        let reply = if short_body {
                            sent.shorten(full, &t.info, &ids).map_err(|_| Status::internal("encoding"))
                        } else {
                            Ok(full)
                        };
                        let failed = reply.is_err();
                        if tx.send(reply).await.is_err() || failed {
                            break;
                        }
                        had_work = true;
                    }
                    None if had_work => {
                        let _ = tx.send(Err(Status::unavailable("the pool has no fresh work from its node"))).await;
                        break;
                    }
                    None => {}
                }
                tokio::select! {
                    changed = rx.changed() => if changed.is_err() { break },
                    () = tx.closed() => break,
                }
            }
        });
        Ok(Response::new(Box::pin(tokio_stream::wrappers::ReceiverStream::new(out))))
    }

    async fn submit_block(&self, request: Request<pb::RawRequest>) -> Result<Response<pb::SubmitReply>, Status> {
        self.0.limit(&request, BLOCK_COST)?;
        let worker = self.0.worker_of(&request)?;
        Ok(Response::new(self.0.take_block(&worker, &request.get_ref().raw).await?))
    }

    async fn submit_share(&self, request: Request<pb::RawRequest>) -> Result<Response<pb::SubmitReply>, Status> {
        // A worker that talks to the pool as to a node: the same thing as a pool share.
        self.submit_pool_share(request).await
    }

    async fn get_table_registry(&self, request: Request<pb::Empty>) -> Result<Response<pb::RegistryReply>, Status> {
        self.0.limit(&request, 1)?;
        let upstream = self.0.upstream.clone();
        let fetch = || {
            retry(move || {
                let mut node = upstream.clone();
                async move { node.get_table_registry(pb::Empty {}).await }
            })
        };
        let r = self.0.registry.get(REGISTRY_KEPT, fetch).await?;
        Ok(Response::new(r))
    }

    async fn get_difficulty(&self, _: Request<pb::Empty>) -> Result<Response<pb::DifficultyReply>, Status> {
        not_served("get_difficulty")
    }
    async fn get_draw(&self, _: Request<pb::Empty>) -> Result<Response<pb::DrawReply>, Status> {
        not_served("get_draw")
    }

    async fn get_network_info(&self, request: Request<pb::Empty>) -> Result<Response<pb::NetworkInfoReply>, Status> {
        self.0.limit(&request, 1)?;
        let upstream = self.0.upstream.clone();
        let fetch = || {
            retry(move || {
                let mut node = upstream.clone();
                async move { node.get_network_info(pb::Empty {}).await }
            })
        };
        let r = self.0.info.get(INFO_KEPT, fetch).await?;
        Ok(Response::new(r))
    }

    type SubscribeTipsStream = TipStream;

    async fn subscribe_tips(&self, _: Request<pb::Empty>) -> Result<Response<TipStream>, Status> {
        not_served("subscribe_tips")
    }
    async fn get_supply(&self, _: Request<pb::Empty>) -> Result<Response<pb::SupplyReply>, Status> {
        not_served("get_supply")
    }
    async fn get_models(&self, _: Request<pb::Empty>) -> Result<Response<pb::ModelsReply>, Status> {
        not_served("get_models")
    }

    async fn get_model_weights(
        &self,
        _: Request<pb::ModelWeightsRequest>,
    ) -> Result<Response<pb::ModelWeightsReply>, Status> {
        not_served("get_model_weights")
    }
}

#[tonic::async_trait]
impl Pool for PoolNode {
    async fn submit_pool_share(&self, request: Request<pb::RawRequest>) -> Result<Response<pb::SubmitReply>, Status> {
        // One token to be heard, three more for the replay.
        self.0.limit(&request, 4)?;
        let worker = self.0.worker_of(&request)?;
        let client = request.remote_addr().map(|a| self.0.cfg.proxies.client_ip_grpc(a.ip(), request.metadata()));
        Ok(Response::new(self.0.take_share(&worker, client, &request.get_ref().raw).await?))
    }

    async fn get_pool_info(&self, request: Request<pb::Empty>) -> Result<Response<pb::PoolInfoReply>, Status> {
        self.0.limit(&request, 1)?;
        let c = &self.0.cfg;
        Ok(Response::new(pb::PoolInfoReply {
            pool_address: c.pool_text.clone(),
            pool_share_bits: c.bits,
            fee_bps: c.fee.bps(),
            min_payout: c.min_payout,
            scheme: c.scheme.name(),
        }))
    }
}

/// Serves the pool on `listener` until `shutdown` completes.
pub async fn serve(
    state: Arc<PoolState>,
    listener: tokio::net::TcpListener,
    shutdown: impl Future<Output = ()>,
) -> anyhow::Result<()> {
    let node = PoolNode(state);
    let guard = Guard::default();
    let pings = guard.deadlines();
    let routes = tonic::service::Routes::new(NodeServer::new(node.clone())).add_service(PoolServer::new(node));
    let routes = tonic::service::Routes::from(guard.track(routes.into_axum_router()));
    let incoming = tonic::transport::server::TcpIncoming::from(listener)
        .with_nodelay(Some(true))
        .map(move |io| io.map(|io| guard.wrap(io)));
    tonic::transport::Server::builder()
        .http2_keepalive_interval(Some(pings.ping_every))
        .http2_keepalive_timeout(Some(pings.ping_timeout))
        .add_routes(routes)
        .serve_with_incoming_shutdown(incoming, shutdown)
        .await?;
    Ok(())
}
