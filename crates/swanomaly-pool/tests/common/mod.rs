//! A node in a process: just enough of the node service for the pool and the miner to talk to, with a chain the test writes by hand.
#![allow(dead_code, missing_docs)]

use std::collections::BTreeMap;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

use futures::{Stream, StreamExt};
use swanomaly_consensus::lottery::{attempt_seed, ticket, trace_digest};
use swanomaly_primitives::block::{Block, BlockBody, ShareLeaf, Template};
use swanomaly_primitives::hash::encode;
use swanomaly_primitives::transaction::SignedTransaction;
use swanomaly_primitives::{Address, Network};
use swanomaly_rpc::grpc::pb;
use swanomaly_rpc::grpc::pb::node_server::{Node, NodeServer};
use swanomaly_state::replay::{AttemptReplay, ReplayError, Replayed};
use tokio::sync::watch;
use tonic::{Request, Response, Status};

pub const NET: Network = Network::Devnet;

pub fn address(byte: u8) -> Address {
    Address::from_ed25519_public_key(&[byte; 32])
}

pub fn text(a: &Address) -> String {
    a.encode(NET).unwrap()
}

/// Every attempt reaches both rarity thresholds and its digest is a hash of its seed: shares can be built without a simulator.
pub struct Stand;

impl AttemptReplay for Stand {
    fn replay(&self, _: u32, _: u32, seed: &[u8; 32], _: i64) -> Result<Replayed, ReplayError> {
        Ok(Replayed { trace_digest: trace_digest(seed), wins_block: true, wins_share: true })
    }
}

#[derive(Default)]
pub struct Chain {
    pub tip: u64,
    /// Blocks written by the test: (block, hash). Heights without one answer with an empty block of another miner.
    pub blocks: BTreeMap<u64, (Block, [u8; 32])>,
    /// Balance of the pool address after each block; a height without an entry keeps the last one before it.
    pub balances: BTreeMap<u64, u64>,
    pub nonce: u64,
    pub spendable: u64,
    pub multisig: bool,
    /// borsh(MultisigPolicy) the account reports when `multisig` is set.
    pub multisig_policy: Vec<u8>,
    pub sent: Vec<Vec<u8>>,
    /// When set, `SendTransaction` refuses with this message.
    pub refuse_send: Option<String>,
    pub shares: Vec<Vec<u8>>,
    pub submitted_blocks: Vec<Vec<u8>>,
    pub share_status: String,
    pub block_status: String,
    pub other_miner: Option<Address>,
    /// `GetNetworkInfo` and `GetTableRegistry` calls that reached the node.
    pub info_calls: u64,
    pub registry_calls: u64,
    /// The node keeps the balance history from this height on.
    pub history_from: u64,
    /// When set to (height, nonce), a block holding every transaction sent so far arrives at the next `GetAccount`, between it
    /// and whatever was read before.
    pub arrives_at_account: Option<(u64, u64)>,
    /// `SendTransaction` cannot reach the node.
    pub send_down: bool,
}

pub struct Fake {
    pub chain: Arc<Mutex<Chain>>,
    pub work: watch::Sender<Option<pb::TemplateReply>>,
}

pub fn template_reply(t: &Template) -> pb::TemplateReply {
    pb::TemplateReply {
        height: t.height,
        table_id: t.table_id,
        table_version: t.table_version,
        difficulty_bits: t.difficulty_bits,
        rarity_bits: t.rarity_bits,
        hash_bits: t.difficulty_bits - t.rarity_bits,
        template_hash: t.hash().unwrap().to_vec(),
        template: encode(t).unwrap(),
        transactions: borsh::to_vec(&Vec::<SignedTransaction>::new()).unwrap(),
        share_payouts: borsh::to_vec(&Vec::<ShareLeaf>::new()).unwrap(),
        ..Default::default()
    }
}

