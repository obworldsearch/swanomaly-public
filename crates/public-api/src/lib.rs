//! # swanomaly-public-api
//!
//! The public API of §18.1 (ADR 0040): REST v1 with an `OpenAPI` document, read-only `GraphQL` and a
//! WebSocket stream of new blocks, over the indexer's store; account reads and transaction
//! broadcast through a node; a per-IP rate limit. Only the public data of §7.2 is served.

#![forbid(unsafe_code)]
// async-graphql resolvers are async even when they do not await.
#![allow(clippy::unused_async, clippy::unused_async_trait_impl)]

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use async_graphql::{Context, EmptyMutation, EmptySubscription, Object, Schema, SimpleObject};
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{ConnectInfo, DefaultBodyLimit, Extension, MatchedPath, Path, Query, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use serde::{Deserialize, Serialize};

use swanomaly_consensus::emission::{allocate, mined_through_on, round_payout, subsidy_on};
use swanomaly_indexer::{BlockRow, IndexError, Indexed, ShareRow, Store, TxRow};
use swanomaly_primitives::Network;
use swanomaly_primitives::params::{BIT_UNIT, BPS_DENOMINATOR, SHARE_PRODUCER_BPS};
use swanomaly_primitives::state::TokenomicsParams;
use swanomaly_rpc::connections::{ConnectionCap, ConnectionPermit};
use swanomaly_rpc::proxy::TrustedProxies;
use swanomaly_rpc::server::RateLimiter;

pub mod addresses;
pub mod ai_history;
pub mod cache;
pub mod contribution;
pub mod metrics;
pub mod network_history;
pub mod node;
pub mod proof;
pub mod proof_cache;
pub mod share_pool;

/// Most items one list call returns.
pub const MAX_LIMIT: u32 = 100;
/// Largest accepted request body (bytes). The body is JSON with the transaction in hex, so it is twice
/// the transaction: 256 KiB takes a transaction of 128 KiB, which holds the 16 hybrid signers of a
/// multisig (16 x 5,360 bytes of signatures, about 86 KB, ADR 0134).
pub const MAX_TX_BYTES: usize = 256 * 1024;

/// A block, as served.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, SimpleObject)]
pub struct BlockView {
    height: u64,
    hash: String,
    prev_hash: String,
    timestamp: u64,
    table_id: u32,
    table_version: u32,
    /// Difficulty in bits (two decimals).
    difficulty_bits: String,
    /// Rarity in bits (two decimals): "1 in 2^bits attempts".
    rarity_bits: String,
    miner: String,
    trace_digest: String,
    /// Nonce of the winning attempt (public: anyone replays it).
    nonce: String,
    tx_count: u32,
    share_count: u32,
    confirmations: u64,
}

/// A transaction, as served.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, SimpleObject)]
pub struct TxView {
    id: String,
    height: u64,
    position: u32,
    sender: String,
    nonce: u64,
    fee: u64,
    kind: String,
    recipient: Option<String>,
    amount: Option<u64>,
    table_id: Option<u32>,
    memo: Option<String>,
}

/// A paid share, as served.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, SimpleObject)]
pub struct ShareView {
    position: u32,
    miner: String,
    commitment: String,
}

/// A block with its transactions and paid shares.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, SimpleObject)]
pub struct BlockDetail {
    block: BlockView,
    transactions: Vec<TxView>,
    shares: Vec<ShareView>,
    /// What the builder of this block received, from the share pool, for the shares it lists (ADR 0177), in cygnets. 0 when it
    /// lists none; null while the share history is still being read (and on GraphQL, which does not give it).
    listing_reward: Option<u64>,
}

/// Chain status.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, SimpleObject)]
pub struct StatusView {
    height: u64,
    hash: String,
}

/// An account, from the node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, SimpleObject)]
pub struct AccountView {
    /// Address.
    pub address: String,
    /// Balance, cygnets.
    pub balance: u64,
    /// Spendable now, cygnets.
    pub spendable: u64,
    /// Next nonce.
    pub nonce: u64,
    /// Whether the account is a multisig.
    pub multisig: bool,
    /// The policy of a multisig account (a hybrid-key account has a one-key policy, ADR 0134).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub policy: Option<PolicyView>,
}

/// A multisig policy, as the public API shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, SimpleObject)]
pub struct PolicyView {
    /// Signatures needed to move funds (the policy's threshold; the public name avoids a word the leak scan forbids).
    pub needed: u32,
    /// Keys that must always sign (indexes into `keys`).
    pub required: Vec<u32>,
    /// The keys, in policy order.
    pub keys: Vec<PolicyKeyView>,
}

/// A key of a policy. The 1,952-byte ML-DSA half of a hybrid key is not repeated here: `key_id` is the
/// 21-byte address of the key (hex), which commits to both halves.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, SimpleObject)]
pub struct PolicyKeyView {
    /// `ed25519` or `hybrid` (Ed25519 + ML-DSA-65).
    pub scheme: String,
    /// The Ed25519 public key, hex.
    pub ed25519: String,
    /// Address bytes of the key, hex (version 0x00 for Ed25519, 0x01 for hybrid).
    pub key_id: String,
}

impl PolicyView {
    /// The view of a policy.
    #[must_use]
    pub fn of(policy: &swanomaly_primitives::transaction::MultisigPolicy) -> PolicyView {
        use swanomaly_primitives::transaction::AuthKey;
        PolicyView {
            needed: u32::from(policy.threshold),
            required: policy.required.iter().map(|&i| u32::from(i)).collect(),
            keys: policy
                .keys
                .iter()
                .map(|key| {
                    let (scheme, ed25519) = match key {
                        AuthKey::Ed25519(k) => ("ed25519", k),
                        AuthKey::Hybrid { ed25519, .. } => ("hybrid", ed25519),
                    };
                    PolicyKeyView {
                        scheme: scheme.to_owned(),
                        ed25519: hex::encode(ed25519),
                        key_id: hex::encode(swanomaly_primitives::Address::from_auth_key(key).0),
                    }
                })
                .collect(),
        }
    }
}

/// A Table Registry entry: its public fields only (§7.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, SimpleObject)]
pub struct TableView {
    /// Table id.
    pub table_id: u32,
    /// Table code, for example `ATM-11`.
    pub code: String,
    /// Public name.
    pub name: String,
    /// Domain family code.
    pub family: String,
    /// Version.
    pub version: u32,
    /// Status.
    pub status: String,
    /// Cost class.
    pub cost_class: String,
    /// Base weight in the draw.
    pub weight: u32,
    /// Weight added by sponsorships.
    pub sponsored_weight: u64,
    /// Sigil index.
    pub sigil: u32,
    /// Activation height.
    pub activation_height: u64,
}

/// What the node says about its network (from `GetNetworkInfo`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeNetwork {
    /// Chain id.
    pub chain_id: u32,
    /// Address prefix of the network.
    pub network: String,
    /// Peers connected to the API's node.
    pub peers: u32,
    /// Transactions waiting in its pool.
    pub mempool_transactions: u32,
    /// Protocol version it runs.
    pub protocol_version: u32,
}