pub fn template(pool: Address, height: u64, prev: [u8; 32], l: i64, b: i64) -> Template {
    Template {
        version: swanomaly_primitives::params::PROTOCOL_VERSION,
        chain_id: NET.chain_id(),
        height,
        prev_hash: prev,
        timestamp: height * 120,
        table_id: 1011,
        table_version: 1,
        difficulty_bits: l,
        rarity_bits: b,
        flags: 0,
        tx_root: [0; 32],
        share_root: [0; 32],
        state_root: [0; 32],
        miner: pool,
    }
}

/// A share leaf of `t` with the given nonce, valid under [`Stand`].
pub fn leaf_for(t: &Template, nonce: [u8; 32]) -> ShareLeaf {
    let th = t.hash().unwrap();
    let digest = trace_digest(&attempt_seed(&th, &nonce));
    ShareLeaf { template: t.clone(), nonce, trace_digest: digest, ticket: ticket(&digest, &th) }
}

/// A block of `miner` at `height` on `prev` paying `leaves`.
pub fn block_of(miner: Address, height: u64, prev: [u8; 32], leaves: Vec<ShareLeaf>) -> Block {
    let header = template(miner, height, prev, 0, 0).into_header([0; 32], [0; 32]);
    Block { header, body: BlockBody { transactions: vec![], share_payouts: leaves } }
}

type WorkStream = Pin<Box<dyn Stream<Item = Result<pb::TemplateReply, Status>> + Send>>;
type TipStream = Pin<Box<dyn Stream<Item = Result<pb::Tip, Status>> + Send>>;

fn no<T>() -> Result<Response<T>, Status> {
    Err(Status::unimplemented("not part of this test"))
}

fn header_pb(b: &Block) -> pb::Header {
    pb::Header {
        height: b.header.height,
        prev_hash: b.header.prev_hash.to_vec(),
        miner: b.header.miner.encode(NET).unwrap(),
        ..pb::Header::default()
    }
}

impl Fake {
    fn block_at(&self, height: u64) -> (Block, [u8; 32]) {
        let chain = self.chain.lock().unwrap();
        if let Some(b) = chain.blocks.get(&height) {
            return b.clone();
        }
        let other = chain.other_miner.unwrap_or_else(|| address(200));
        let mut prev = [0u8; 32];
        prev[..8].copy_from_slice(&height.saturating_sub(1).to_le_bytes());
        let mut hash = [0u8; 32];
        hash[..8].copy_from_slice(&height.to_le_bytes());
        hash[8] = 0xee;
        (block_of(other, height, prev, vec![]), hash)
    }
}

#[tonic::async_trait]
impl Node for Fake {
    async fn get_block(&self, r: Request<pb::BlockRequest>) -> Result<Response<pb::BlockReply>, Status> {
        let Some(pb::block_request::Selector::Height(h)) = r.into_inner().selector else { return no() };
        if h > self.chain.lock().unwrap().tip {
            return Err(Status::not_found("not found"));
        }
        let (b, hash) = self.block_at(h);
        Ok(Response::new(pb::BlockReply {
            hash: hash.to_vec(),
            header: Some(header_pb(&b)),
            transaction_count: 0,
            share_payouts: u32::try_from(b.body.share_payouts.len()).unwrap(),
            raw: encode(&b).unwrap(),
        }))
    }
    async fn get_header(&self, r: Request<pb::BlockRequest>) -> Result<Response<pb::HeaderReply>, Status> {
        let Some(pb::block_request::Selector::Height(h)) = r.into_inner().selector else { return no() };
        if h > self.chain.lock().unwrap().tip {
            return Err(Status::not_found("not found"));
        }
        let (b, hash) = self.block_at(h);
        Ok(Response::new(pb::HeaderReply { hash: hash.to_vec(), header: Some(header_pb(&b)), raw: vec![] }))
    }
    async fn get_account(&self, r: Request<pb::AccountRequest>) -> Result<Response<pb::AccountReply>, Status> {
        let mut c = self.chain.lock().unwrap();
        if let Some((height, nonce)) = c.arrives_at_account.take() {
            let txs: std::collections::BTreeSet<Vec<u8>> = c.sent.iter().cloned().collect();
            let mut block = block_of(address(200), height, [0; 32], vec![]);
            block.body.transactions = txs.iter().map(|r| borsh::from_slice(r).unwrap()).collect();
            let mut hash = [0xc7u8; 32];
            hash[..8].copy_from_slice(&height.to_le_bytes());
            c.blocks.insert(height, (block, hash));
            c.tip = height;
            c.nonce = nonce;
        }
        Ok(Response::new(pb::AccountReply {
            address: r.into_inner().address,
            balance: c.spendable,
            spendable: c.spendable,
            nonce: c.nonce,
            multisig: c.multisig,
            vesting: false,
            multisig_policy: c.multisig_policy.clone(),
        }))
    }
    async fn get_balance_at(&self, r: Request<pb::BalanceAtRequest>) -> Result<Response<pb::BalanceAtReply>, Status> {
        let h = r.into_inner().height;
        let c = self.chain.lock().unwrap();
        if h < c.history_from {
            return Err(Status::not_found("not found"));
        }
        let balance = c.balances.range(..=h).next_back().map_or(0, |(_, b)| *b);
        Ok(Response::new(pb::BalanceAtReply { balance }))
    }
    async fn send_transaction(&self, r: Request<pb::RawRequest>) -> Result<Response<pb::TransactionReply>, Status> {
        let mut c = self.chain.lock().unwrap();
        if c.send_down {
            return Err(Status::unavailable("connection lost"));
        }
        if let Some(why) = &c.refuse_send {
            return Err(Status::invalid_argument(why.clone()));
        }
        let raw = r.into_inner().raw;
        // As the node's mempool does: no more than 64 nonces above the account's.
        if borsh::from_slice::<SignedTransaction>(&raw).is_ok_and(|s| s.tx.nonce > c.nonce + 64) {
            return Err(Status::invalid_argument("nonce gap too large"));
        }
        c.sent.push(raw);
        Ok(Response::new(pb::TransactionReply { id: vec![0; 32] }))
    }
    async fn get_template(&self, _: Request<pb::TemplateRequest>) -> Result<Response<pb::TemplateReply>, Status> {
        no()
    }
    type SubscribeWorkStream = WorkStream;
    async fn subscribe_work(&self, _: Request<pb::TemplateRequest>) -> Result<Response<WorkStream>, Status> {
        let rx = self.work.subscribe();
        let stream = tokio_stream::wrappers::WatchStream::new(rx)
            .filter_map(|t| async move { t.map(Ok::<pb::TemplateReply, Status>) });
        Ok(Response::new(Box::pin(stream)))
    }
    async fn submit_block(&self, r: Request<pb::RawRequest>) -> Result<Response<pb::SubmitReply>, Status> {
        let mut c = self.chain.lock().unwrap();
        c.submitted_blocks.push(r.into_inner().raw);
        let status = if c.block_status.is_empty() { "extended".to_string() } else { c.block_status.clone() };
        Ok(Response::new(pb::SubmitReply { hash: vec![1; 32], status }))
    }
    async fn submit_share(&self, r: Request<pb::RawRequest>) -> Result<Response<pb::SubmitReply>, Status> {
        let mut c = self.chain.lock().unwrap();
        c.shares.push(r.into_inner().raw);
        let status = if c.share_status.is_empty() { "kept".to_string() } else { c.share_status.clone() };
        Ok(Response::new(pb::SubmitReply { hash: vec![2; 32], status }))
    }
    async fn get_table_registry(&self, _: Request<pb::Empty>) -> Result<Response<pb::RegistryReply>, Status> {
        self.chain.lock().unwrap().registry_calls += 1;
        Ok(Response::new(pb::RegistryReply { tables: vec![], sponsorships: vec![] }))
    }
    async fn get_difficulty(&self, _: Request<pb::Empty>) -> Result<Response<pb::DifficultyReply>, Status> {
        no()
    }
    async fn get_draw(&self, _: Request<pb::Empty>) -> Result<Response<pb::DrawReply>, Status> {
        no()
    }
    async fn get_network_info(&self, _: Request<pb::Empty>) -> Result<Response<pb::NetworkInfoReply>, Status> {
        self.chain.lock().unwrap().info_calls += 1;
        Ok(Response::new(pb::NetworkInfoReply {
            chain_id: NET.chain_id(),
            network: NET.hrp().into(),
            genesis_hash: vec![0; 32],
            height: self.chain.lock().unwrap().tip,
            tip: vec![0; 32],
            peers: 0,
            mempool_transactions: 0,
            mempool_bytes: 0,
            protocol_version: swanomaly_primitives::params::PROTOCOL_VERSION,
        }))
    }
    type SubscribeTipsStream = TipStream;
    async fn subscribe_tips(&self, _: Request<pb::Empty>) -> Result<Response<TipStream>, Status> {
        no()
    }
    async fn get_supply(&self, _: Request<pb::Empty>) -> Result<Response<pb::SupplyReply>, Status> {
        no()
    }
    async fn get_models(&self, _: Request<pb::Empty>) -> Result<Response<pb::ModelsReply>, Status> {
        no()
    }
    async fn get_model_weights(
        &self,
        _: Request<pb::ModelWeightsRequest>,
    ) -> Result<Response<pb::ModelWeightsReply>, Status> {
        no()
    }
}