/// One block of the network series.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NetworkPoint {
    /// Height.
    pub height: u64,
    /// Timestamp (unix seconds).
    pub timestamp: u64,
    /// Difficulty in bits.
    pub difficulty_bits: String,
    /// Shares paid.
    pub shares: u32,
}

/// Network statistics over the latest blocks (explorer Network page, §17.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NetworkView {
    /// Tip height.
    pub height: u64,
    /// The API's node, when reachable.
    pub node: Option<NodeNetwork>,
    /// Blocks in the window.
    pub window_blocks: u32,
    /// Seconds between the first and the last block of the window.
    pub window_seconds: u64,
    /// Shares paid in the window.
    pub window_shares: u64,
    /// Mean block time over the window, milliseconds.
    pub mean_block_time_ms: u64,
    /// Difficulty of the tip block, in bits.
    pub difficulty_bits: String,
    /// Mean difficulty over the window, in bits.
    pub mean_difficulty_bits: String,
    /// Distinct addresses the chain has shown (miners, share holders, senders, recipients). A wallet is made on its owner's device and counts here
    /// from the first time it acts on chain.
    pub addresses_seen: u64,
    /// Reorganisations this API has seen since it started.
    pub reorgs_seen: u64,
    /// When this API started (unix seconds).
    pub reorgs_since: u64,
    /// The window's blocks, oldest first.
    pub series: Vec<NetworkPoint>,
}

/// A block reward of an address.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BlockReward {
    /// Height.
    pub height: u64,
    /// Block hash (its seal).
    pub hash: String,
    /// Timestamp.
    pub timestamp: u64,
    /// Drawn table.
    pub table_id: u32,
    /// Winner's reward: 30% of the miners' part plus half the fees, cygnets (§6.12).
    pub reward: u64,
    /// Fees in the block, cygnets.
    pub fees: u64,
    /// What the block paid its builder for the shares it lists (ADR 0177), cygnets. It comes on top of `reward`.
    pub listing_reward: u64,
}

/// Share payouts of an address in one block.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ShareReward {
    /// Paying block.
    pub height: u64,
    /// Its timestamp.
    pub timestamp: u64,
    /// Shares of this address paid.
    pub shares: u32,
    /// Shares paid in the block.
    pub paid: u32,
    /// Amount per share, cygnets.
    pub per_share: u64,
    /// Total to this address, cygnets.
    pub amount: u64,
}

/// What an address earned from mining: its own blocks and shares (§17.3 Earnings).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RewardsView {
    /// Blocks won, newest first.
    pub blocks: Vec<BlockReward>,
    /// Share payouts, newest first.
    pub shares: Vec<ShareReward>,
}

/// Bits as a decimal with two places (unitless, §17.1).
fn bits(raw: i64) -> String {
    let hundredths = i128::from(raw) * 100 / i128::from(BIT_UNIT);
    let sign = if hundredths < 0 { "-" } else { "" };
    let a = hundredths.unsigned_abs();
    format!("{sign}{}.{:02}", a / 100, a % 100)
}

fn block_view(b: &BlockRow, tip: u64) -> BlockView {
    BlockView {
        height: b.height,
        hash: b.hash.clone(),
        prev_hash: b.prev_hash.clone(),
        timestamp: b.timestamp,
        table_id: b.table_id,
        table_version: b.table_version,
        difficulty_bits: bits(b.difficulty_bits),
        rarity_bits: bits(b.rarity_bits),
        miner: b.miner.clone(),
        trace_digest: b.trace_digest.clone(),
        nonce: b.nonce.clone(),
        tx_count: b.tx_count,
        share_count: b.share_count,
        confirmations: tip.saturating_sub(b.height) + 1,
    }
}

fn tx_view(t: &TxRow) -> TxView {
    TxView {
        id: t.id.clone(),
        height: t.height,
        position: t.position,
        sender: t.sender.clone(),
        nonce: t.nonce,
        fee: t.fee,
        kind: t.kind.clone(),
        recipient: t.recipient.clone(),
        amount: t.amount,
        table_id: t.table_id,
        memo: t.memo.clone(),
    }
}

fn share_view(s: &ShareRow) -> ShareView {
    ShareView { position: s.position, miner: s.miner.clone(), commitment: s.commitment.clone() }
}

fn detail(x: &Indexed, tip: u64) -> BlockDetail {
    BlockDetail {
        block: block_view(&x.block, tip),
        transactions: x.txs.iter().map(tx_view).collect(),
        shares: x.shares.iter().map(share_view).collect(),
        listing_reward: x.shares.is_empty().then_some(0),
    }
}

/// Supply figures of the node's tip state (ADR 0106). Amounts in cygnets.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct SupplyView {
    /// Height of the state read.
    pub height: u64,
    /// The protocol's cap.
    pub max_supply: u64,
    /// Most that mining can ever create (the cap of mining minus the slow-start coins).
    pub mining_ceiling: u64,
    /// Created by mining so far.
    pub mined_supply: u64,
    /// Every coin created: mining, testnet program and, on devnet, the faucet.
    pub created_supply: u64,
    /// Created minus burned.
    pub total_supply: u64,
    /// Total minus locked amounts and protocol pools (ADR 0106).
    pub circulating_supply: u64,
    /// Burned.
    pub burned: u64,
    /// Founder coins still vesting.
    pub founder_vesting_locked: u64,
    /// Testnet-program payouts still vesting.
    pub testnet_vesting_locked: u64,
    /// Loyalty bonuses still vesting.
    pub loyalty_locked: u64,
    /// Sponsorship pool balance.
    pub sponsorship_pool: u64,
    /// Share pool of the last block, paid by the next one.
    pub round_pool: u64,
    /// Founder operations account balance (public, liquid).
    pub operations_balance: u64,
}

/// A value in millionths as a decimal with six digits (`-1_500` is `-0.001500`).
#[must_use]
pub fn micro_decimal(v: i128) -> String {
    let sign = if v < 0 { "-" } else { "" };
    let a = v.unsigned_abs();
    format!("{sign}{}.{:06}", a / 1_000_000, a % 1_000_000)
}

/// One held-out window of an AI model (ADR 0142): how well the model, then a constant guess, predicted runs it had not trained on.
/// The score is a measurement and never changes what is accepted or paid.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AiWindow {
    /// Window number (a window is 720 blocks).
    pub window: u64,
    /// Model version at the first scored run of the window.
    pub first_version: u64,
    /// Model version when the window was closed (0 while it is open).
    pub model_version: u64,
    /// Held-out runs scored in the window.
    pub scored_runs: u64,
    /// Mean squared error of the model (Brier score, lower is better), a decimal with six digits; null before any run was scored.
    pub brier: Option<String>,
    /// Mean squared error of the constant baseline guess on the same runs, a decimal with six digits.
    pub baseline_brier: Option<String>,
    /// `1 - brier / baseline_brier` as a decimal with six digits: above 0 the model beats the baseline, 1 is perfect; null before any run was scored.
    pub skill: Option<String>,
}

/// The AI model of one table and its held-out score.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AiModelView {
    /// Table id.
    pub table_id: u32,
    /// Table code, for example `SPA-02` (empty when the registry does not list it).
    pub code: String,
    /// Training steps applied so far: one per block won on this table, or, for a training-only table, one per block of the chain.
    pub version: u64,
    /// A table of base weight 0 with a model (ADR 0172): no block is ever mined on it, and every node trains it on every block.
    #[serde(default)]
    pub training_only: bool,
    /// Version of the set of tasks that trains the model.
    pub task_version: u32,
    /// Training runs per block.
    pub k: u32,
    /// Held-out runs per block.
    pub h: u32,
    /// Hash of the current weights (hex).
    pub model_hash: String,
    /// The window being filled; null before any run was scored.
    pub open_window: Option<AiWindow>,
    /// The last window that was closed; null before the first closes.
    pub last_frozen: Option<AiWindow>,
}

/// The AI models of the chain at the tip.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AiView {
    /// Tip height.
    pub height: u64,
    /// Height from which blocks train the models.
    pub training_start_height: u64,
    /// Blocks in a score window.
    pub window_blocks: u64,
    /// The first block that is scored: held-out runs need a block this many blocks old.
    pub first_scored_height: u64,
    /// One entry per table that has a model.
    pub models: Vec<AiModelView>,
}

/// The weights of one model after a block, so that they can be fetched, checked and used outside the chain (ADR 0172). The hash is
/// BLAKE3 `derive_key("swanomaly/v1/mined-train/model", dim | hidden | weights)`, the integers little endian; the weights are Q16.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiWeightsView {
    /// Table id.
    pub table_id: u32,
    /// Block the weights are those after.
    pub height: u64,
    /// Hash of that block (hex).
    pub block_hash: String,
    /// Training steps applied by then.
    pub version: u64,
    /// Features of the model.
    pub dim: u32,
    /// Hidden units (0: logistic regression).
    pub hidden: u32,
    /// The weights, Q16 integers.
    pub weights: Vec<i32>,
    /// Hash of the weights (hex).
    pub model_hash: String,
    /// Whether the table is training-only.
    pub training_only: bool,
}

/// A sponsorship campaign that is running (the record is removed by the chain when the campaign ends).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, SimpleObject)]
pub struct SponsorshipView {
    /// The id: the id of the `SponsorTable` transaction (hex).
    pub id: String,
    /// The sponsored table.
    pub table_id: u32,
    /// Draw weight the campaign adds.
    pub weight: u64,
    /// First block of the campaign.
    pub start_height: u64,
    /// The block after the last block of the campaign.
    pub end_height: u64,
    /// Cygnets of the campaign's pool not yet released to the round pools.
    pub pool_remaining: u64,
}

/// What the API reads through a node.
#[tonic::async_trait]
pub trait NodeApi: Send + Sync {
    /// An account.
    async fn account(&self, address: &str) -> Result<AccountView, String>;
    /// Broadcasts a signed transaction (Borsh); returns its id (hex).
    async fn send(&self, raw: Vec<u8>) -> Result<String, String>;
    /// The Table Registry (public fields).
    async fn tables(&self) -> Result<Vec<TableView>, String>;
    /// The sponsorship campaigns that are running. Empty when the node does not say.
    async fn sponsorships(&self) -> Result<Vec<SponsorshipView>, String> {
        Ok(Vec::new())
    }
    /// The node's network summary.
    async fn network(&self) -> Result<NodeNetwork, String> {
        Err("network information is not available".into())
    }
    /// Supply figures of the node's tip state.
    async fn supply(&self) -> Result<SupplyView, String> {
        Err("supply information is not available".into())
    }
    /// The AI models of the node's tip state, with their held-out windows (code and window sizes are filled in by the API).
    async fn models(&self) -> Result<AiView, String> {
        Err("model information is not available".into())
    }
    /// The weights of a table's model at the tip or at a recent height; `None` when the table has no model or the node no longer keeps
    /// that height.
    async fn model_weights(&self, _table_id: u32, _height: Option<u64>) -> Result<Option<AiWeightsView>, String> {
        Err("model information is not available".into())
    }
    /// The Borsh block at a height. Only [`proof::proof_view`] reads it: nothing else of it is
    /// served.
    async fn raw_block(&self, _height: u64) -> Result<Vec<u8>, String> {
        Err("block proofs are not available".into())
    }
}

/// Largest height the store can hold (a signed 64-bit column). A larger value in a request cannot name a block.
pub const MAX_HEIGHT: u64 = i64::MAX as u64;

/// Limits of the `/v1/stream` WebSocket (review finding A-2): open sockets are counted, not only requests, and a socket whose
/// client stops answering is closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StreamLimits {
    /// Open streams in total.
    pub max_total: usize,
    /// Open streams from one client address.
    pub max_per_ip: usize,
    /// A ping is sent this often.
    pub ping_every: Duration,
    /// A stream that has sent nothing (not even a pong) for this long is closed.
    pub idle_timeout: Duration,
}

impl Default for StreamLimits {
    /// 2,000 streams, 8 per address, a ping every 30 seconds, closed after 90 seconds of silence.
    fn default() -> StreamLimits {
        StreamLimits {
            max_total: 2_000,
            max_per_ip: 8,
            ping_every: Duration::from_secs(30),
            idle_timeout: Duration::from_secs(90),
        }
    }
}

/// Deployment options of the API.
#[derive(Debug, Clone, Default)]
pub struct ApiOptions {
    /// Reverse proxies whose `X-Forwarded-For` is believed (review finding A-1). Empty: the socket peer is the client.
    pub trusted_proxies: TrustedProxies,
    /// WebSocket limits.
    pub streams: StreamLimits,
}

/// The client address of a request, as the rate limiter and the stream cap see it.
#[derive(Debug, Clone, Copy)]
struct ClientIp(IpAddr);

/// The server state.
pub struct Api {
    store: Arc<dyn Store>,
    node: Arc<dyn NodeApi>,
    limiter: RateLimiter,
    proxies: TrustedProxies,
    stream_limits: StreamLimits,
    stream_cap: Arc<ConnectionCap>,
    schema: Schema<QueryRoot, EmptyMutation, EmptySubscription>,
    blocks: tokio::sync::broadcast::Sender<String>,
    metrics: metrics::ApiMetrics,
    reorgs: AtomicU64,
    proofs: proof_cache::ProofCache,
    contribution: std::sync::OnceLock<std::path::PathBuf>,
    started: u64,
    /// The last address count and when it was read: the count walks four indexes, so a busy network page must not repeat it on every request.
    wallets: std::sync::Mutex<Option<(std::time::Instant, u64)>>,
    /// The network view built from the store and when: it reads a window of 1,000 blocks, so it is rebuilt at most every [`NETWORK_TTL`].
    network_view: std::sync::Mutex<Option<(std::time::Instant, NetworkView)>>,
    /// The share pool each block paid, for the rewards of an address.
    share_pools: share_pool::SharePools,
    /// The balances read lately, for the list of addresses.
    balances: addresses::Balances,
}