/// Starts the fake node; returns its URL, the chain the test edits and the channel that publishes templates.
pub async fn start() -> (String, Arc<Mutex<Chain>>, watch::Sender<Option<pb::TemplateReply>>) {
    let chain = Arc::new(Mutex::new(Chain::default()));
    let (work, _) = watch::channel(None);
    let fake = Fake { chain: Arc::clone(&chain), work: work.clone() };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(
        tonic::transport::Server::builder()
            .add_service(NodeServer::new(fake))
            .serve_with_incoming(tonic::transport::server::TcpIncoming::from(listener).with_nodelay(Some(true))),
    );
    (url, chain, work)
}

use std::path::Path;

use swanomaly_pool::ledger::{Ledger, ShareBook};
use swanomaly_pool::server::{PoolState, ServerConfig, serve};
use swanomaly_pool::settle::Upstream;
use swanomaly_pool::split::Fee;
use tonic::service::Interceptor;
use tonic::service::interceptor::InterceptedService;
use tonic::transport::Channel;

/// Adds the worker header to every call.
#[derive(Clone)]
pub struct Hdr(pub Option<String>);

impl Interceptor for Hdr {
    fn call(&mut self, mut r: Request<()>) -> Result<Request<()>, Status> {
        if let Some(w) = &self.0 {
            r.metadata_mut().insert("x-swanomaly-worker", w.parse().unwrap());
        }
        Ok(r)
    }
}

pub type WorkerNode = pb::node_client::NodeClient<InterceptedService<Channel, Hdr>>;
pub type WorkerPool = pb::pool_client::PoolClient<InterceptedService<Channel, Hdr>>;

pub async fn worker(url: &str, who: Option<&str>) -> (WorkerNode, WorkerPool) {
    let channel = tonic::transport::Endpoint::from_shared(url.to_string()).unwrap().connect().await.unwrap();
    let wire = InterceptedService::new(channel, Hdr(who.map(str::to_string)));
    (pb::node_client::NodeClient::new(wire.clone()), pb::pool_client::PoolClient::new(wire))
}

pub struct Running {
    pub url: String,
    pub state: Arc<PoolState>,
    pub ledger: Ledger,
    pub shares: Arc<Mutex<ShareBook>>,
    pub pool_text: String,
}