impl Api {
    /// Hands the API the contribution summary to publish (ADR 0107). Without this call, nothing of
    /// it is published; a second call changes nothing.
    pub fn publish_contribution(&self, file: std::path::PathBuf) {
        let _ = self.contribution.set(file);
    }

    /// An API over a store and a node.
    #[must_use]
    pub fn new(store: Arc<dyn Store>, node: Arc<dyn NodeApi>, burst: u32, per_second: u32) -> Arc<Api> {
        Api::with_options(store, node, burst, per_second, ApiOptions::default())
    }

    /// An API with deployment options (trusted proxies, stream limits).
    #[must_use]
    pub fn with_options(
        store: Arc<dyn Store>,
        node: Arc<dyn NodeApi>,
        burst: u32,
        per_second: u32,
        options: ApiOptions,
    ) -> Arc<Api> {
        let schema = Schema::build(QueryRoot, EmptyMutation, EmptySubscription)
            .data(Arc::clone(&store))
            .limit_depth(6)
            .limit_complexity(300)
            .finish();
        Arc::new(Api {
            store,
            node,
            limiter: RateLimiter::new(burst, per_second),
            proxies: options.trusted_proxies,
            stream_limits: options.streams,
            stream_cap: ConnectionCap::new(options.streams.max_total, options.streams.max_per_ip),
            schema,
            blocks: tokio::sync::broadcast::channel(256).0,
            metrics: metrics::ApiMetrics::default(),
            reorgs: AtomicU64::new(0),
            proofs: proof_cache::ProofCache::default(),
            contribution: std::sync::OnceLock::new(),
            started: SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()),
            wallets: std::sync::Mutex::new(None),
            network_view: std::sync::Mutex::new(None),
            share_pools: share_pool::SharePools::default(),
            balances: addresses::Balances::default(),
        })
    }

    /// The number of addresses the chain has shown, at most [`WALLETS_TTL`] old.
    async fn addresses_seen(&self) -> Result<u64, ApiError> {
        let fresh =
            self.wallets.lock().ok().and_then(|g| g.filter(|(at, _)| at.elapsed() < WALLETS_TTL).map(|(_, n)| n));
        if let Some(n) = fresh {
            return Ok(n);
        }
        let n = self.blocking(|s| s.address_count()).await?;
        if let Ok(mut g) = self.wallets.lock() {
            *g = Some((std::time::Instant::now(), n));
        }
        Ok(n)
    }

    async fn blocking<T: Send + 'static>(
        &self,
        f: impl FnOnce(&dyn Store) -> Result<T, IndexError> + Send + 'static,
    ) -> Result<T, ApiError> {
        let store = Arc::clone(&self.store);
        tokio::task::spawn_blocking(move || f(store.as_ref()))
            .await
            .map_err(|_| ApiError::internal("store task failed"))?
            .map_err(|e| ApiError::internal(&e.to_string()))
    }

    async fn tip(&self) -> Result<u64, ApiError> {
        Ok(self.blocking(|s| s.tip()).await?.map_or(0, |(h, _)| h))
    }
}

/// An error response.
#[derive(Debug)]
pub struct ApiError {
    status: StatusCode,
    message: String,
}

impl ApiError {
    fn new(status: StatusCode, message: &str) -> ApiError {
        ApiError { status, message: message.into() }
    }
    fn internal(message: &str) -> ApiError {
        tracing::warn!(error = message, "public api internal error");
        ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "internal error")
    }
    fn not_found() -> ApiError {
        ApiError::new(StatusCode::NOT_FOUND, "not found")
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.status, axum::Json(serde_json::json!({ "error": self.message }))).into_response()
    }
}

type Reply<T> = Result<axum::Json<T>, ApiError>;

#[derive(Deserialize)]
struct Page {
    before: Option<u64>,
    limit: Option<u32>,
}

fn limit(l: Option<u32>) -> u32 {
    l.unwrap_or(20).clamp(1, MAX_LIMIT)
}

async fn status(State(api): State<Arc<Api>>) -> Reply<StatusView> {
    let (height, hash) = api.blocking(|s| s.tip()).await?.ok_or_else(ApiError::not_found)?;
    Ok(axum::Json(StatusView { height, hash }))
}

/// A height or cursor the store cannot hold is a bad request, not an internal error (review finding A-3).
fn in_range(before: Option<u64>) -> Result<(), ApiError> {
    if before.is_some_and(|b| b > MAX_HEIGHT) {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "before is out of range"));
    }
    Ok(())
}

async fn blocks(State(api): State<Arc<Api>>, Query(p): Query<Page>) -> Reply<Vec<BlockView>> {
    in_range(p.before)?;
    let tip = api.tip().await?;
    let lim = limit(p.limit);
    let rows = api.blocking(move |s| s.blocks(p.before, lim)).await?;
    Ok(axum::Json(rows.iter().map(|b| block_view(b, tip)).collect()))
}

async fn block(State(api): State<Arc<Api>>, Path(id): Path<String>) -> Reply<BlockDetail> {
    let tip = api.tip().await?;
    let height = if let Ok(h) = id.parse::<u64>() {
        // No block can sit at a height the store cannot hold.
        if h > MAX_HEIGHT {
            return Err(ApiError::not_found());
        }
        Some(h)
    } else if id.len() == 64 && id.bytes().all(|c| c.is_ascii_hexdigit()) {
        let hash = id.to_ascii_lowercase();
        api.blocking(move |s| s.height_of(&hash)).await?
    } else {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "a block is a height or a 64-character hash"));
    };
    let Some(height) = height else { return Err(ApiError::not_found()) };
    let x = api.blocking(move |s| s.block(height)).await?.ok_or_else(ApiError::not_found)?;
    let mut view = detail(&x, tip);
    let listed = u32::try_from(x.shares.len()).unwrap_or(u32::MAX);
    if listed > 0 {
        let chain_id = api.node.network().await.map_err(|e| ApiError::internal(&e))?.chain_id;
        let pools = api.share_pools.clone();
        let paid_from = api.blocking(move |s| pools.paid_from(s, chain_id, &[height])).await?;
        view.listing_reward = paid_from.and_then(|p| p.first().map(|pool| listing_reward(*pool, listed)));
    }
    Ok(axum::Json(view))
}

async fn tx(State(api): State<Arc<Api>>, Path(id): Path<String>) -> Reply<TxView> {
    let id = id.to_ascii_lowercase();
    let t = api.blocking(move |s| s.tx(&id)).await?.ok_or_else(ApiError::not_found)?;
    Ok(axum::Json(tx_view(&t)))
}

async fn address(State(api): State<Arc<Api>>, Path(addr): Path<String>) -> Reply<AccountView> {
    api.node.account(&addr).await.map(axum::Json).map_err(|e| ApiError::new(StatusCode::BAD_REQUEST, &e))
}

async fn address_txs(
    State(api): State<Arc<Api>>,
    Path(addr): Path<String>,
    Query(p): Query<Page>,
) -> Reply<Vec<TxView>> {
    in_range(p.before)?;
    let lim = limit(p.limit);
    let rows = api.blocking(move |s| s.address_txs(&addr, lim)).await?;
    Ok(axum::Json(rows.iter().map(tx_view).collect()))
}

async fn tables(State(api): State<Arc<Api>>) -> Reply<Vec<TableView>> {
    api.node.tables().await.map(axum::Json).map_err(|e| ApiError::internal(&e))
}

/// Optional filter of `/v1/sponsorships`.
#[derive(Deserialize)]
struct SponsorshipQuery {
    table_id: Option<u32>,
}

/// The sponsorship campaigns that are running, public chain data only; `?table_id=` keeps one table's.
async fn sponsorships(State(api): State<Arc<Api>>, Query(q): Query<SponsorshipQuery>) -> Reply<Vec<SponsorshipView>> {
    let mut all = api.node.sponsorships().await.map_err(|e| ApiError::internal(&e))?;
    if let Some(t) = q.table_id {
        all.retain(|s| s.table_id == t);
    }
    Ok(axum::Json(all))
}

/// Blocks the network statistics look back over.
pub const STATS_WINDOW: u32 = 1_000;

/// How long the network view is kept before it is built again. A block comes every two minutes: two seconds is invisible, and a thousand-row read
/// per request is not affordable at 2,000 requests per second (load test of 2026-12-16: the page saturated between 500 and 1,000 requests per second).
const NETWORK_TTL: std::time::Duration = std::time::Duration::from_secs(2);

/// How long the address count of the network page is kept before it is read again.
const WALLETS_TTL: std::time::Duration = std::time::Duration::from_secs(30);

struct WindowStats {
    blocks: u32,
}

fn window_stats(rows: &[BlockRow]) -> WindowStats {
    WindowStats { blocks: u32::try_from(rows.len()).unwrap_or(u32::MAX) }
}

async fn network(State(api): State<Arc<Api>>) -> Reply<NetworkView> {
    let cached = api
        .network_view
        .lock()
        .ok()
        .and_then(|g| g.as_ref().filter(|(at, _)| at.elapsed() < NETWORK_TTL).map(|(_, v)| v.clone()));
    let mut view = if let Some(v) = cached {
        v
    } else {
        let v = build_network(&api).await?;
        if let Ok(mut g) = api.network_view.lock() {
            *g = Some((std::time::Instant::now(), v.clone()));
        }
        v
    };
    // The node's own answer is cached by its client and may change between two builds.
    view.node = api.node.network().await.ok();
    Ok(axum::Json(view))
}

/// The network view from the store, without the node's part.
async fn build_network(api: &Api) -> Result<NetworkView, ApiError> {
    let mut rows = api.blocking(|s| s.blocks(None, STATS_WINDOW)).await?;
    rows.reverse();
    let (Some(first), Some(last)) = (rows.first(), rows.last()) else { return Err(ApiError::not_found()) };
    let window_seconds = last.timestamp.saturating_sub(first.timestamp);
    // The genesis block is not mined: the wait between it and block 1 is not a block time.
    let mined = &rows[usize::from(first.height == 0)..];
    let mined_seconds = mined.first().map_or(0, |b| last.timestamp.saturating_sub(b.timestamp));
    let intervals = u64::try_from(mined.len().saturating_sub(1)).unwrap_or(0);
    let mean_block_time_ms = mined_seconds.saturating_mul(1_000).checked_div(intervals).unwrap_or(0);
    let total_difficulty: i128 = rows.iter().map(|b| i128::from(b.difficulty_bits)).sum();
    let mean_difficulty = i64::try_from(total_difficulty / i128::try_from(rows.len()).unwrap_or(1)).unwrap_or(0);
    let w = window_stats(&rows);
    let addresses_seen = api.addresses_seen().await?;
    Ok(NetworkView {
        height: last.height,
        node: None,
        window_blocks: w.blocks,
        window_seconds,
        window_shares: rows.iter().map(|b| u64::from(b.share_count)).sum(),
        mean_block_time_ms,
        difficulty_bits: bits(last.difficulty_bits),
        mean_difficulty_bits: bits(mean_difficulty),
        addresses_seen,
        reorgs_seen: api.reorgs.load(Ordering::Relaxed),
        reorgs_since: api.started,
        series: rows
            .iter()
            .map(|b| NetworkPoint {
                height: b.height,
                timestamp: b.timestamp,
                difficulty_bits: bits(b.difficulty_bits),
                shares: b.share_count,
            })
            .collect(),
    })
}

/// Query of the proofs list.
#[derive(Debug, Deserialize)]
struct ProofRange {
    from: u64,
    limit: Option<u32>,
}

/// Most blocks one proofs request returns. A client pays one token of its own limit per block,
/// whether the proof is cached or not (ADR 0106).
pub const MAX_PROOFS: u32 = 25;

/// Re-checkable data of the blocks `from..from + limit`, oldest first, up to the tip.
async fn proofs(
    State(api): State<Arc<Api>>,
    Extension(ClientIp(client)): Extension<ClientIp>,
    Query(r): Query<ProofRange>,
) -> Reply<Vec<proof::ProofView>> {
    let tip = api.tip().await?;
    if r.from > tip {
        return Err(ApiError::not_found());
    }
    let limit = u64::from(r.limit.unwrap_or(1).clamp(1, MAX_PROOFS));
    let last = r.from.saturating_add(limit - 1).min(tip);
    // The request itself paid for the first block.
    let more = u32::try_from(last - r.from).unwrap_or(MAX_PROOFS);
    if more > 0 && !api.limiter.allow_many(client, more, Instant::now()) {
        api.metrics.rate_limited();
        return Err(ApiError::new(StatusCode::TOO_MANY_REQUESTS, "rate limited"));
    }
    // The cache is asked for the best chain's hashes as the indexer has them.
    let from = r.from;
    let hashes = api.blocking(move |s| (from..=last).map(|h| s.hash_at(h)).collect::<Result<Vec<_>, _>>()).await?;
    let mut out = Vec::new();
    for (height, hash) in (from..=last).zip(hashes) {
        // The chain got shorter since the tip was read: what is there is the answer.
        let Some(hash) = hash else { break };
        let view = api.proofs.get_or_read(&hash, || read_proof(api.node.as_ref(), height)).await.map_err(|e| {
            match e {
                // The node's own limit, like the proofs' share of it, is a "try again", not a
                // fault of this server. What was read stays cached, so the retry gets further.
                proof_cache::CacheError::Failed(why) if why != "rate limited" => ApiError::internal(&why),
                proof_cache::CacheError::Busy | proof_cache::CacheError::Failed(_) => {
                    api.metrics.rate_limited();
                    ApiError::new(StatusCode::TOO_MANY_REQUESTS, "rate limited")
                }
            }
        })?;
        out.push(proof::ProofView::clone(&view));
    }
    Ok(axum::Json(out))
}