/// Starts a pool in front of the fake node. The caller publishes a template and waits for the pool to take it.
pub async fn start_pool(
    node_url: &str,
    pool: Address,
    replay: Arc<dyn AttemptReplay>,
    bits: u32,
    fee_bps: u32,
    rate_per_second: u32,
    dir: &Path,
) -> Running {
    let journal = Ledger::open(dir).unwrap().shares().unwrap();
    start_pool_with(node_url, pool, replay, bits, fee_bps, rate_per_second, dir, journal).await
}

/// Like [`start_pool`], with the shares file given.
#[allow(clippy::too_many_arguments)]
pub async fn start_pool_with(
    node_url: &str,
    pool: Address,
    replay: Arc<dyn AttemptReplay>,
    bits: u32,
    fee_bps: u32,
    rate_per_second: u32,
    dir: &Path,
    journal: swanomaly_pool::ledger::Journal,
) -> Running {
    let channel = tonic::transport::Endpoint::from_shared(node_url.to_string()).unwrap().connect().await.unwrap();
    let upstream = Upstream::new(channel);
    let ledger = Ledger::open(dir).unwrap();
    let shares = Arc::new(Mutex::new(ShareBook::default()));
    let cfg = ServerConfig {
        pool_text: text(&pool),
        pool,
        network: NET,
        bits,
        fee: Fee::new(fee_bps).unwrap(),
        scheme: swanomaly_pool::split::Scheme::Proportional,
        stale_after: std::time::Duration::from_secs(90),
        min_payout: 1,
        rate_per_second,
        max_workers: 8,
        max_streams_per_client: 4,
        max_replays: 4,
        proxies: swanomaly_rpc::TrustedProxies::none(),
    };
    let pool_text = cfg.pool_text.clone();
    let state = PoolState::new(cfg, upstream, replay, Arc::clone(&shares), journal);
    tokio::spawn(Arc::clone(&state).follow_upstream());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(serve(Arc::clone(&state), listener, std::future::pending()));
    Running { url, state, ledger, shares, pool_text }
}

/// Like [`start_pool`], with the shares file and the stale-work delay given.
pub async fn start_pool_stale(
    node_url: &str,
    pool: Address,
    dir: &Path,
    journal: swanomaly_pool::ledger::Journal,
    stale_after: std::time::Duration,
) -> Running {
    let replay: Arc<dyn AttemptReplay> = Arc::new(Stand);
    let (bits, fee_bps, rate_per_second) = (6, 0, 10_000);
    let channel = tonic::transport::Endpoint::from_shared(node_url.to_string()).unwrap().connect().await.unwrap();
    let upstream = Upstream::new(channel);
    let ledger = Ledger::open(dir).unwrap();
    let shares = Arc::new(Mutex::new(ShareBook::default()));
    let cfg = ServerConfig {
        pool_text: text(&pool),
        pool,
        network: NET,
        bits,
        fee: Fee::new(fee_bps).unwrap(),
        scheme: swanomaly_pool::split::Scheme::Proportional,
        stale_after,
        min_payout: 1,
        rate_per_second,
        max_workers: 8,
        max_streams_per_client: 4,
        max_replays: 4,
        proxies: swanomaly_rpc::TrustedProxies::none(),
    };
    let pool_text = cfg.pool_text.clone();
    let state = PoolState::new(cfg, upstream, replay, Arc::clone(&shares), journal);
    tokio::spawn(Arc::clone(&state).follow_upstream());
    // As the binary does: the once-a-second task is what drops stale work.
    tokio::spawn(Arc::clone(&state).housekeeping());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(serve(Arc::clone(&state), listener, std::future::pending()));
    Running { url, state, ledger, shares, pool_text }
}

/// Waits until the pool has a round of `height`.
pub async fn wait_round(pool: &Running, height: u64) {
    for _ in 0..200 {
        if pool.state.current_round().is_some_and(|r| r.round.height == height) {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    panic!("the pool never took a template of height {height}");
}