/// Reads the block at a height from the node and keeps only its public proof.
async fn read_proof(node: &dyn NodeApi, height: u64) -> Result<proof::ProofView, String> {
    let raw = node.raw_block(height).await?;
    let block: swanomaly_primitives::block::Block =
        borsh::from_slice(&raw).map_err(|_| "the node sent a block that does not decode".to_string())?;
    proof::proof_view(&block)
}

async fn contribution_counts(State(api): State<Arc<Api>>) -> Reply<contribution::ContributionView> {
    // Read at each request, so a newer export replaces the old one without a restart.
    contribution::read(api.contribution.get().map(std::path::PathBuf::as_path))
        .map(axum::Json)
        .map_err(ApiError::internal)
}

async fn supply(State(api): State<Arc<Api>>) -> Reply<SupplyView> {
    api.node.supply().await.map(axum::Json).map_err(|e| ApiError::internal(&e))
}

/// Cygnets as SWNM with eight decimals, exact.
fn swnm_text(cygnets: u64) -> String {
    format!("{}.{:08}", cygnets / 100_000_000, cygnets % 100_000_000)
}

/// One supply figure alone, in SWNM, as plain text: the form that sites which follow coins read.
async fn supply_figure(State(api): State<Arc<Api>>, Path(figure): Path<String>) -> Result<Response, ApiError> {
    let read: fn(&SupplyView) -> u64 = match figure.as_str() {
        "circulating" => |s| s.circulating_supply,
        "total" => |s| s.total_supply,
        "max" => |s| s.max_supply,
        _ => return Err(ApiError::not_found()),
    };
    let s = api.node.supply().await.map_err(|e| ApiError::internal(&e))?;
    Ok(([(header::CONTENT_TYPE, "text/plain; charset=utf-8")], swnm_text(read(&s))).into_response())
}

/// Blocks in a held-out score window (ADR 0142), and the age a block needs before it can be scored.
const AI_WINDOW_BLOCKS: u64 = 720;

async fn ai(State(api): State<Arc<Api>>) -> Reply<AiView> {
    let mut view = api.node.models().await.map_err(|e| ApiError::internal(&e))?;
    // The registry names the tables; a failure there only leaves the codes empty.
    let codes: std::collections::HashMap<u32, String> =
        api.node.tables().await.unwrap_or_default().into_iter().map(|t| (t.table_id, t.code)).collect();
    for m in &mut view.models {
        m.code = codes.get(&m.table_id).cloned().unwrap_or_default();
    }
    view.window_blocks = AI_WINDOW_BLOCKS;
    view.first_scored_height = view.training_start_height.max(AI_WINDOW_BLOCKS);
    Ok(axum::Json(view))
}

#[derive(Deserialize)]
struct WeightsQuery {
    height: Option<u64>,
}

async fn ai_weights(
    State(api): State<Arc<Api>>,
    Path(table_id): Path<u32>,
    Query(q): Query<WeightsQuery>,
) -> Reply<AiWeightsView> {
    let view = api.node.model_weights(table_id, q.height).await.map_err(|e| ApiError::internal(&e))?;
    view.map(axum::Json).ok_or_else(ApiError::not_found)
}

/// The brief's default genesis parameters of a network, matching [`subsidy_on`].
fn default_params(chain_id: u32) -> TokenomicsParams {
    TokenomicsParams::brief_defaults(Network::from_chain_id(chain_id).unwrap_or(Network::Mainnet))
}

/// Winner's reward of block `height` on `chain_id` with `fees` (§6.12).
#[must_use]
pub fn winner_reward(chain_id: u32, height: u64, fees: u64) -> u64 {
    let b = subsidy_on(chain_id, height, mined_through_on(chain_id, height.saturating_sub(1)));
    allocate(&default_params(chain_id), height, b, fees).winner
}

/// What the miner of a listed share receives when a block that lists `paid` shares pays them from `pool` (§6.12, B.3, ADR 0177): the
/// value of one share less the part of the block's builder. `pool` is the chain's pool for that block, carried and sponsored amounts
/// included: see [`share_pool`].
#[must_use]
pub fn per_share_reward(pool: u64, paid: u32) -> u64 {
    let value = round_payout(pool, u16::try_from(paid).ok()).per_share;
    value - value.saturating_mul(SHARE_PRODUCER_BPS) / BPS_DENOMINATOR
}

/// What the builder of a block that lists `paid` shares receives for them out of `pool` (ADR 0177): the part of each share's
/// value that its miner does not.
#[must_use]
pub fn listing_reward(pool: u64, paid: u32) -> u64 {
    let value = round_payout(pool, u16::try_from(paid).ok()).per_share;
    (value - per_share_reward(pool, paid)).saturating_mul(u64::from(paid))
}

async fn address_rewards(
    State(api): State<Arc<Api>>,
    Path(addr): Path<String>,
    Query(p): Query<Page>,
) -> Reply<RewardsView> {
    in_range(p.before)?;
    let chain_id = api.node.network().await.map_err(|e| ApiError::internal(&e))?.chain_id;
    let lim = limit(p.limit);
    let before = p.before;
    let a = addr.clone();
    let mined = api.blocking(move |s| s.mined_blocks(&a, before, lim)).await?;
    let shares = api.blocking(move |s| s.share_payouts(&addr, before, lim)).await?;
    let heights: Vec<u64> = shares.iter().map(|s| s.height).chain(mined.iter().map(|m| m.block.height)).collect();
    let pools = api.share_pools.clone();
    // No amount is better than a wrong one: until the pools are read up to these blocks, the caller is asked to come back.
    let mut paid_from = api.blocking(move |s| pools.paid_from(s, chain_id, &heights)).await?.ok_or_else(|| {
        ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "the share history is still being read, try again shortly")
    })?;
    let built_from = paid_from.split_off(shares.len());
    Ok(axum::Json(RewardsView {
        blocks: mined
            .iter()
            .zip(built_from)
            .map(|(m, pool)| BlockReward {
                height: m.block.height,
                hash: m.block.hash.clone(),
                timestamp: m.block.timestamp,
                table_id: m.block.table_id,
                reward: winner_reward(chain_id, m.block.height, m.fees),
                fees: m.fees,
                listing_reward: if m.block.share_count == 0 { 0 } else { listing_reward(pool, m.block.share_count) },
            })
            .collect(),
        shares: shares
            .iter()
            .zip(paid_from)
            .map(|(s, pool)| {
                let per_share = per_share_reward(pool, s.paid);
                ShareReward {
                    height: s.height,
                    timestamp: s.timestamp,
                    shares: s.mine,
                    paid: s.paid,
                    per_share,
                    amount: per_share.saturating_mul(u64::from(s.mine)),
                }
            })
            .collect(),
    }))
}

#[derive(Deserialize)]
struct Broadcast {
    raw: String,
}

async fn broadcast(State(api): State<Arc<Api>>, axum::Json(b): axum::Json<Broadcast>) -> Reply<serde_json::Value> {
    let raw = hex::decode(b.raw.trim()).map_err(|_| ApiError::new(StatusCode::BAD_REQUEST, "raw must be hex"))?;
    if borsh::from_slice::<swanomaly_primitives::transaction::SignedTransaction>(&raw).is_err() {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "raw is not a signed transaction"));
    }
    let id = api.node.send(raw).await.map_err(|e| ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, &e))?;
    Ok(axum::Json(serde_json::json!({ "id": id })))
}

async fn openapi() -> Response {
    ([(header::CONTENT_TYPE, "application/json")], OPENAPI).into_response()
}

#[derive(Deserialize)]
struct GraphqlCall {
    query: String,
    #[serde(default)]
    variables: serde_json::Value,
}

async fn graphql(State(api): State<Arc<Api>>, axum::Json(c): axum::Json<GraphqlCall>) -> Response {
    let req = async_graphql::Request::new(c.query).variables(async_graphql::Variables::from_json(c.variables));
    let resp = api.schema.execute(req).await;
    axum::Json(serde_json::to_value(&resp).unwrap_or_default()).into_response()
}

#[derive(Deserialize)]
struct Resume {
    from: Option<u64>,
}

async fn stream(
    State(api): State<Arc<Api>>,
    Extension(ClientIp(client)): Extension<ClientIp>,
    Query(r): Query<Resume>,
    ws: WebSocketUpgrade,
) -> Response {
    // Open sockets are counted per client and in total: the request limiter counts requests, and an idle socket costs none.
    let Some(permit) = api.stream_cap.try_open(client) else {
        api.metrics.rate_limited();
        let busy = api.stream_cap.open() >= api.stream_limits.max_total;
        return if busy {
            ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "too many open streams").into_response()
        } else {
            ApiError::new(StatusCode::TOO_MANY_REQUESTS, "too many open streams from this address").into_response()
        };
    };
    // The client never needs to send more than a close or a pong: small frames only.
    ws.max_message_size(4_096).max_frame_size(4_096).on_upgrade(move |socket| serve_stream(api, socket, r.from, permit))
}

/// Sends the blocks from `from` (at most 1,000 back), then every new block, as JSON text. The permit is held until the
/// stream ends, however it ends.
async fn serve_stream(api: Arc<Api>, socket: WebSocket, from: Option<u64>, permit: ConnectionPermit) {
    api.metrics.ws_client(1);
    serve_stream_inner(&api, socket, from).await;
    api.metrics.ws_client(-1);
    drop(permit);
}

async fn serve_stream_inner(api: &Arc<Api>, mut socket: WebSocket, from: Option<u64>) {
    let mut live = api.blocks.subscribe();
    // Highest height sent, so the live side never repeats a replayed block.
    let mut sent: Option<u64> = None;
    if let Some(from) = from {
        let Ok(tip) = api.tip().await else { return };
        let start = from.max(tip.saturating_sub(1_000));
        for h in start..=tip {
            let Ok(Some(x)) = api.blocking(move |s| s.block(h)).await else { continue };
            let text = serde_json::to_string(&block_view(&x.block, tip)).unwrap_or_default();
            if socket.send(Message::Text(text.into())).await.is_err() {
                return;
            }
            sent = Some(h);
        }
    }
    // A client must show life: any frame (a pong included) counts. The server pings, so a browser that is alive answers by itself.
    let limits = api.stream_limits;
    let mut last_heard = Instant::now();
    let mut ping = tokio::time::interval(limits.ping_every);
    ping.tick().await;
    loop {
        tokio::select! {
            note = live.recv() => {
                let Ok(text) = note else { return };
                let height = serde_json::from_str::<serde_json::Value>(&text).ok().and_then(|v| v["height"].as_u64());
                match (height, sent) {
                    (Some(h), Some(s)) if h <= s => continue,
                    (Some(h), _) => sent = Some(h),
                    // A reorganisation notice: later blocks at lower heights are new.
                    (None, _) => sent = None,
                }
                if socket.send(Message::Text(text.into())).await.is_err() {
                    return;
                }
            }
            frame = socket.recv() => {
                match frame {
                    None | Some(Err(_) | Ok(Message::Close(_))) => return,
                    Some(Ok(_)) => last_heard = Instant::now(),
                }
            }
            _ = ping.tick() => {
                if last_heard.elapsed() > limits.idle_timeout || socket.send(Message::Ping(Vec::new().into())).await.is_err() {
                    return;
                }
            }
        }
    }
}

/// Watches the store's tip and publishes new blocks (and `{"reorg": height}` on rollbacks) to
/// WebSocket clients.
pub fn spawn_tip_watcher(api: Arc<Api>, every: std::time::Duration) {
    ai_history::spawn_recorder(Arc::clone(&api));
    share_pool::spawn_follower(Arc::clone(&api));
    tokio::spawn(async move {
        let mut last: Option<(u64, String)> = None;
        loop {
            tokio::time::sleep(every).await;
            let Ok(Some(tip)) = api.blocking(|s| s.tip()).await else { continue };
            if last.as_ref() == Some(&tip) {
                continue;
            }
            let start = match &last {
                Some((h, hash)) => {
                    let (h, hash) = (*h, hash.clone());
                    let same = api.blocking(move |s| s.hash_at(h)).await.ok().flatten() == Some(hash);
                    if same {
                        h + 1
                    } else {
                        api.reorgs.fetch_add(1, Ordering::Relaxed);
                        let _ = api.blocks.send(serde_json::json!({ "reorg": h.min(tip.0) }).to_string());
                        tip.0.saturating_sub(10)
                    }
                }
                None => tip.0,
            };
            for h in start..=tip.0 {
                if let Ok(Some(x)) = api.blocking(move |s| s.block(h)).await {
                    let _ = api.blocks.send(serde_json::to_string(&block_view(&x.block, tip.0)).unwrap_or_default());
                }
            }
            last = Some(tip);
        }
    });
}

async fn limit_rate(
    State(api): State<Arc<Api>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    mut req: axum::extract::Request,
    next: Next,
) -> Response {
    // Behind the reverse proxy the peer is the proxy; the client is in X-Forwarded-For, believed only from a trusted peer.
    let client = api.proxies.client_ip_http(peer.ip(), req.headers());
    req.extensions_mut().insert(ClientIp(client));
    if !api.limiter.allow(client, Instant::now()) {
        api.metrics.rate_limited();
        return ApiError::new(StatusCode::TOO_MANY_REQUESTS, "rate limited").into_response();
    }
    let started = Instant::now();
    let method = req.method().as_str().to_owned();
    let template = req.extensions().get::<MatchedPath>().map(|m| m.as_str().to_owned());
    let mut r = json_errors(next.run(req).await).await;
    let elapsed = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    api.metrics.record(&method, template.as_deref(), r.status().as_u16(), elapsed);
    let h = r.headers_mut();
    h.insert("x-content-type-options", HeaderValue::from_static("nosniff"));
    h.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, HeaderValue::from_static("*"));
    h.entry(header::CACHE_CONTROL).or_insert(HeaderValue::from_static("public, max-age=2"));
    r
}

/// The routes, documented one by one in [`OPENAPI`].
pub const ROUTES: &[(&str, &str)] = &[
    ("get", "/v1/status"),
    ("get", "/v1/blocks"),
    ("get", "/v1/blocks/{id}"),
    ("get", "/v1/tx/{id}"),
    ("post", "/v1/tx"),
    ("get", "/v1/address/{address}"),
    ("get", "/v1/address/{address}/txs"),
    ("get", "/v1/address/{address}/rewards"),
    ("get", "/v1/network"),
    ("get", "/v1/network/history"),
    ("get", "/v1/addresses"),
    ("get", "/v1/supply"),
    ("get", "/v1/supply/{figure}"),
    ("get", "/v1/ai"),
    ("get", "/v1/ai/history"),
    ("get", "/v1/ai/{table_id}/weights"),
    ("get", "/v1/contribution"),
    ("get", "/v1/proofs"),
    ("get", "/v1/tables"),
    ("get", "/v1/sponsorships"),
    ("get", "/v1/openapi.json"),
    ("post", "/v1/graphql"),
    ("get", "/v1/stream"),
];

/// The HTTP routes.
pub fn router(api: Arc<Api>) -> axum::Router {
    axum::Router::new()
        .route("/v1/status", get(status))
        .route("/v1/blocks", get(blocks))
        .route("/v1/blocks/{id}", get(block))
        .route("/v1/tx/{id}", get(tx))
        .route("/v1/tx", post(broadcast))
        .route("/v1/address/{address}", get(address))
        .route("/v1/address/{address}/txs", get(address_txs))
        .route("/v1/address/{address}/rewards", get(address_rewards))
        .route("/v1/network", get(network))
        .route("/v1/network/history", get(network_history::network_history))
        .route("/v1/addresses", get(addresses::addresses))
        .route("/v1/supply", get(supply))
        .route("/v1/supply/{figure}", get(supply_figure))
        .route("/v1/ai", get(ai))
        .route("/v1/ai/history", get(ai_history::ai_history))
        .route("/v1/ai/{table_id}/weights", get(ai_weights))
        .route("/v1/contribution", get(contribution_counts))
        .route("/v1/proofs", get(proofs))
        .route("/v1/tables", get(tables))
        .route("/v1/sponsorships", get(sponsorships))
        .route("/v1/openapi.json", get(openapi))
        .route("/v1/graphql", post(graphql))
        .route("/v1/stream", get(stream))
        .layer(DefaultBodyLimit::max(MAX_TX_BYTES))
        .layer(axum::middleware::from_fn_with_state(Arc::clone(&api), limit_rate))
        .with_state(api)
}

impl Api {
    /// The Prometheus exposition document of this API.
    #[must_use]
    pub fn metrics_text(&self) -> String {
        self.metrics.render()
    }
}

/// The metrics router (`GET /metrics`), served on its own listener (loopback or `WireGuard`).
pub fn metrics_router(api: Arc<Api>) -> axum::Router {
    axum::Router::new()
        .route(
            "/metrics",
            get(|State(api): State<Arc<Api>>| async move {
                ([(header::CONTENT_TYPE, swanomaly_metrics::CONTENT_TYPE)], api.metrics_text())
            }),
        )
        .with_state(api)
}

/// The longest message of the framework that is passed on in an error answer.
const ERROR_TEXT_CAP: usize = 2_048;

/// Every refused request answers `{"error": "..."}`, the framework's own refusals (a body that is not JSON, a parameter that is
/// not a number, an unknown path) included: a client reads one shape.
async fn json_errors(r: Response) -> Response {
    let status = r.status();
    let is_json = r.headers().get(header::CONTENT_TYPE).is_some_and(|t| t.as_bytes().starts_with(b"application/json"));
    if !(status.is_client_error() || status.is_server_error()) || is_json {
        return r;
    }
    let (parts, body) = r.into_parts();
    let text = axum::body::to_bytes(body, ERROR_TEXT_CAP).await.unwrap_or_default();
    let text = String::from_utf8_lossy(&text);
    let message = if text.is_empty() { status.canonical_reason().unwrap_or("error") } else { text.as_ref() };
    let mut out = ApiError::new(status, message).into_response();
    // What the framework said besides the text (the allowed method of a 405) stays.
    for (name, value) in &parts.headers {
        if name != header::CONTENT_TYPE && name != header::CONTENT_LENGTH {
            out.headers_mut().insert(name.clone(), value.clone());
        }
    }
    out
}

/// Read-only GraphQL over the same data.
pub struct QueryRoot;

fn store<'a>(ctx: &Context<'a>) -> async_graphql::Result<&'a Arc<dyn Store>> {
    ctx.data::<Arc<dyn Store>>()
}

async fn gq<T: Send + 'static>(
    ctx: &Context<'_>,
    f: impl FnOnce(&dyn Store) -> Result<T, IndexError> + Send + 'static,
) -> async_graphql::Result<T> {
    let s = Arc::clone(store(ctx)?);
    tokio::task::spawn_blocking(move || f(s.as_ref()))
        .await
        .map_err(|_| async_graphql::Error::new("store task failed"))?
        .map_err(|e| async_graphql::Error::new(e.to_string()))
}

#[Object]
impl QueryRoot {
    async fn status(&self, ctx: &Context<'_>) -> async_graphql::Result<Option<StatusView>> {
        Ok(gq(ctx, |s| s.tip()).await?.map(|(height, hash)| StatusView { height, hash }))
    }

    async fn blocks(
        &self,
        ctx: &Context<'_>,
        before: Option<u64>,
        limit: Option<u32>,
    ) -> async_graphql::Result<Vec<BlockView>> {
        if before.is_some_and(|b| b > MAX_HEIGHT) {
            return Err("before is out of range".into());
        }
        let tip = gq(ctx, |s| s.tip()).await?.map_or(0, |(h, _)| h);
        let lim = self::limit(limit);
        Ok(gq(ctx, move |s| s.blocks(before, lim)).await?.iter().map(|b| block_view(b, tip)).collect())
    }

    async fn block(&self, ctx: &Context<'_>, height: u64) -> async_graphql::Result<Option<BlockDetail>> {
        if height > MAX_HEIGHT {
            return Ok(None);
        }
        let tip = gq(ctx, |s| s.tip()).await?.map_or(0, |(h, _)| h);
        Ok(gq(ctx, move |s| s.block(height)).await?.map(|x| detail(&x, tip)))
    }

    async fn transaction(&self, ctx: &Context<'_>, id: String) -> async_graphql::Result<Option<TxView>> {
        Ok(gq(ctx, move |s| s.tx(&id.to_ascii_lowercase())).await?.map(|t| tx_view(&t)))
    }

    async fn address_transactions(
        &self,
        ctx: &Context<'_>,
        address: String,
        limit: Option<u32>,
    ) -> async_graphql::Result<Vec<TxView>> {
        let lim = self::limit(limit);
        Ok(gq(ctx, move |s| s.address_txs(&address, lim)).await?.iter().map(tx_view).collect())
    }
}

/// The `OpenAPI` 3.1 document of the REST routes.
pub const OPENAPI: &str = include_str!("../openapi.json");

#[cfg(test)]
mod tests;
