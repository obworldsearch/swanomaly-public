//! # swanomaly-rpc
//!
//! JSON-RPC 2.0 interface of the node (§6.19). Methods: `get_block`, `get_header`,
//! `get_account`, `get_balance_at`, `send_transaction`, `get_template`, `submit_share`, `submit_block`, `get_table_registry`,
//! `get_difficulty`, `get_draw`, `get_model`, `get_network_info`, `get_tokenomics` and
//! `subscribe_tips` (WebSocket only). Their
//! typed schemas live in `docs/rpc/openrpc.json`.
//!
//! - HTTP: `POST /` with a request or a batch. WebSocket: `GET /ws`, same requests plus
//!   `subscribe_tips`, which pushes `{"method": "tip", "params": {...}}` notifications.
//! - Binary structures travel as hex of their Borsh encoding (`raw` fields); amounts are
//!   cygnets as integers; addresses are Bech32m.
//! - Public methods are rate-limited per client IP (token bucket). Admin methods
//!   (`admin_pending_reorg`, `admin_confirm_reorg`) need `Authorization: Bearer <token>` over HTTP
//!   and are refused over WebSocket.
//! - Only public data crosses this interface (§7.2): no outcome, threshold or calibration curve
//!   exists in the node to begin with.

#![forbid(unsafe_code)]

pub mod connections;
pub mod delta;
pub mod grpc;
pub mod proxy;
pub mod server;
pub mod silent;

use serde_json::{Value, json};

use swanomaly_primitives::block::{Block, BlockHeader, ShareLeaf, Template};
use swanomaly_primitives::hash::{Hash, encode};
use swanomaly_primitives::state::{Account, Sponsorship, TableState};
use swanomaly_primitives::transaction::{SignedTransaction, TxKind};
use swanomaly_primitives::{Address, Network};

pub use proxy::TrustedProxies;
pub use server::{RpcConfig, serve};

/// JSON-RPC error codes.
pub mod codes {
    /// Invalid JSON.
    pub const PARSE_ERROR: i64 = -32_700;
    /// Not a valid request object.
    pub const INVALID_REQUEST: i64 = -32_600;
    /// Unknown method.
    pub const METHOD_NOT_FOUND: i64 = -32_601;
    /// Bad parameters.
    pub const INVALID_PARAMS: i64 = -32_602;
    /// Internal failure.
    pub const INTERNAL: i64 = -32_603;
    /// The node rejected the transaction or block.
    pub const REJECTED: i64 = -32_000;
    /// Not found.
    pub const NOT_FOUND: i64 = -32_001;
    /// Too many requests.
    pub const RATE_LIMITED: i64 = -32_005;
    /// No mining work: the node is catching up with its peers.
    pub const NOT_SYNCED: i64 = -32_006;
    /// Admin method without a valid bearer token.
    pub const UNAUTHORISED: i64 = -32_004;
}

/// A JSON-RPC error.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{code}: {message}")]
pub struct RpcError {
    /// Code.
    pub code: i64,
    /// Message.
    pub message: String,
}

impl RpcError {
    /// Bad parameters.
    #[must_use]
    pub fn params(message: impl Into<String>) -> RpcError {
        RpcError { code: codes::INVALID_PARAMS, message: message.into() }
    }
    /// Rejected by the node.
    #[must_use]
    pub fn rejected(message: impl Into<String>) -> RpcError {
        RpcError { code: codes::REJECTED, message: message.into() }
    }
    /// Internal failure.
    #[must_use]
    pub fn internal(message: impl Into<String>) -> RpcError {
        RpcError { code: codes::INTERNAL, message: message.into() }
    }
    /// Not found.
    #[must_use]
    pub fn not_found() -> RpcError {
        RpcError { code: codes::NOT_FOUND, message: "not found".into() }
    }
}

/// Block selector.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockId {
    /// By hash.
    Hash(Hash),
    /// Best-chain block at a height.
    Height(u64),
    /// The tip.
    Tip,
}

/// An account with its spendable part at the next height.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountInfo {
    /// The account (default when absent).
    pub account: Account,
    /// Spendable balance at the next height.
    pub spendable: u64,
}

/// A template and the body parts it commits to.
#[derive(Debug, Clone)]
pub struct TemplateInfo {
    /// Template T.
    pub template: Template,
    /// Transactions committed by `tx_root`.
    pub transactions: Vec<SignedTransaction>,
    /// Paid shares (each carries its own template, nonce and trace digest: every node replays them).
    pub share_payouts: Vec<ShareLeaf>,
    /// Hash bits L − b.
    pub hash_bits: i64,
}

/// Difficulty of the next block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DifficultyInfo {
    /// Height of the next block.
    pub height: u64,
    /// Drawn table.
    pub table_id: u32,
    /// L.
    pub difficulty_bits: i64,
    /// b.
    pub rarity_bits: i64,
    /// Calibration-extension alert (§6.8).
    pub calibration_extension_alert: bool,
}

/// Draw of the next block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DrawInfo {
    /// Height of the next block.
    pub height: u64,
    /// Table drawn by the normal draw.
    pub table_id: u32,
    /// Total effective weight W.
    pub total_weight: u64,
    /// Number of Active tables.
    pub active_tables: usize,
}

/// Network summary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetworkInfo {
    /// Chain id.
    pub chain_id: u32,
    /// Genesis hash.
    pub genesis_hash: Hash,
    /// Tip height.
    pub height: u64,
    /// Tip hash.
    pub tip: Hash,
    /// Connected peers.
    pub peers: usize,
    /// Pooled transactions.
    pub mempool_transactions: usize,
    /// Pooled bytes.
    pub mempool_bytes: usize,
}

/// A new tip, pushed to `subscribe_tips` subscribers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TipEvent {
    /// Height.
    pub height: u64,
    /// Hash.
    pub hash: Hash,
}

/// What the node provides to the RPC layer. Calls run on a blocking thread.
pub trait Backend: Send + Sync + 'static {
    /// Chain id of the network.
    fn chain_id(&self) -> u32;
    /// Whether the genesis time is still ahead of the node clock: no work is handed out until then.
    fn not_started(&self) -> bool {
        false
    }
    /// A block.
    fn block(&self, id: BlockId) -> Result<Option<(Hash, Block)>, RpcError>;
    /// A header.
    fn header(&self, id: BlockId) -> Result<Option<(Hash, BlockHeader)>, RpcError>;
    /// An account.
    fn account(&self, address: &Address) -> Result<AccountInfo, RpcError>;
    /// Balance of an account after the best-chain block at `height`; `None` when the node no
    /// longer keeps the history needed (pruned) or the height is above the tip.
    fn balance_at(&self, _address: &Address, _height: u64) -> Result<Option<u64>, RpcError> {
        Ok(None)
    }
    /// Adds a transaction to the pool and relays it. Returns its id.
    fn send_transaction(&self, tx: SignedTransaction) -> Result<Hash, RpcError>;
    /// A template paying `miner`.
    fn template(&self, miner: Address) -> Result<TemplateInfo, RpcError>;
    /// [`Self::template`] for a call that came from `client` over the network (`None`: not known). A node shares the templates it has to
    /// build between clients; backends without such a limit keep the default.
    fn template_for(&self, miner: Address, _client: Option<std::net::IpAddr>) -> Result<TemplateInfo, RpcError> {
        self.template(miner)
    }
    /// Submits a share of the round of the tip (a template, its nonce and the trace digest it replays to). The node replays it,
    /// keeps it for the next block and gossips it (ADR 0139). Returns the share commitment and an outcome label.
    fn submit_share(&self, _share: ShareLeaf) -> Result<(Hash, String), RpcError> {
        Err(RpcError::internal("shares are not accepted by this backend"))
    }
    /// [`Self::submit_share`] for a call that came from `client` over the network (`None`: not known). A node bounds the replays a
    /// client can ask for; backends without such a limit keep the default.
    fn submit_share_from(
        &self,
        share: ShareLeaf,
        _client: Option<std::net::IpAddr>,
    ) -> Result<(Hash, String), RpcError> {
        self.submit_share(share)
    }
    /// Submits a block. Returns its hash and an outcome label.
    fn submit_block(&self, block: Block) -> Result<(Hash, String), RpcError>;
    /// Every registry entry with its state.
    fn registry(&self) -> Result<Vec<TableState>, RpcError>;
    /// The sponsorship campaigns that are running, sorted by id (a campaign's record is removed when it ends). Empty by default.
    fn sponsorships(&self) -> Result<Vec<Sponsorship>, RpcError> {
        Ok(Vec::new())
    }
    /// Difficulty of the next block.
    fn difficulty(&self) -> Result<DifficultyInfo, RpcError>;
    /// Draw of the next block.
    fn draw(&self) -> Result<DrawInfo, RpcError>;
    /// The AI model of a table and its held-out window (ADR 0142), as JSON, after the block at `height` (the tip when `None`); an error
    /// where the table has no model, the height is no longer kept or the backend does not train.
    fn model(&self, _table_id: u32, _height: Option<u64>) -> Result<Value, RpcError> {
        Err(RpcError::internal("models are not available from this backend"))
    }
    /// Network summary.
    fn network(&self) -> Result<NetworkInfo, RpcError>;
    /// Supply figures and the labelled founder accounts at the tip (ADR 0087).
    fn tokenomics(&self) -> Result<swanomaly_primitives::state::TokenomicsSnapshot, RpcError> {
        Err(RpcError::internal("tokenomics data is not available"))
    }
    /// Tip notifications.
    fn subscribe_tips(&self) -> tokio::sync::broadcast::Receiver<TipEvent>;
    /// Signals a new template without a new tip (for example when the transactions of the pool change). Backends without such events keep the default, which never fires.
    fn subscribe_work_updates(&self) -> tokio::sync::broadcast::Receiver<()> {
        // A closed channel: subscribers see it closed and stop listening.
        tokio::sync::broadcast::channel(1).1
    }
    /// A heavier branch refused by the 720-block guard, with the blocks it would disconnect (admin).
    fn pending_reorg(&self) -> Result<Option<(Hash, u64)>, RpcError>;
    /// Operator confirmation of the refused reorganisation to `tip` (admin, §6.9).
    fn confirm_reorg(&self, tip: Hash) -> Result<(Hash, String), RpcError>;
}

fn hx(bytes: &[u8]) -> String {
    hex::encode(bytes)
}

/// A key of a multisig policy as JSON: an Ed25519 key stays a hex string; a hybrid key is an object
/// with both halves (ADR 0134).
fn auth_key_json(key: &swanomaly_primitives::transaction::AuthKey) -> Value {
    use swanomaly_primitives::transaction::AuthKey;
    match key {
        AuthKey::Ed25519(k) => json!(hx(k)),
        AuthKey::Hybrid { ed25519, ml_dsa_65 } => {
            json!({ "scheme": "hybrid", "ed25519": hx(ed25519), "ml_dsa_65": hx(ml_dsa_65.as_slice()) })
        }
    }
}

fn raw<T: borsh::BorshSerialize>(v: &T) -> Result<String, RpcError> {
    encode(v).map(hex::encode).map_err(|_| RpcError::internal("encoding"))
}

fn network(chain_id: u32) -> Network {
    Network::from_chain_id(chain_id).unwrap_or(Network::Devnet)
}

fn addr(a: &Address, chain_id: u32) -> String {
    a.encode(network(chain_id)).unwrap_or_default()
}

fn param<'a>(params: &'a Value, name: &str) -> Option<&'a Value> {
    params.get(name)
}

fn hex_param<const N: usize>(params: &Value, name: &str) -> Result<[u8; N], RpcError> {
    let s = param(params, name).and_then(Value::as_str).ok_or_else(|| RpcError::params(format!("`{name}` missing")))?;
    let bytes = hex::decode(s).map_err(|_| RpcError::params(format!("`{name}` is not hex")))?;
    bytes.try_into().map_err(|_| RpcError::params(format!("`{name}` must be {N} bytes")))
}

fn raw_param<T: borsh::BorshDeserialize>(params: &Value) -> Result<T, RpcError> {
    let s = param(params, "raw").and_then(Value::as_str).ok_or_else(|| RpcError::params("`raw` missing"))?;
    let bytes = hex::decode(s).map_err(|_| RpcError::params("`raw` is not hex"))?;
    T::try_from_slice(&bytes).map_err(|_| RpcError::params("`raw` does not decode"))
}

fn block_id(params: &Value) -> Result<BlockId, RpcError> {
    if param(params, "hash").is_some() {
        return Ok(BlockId::Hash(hex_param(params, "hash")?));
    }
    match param(params, "height") {
        Some(v) => v.as_u64().map(BlockId::Height).ok_or_else(|| RpcError::params("`height` must be an integer")),
        None => Ok(BlockId::Tip),
    }
}

fn address_param(params: &Value, chain_id: u32, name: &str) -> Result<Address, RpcError> {
    let s = param(params, name).and_then(Value::as_str).ok_or_else(|| RpcError::params(format!("`{name}` missing")))?;
    Address::decode(s, network(chain_id)).map_err(|e| RpcError::params(format!("`{name}`: {e}")))
}

/// JSON view of a header.
#[must_use]
pub fn header_json(hash: &Hash, h: &BlockHeader) -> Value {
    json!({
        "hash": hx(hash),
        "version": h.version,
        "chain_id": h.chain_id,
        "height": h.height,
        "prev_hash": hx(&h.prev_hash),
        "timestamp": h.timestamp,
        "table_id": h.table_id,
        "table_version": h.table_version,
        "difficulty_bits": h.difficulty_bits,
        "rarity_bits": h.rarity_bits,
        "hash_bits": h.difficulty_bits - h.rarity_bits,
        "flags": h.flags,
        "tx_root": hx(&h.tx_root),
        "share_root": hx(&h.share_root),
        "state_root": hx(&h.state_root),
        "miner": addr(&h.miner, h.chain_id),
        "trace_digest": hx(&h.trace_digest),
        "nonce": hx(&h.nonce),
    })
}

fn kind_name(kind: &TxKind) -> &'static str {
    match kind {
        TxKind::Transfer { .. } => "transfer",
        TxKind::MultisigCreate { .. } => "multisig_create",
        TxKind::MultisigUpdate { .. } => "multisig_update",
        TxKind::SponsorTable { .. } => "sponsor_table",
        TxKind::RegistryUpdate { .. } => "registry_update",
        TxKind::MultisigRotate { .. } => "multisig_rotate",
    }
}

/// JSON summary of a transaction.
pub fn tx_json(stx: &SignedTransaction) -> Result<Value, RpcError> {
    let tx = &stx.tx;
    let id = tx.id().map_err(|_| RpcError::internal("encoding"))?;
    let mut v = json!({
        "id": hx(&id),
        "kind": kind_name(&tx.kind),
        "sender": addr(&tx.sender, tx.chain_id),
        "nonce": tx.nonce,
        "fee": tx.fee,
        "signatures": stx.signatures.len(),
    });
    match &tx.kind {
        TxKind::Transfer { to, amount, memo } => {
            v["to"] = json!(addr(to, tx.chain_id));
            v["amount"] = json!(amount);
            v["memo"] = json!(hx(memo));
        }
        TxKind::SponsorTable { table_id, amount, duration_blocks } => {
            v["table_id"] = json!(table_id);
            v["amount"] = json!(amount);
            v["duration_blocks"] = json!(duration_blocks);
        }
        _ => {}
    }
    Ok(v)
}

fn sponsorship_json(s: &Sponsorship) -> Value {
    json!({
        "id": hx(&s.id),
        "table_id": s.table_id,
        "weight": s.weight,
        "start_height": s.start_height,
        "end_height": s.end_height,
        "pool_remaining": s.pool_remaining,
    })
}

fn table_json(t: &TableState) -> Value {
    let e = &t.entry;
    let status =
        ["scheduled", "active", "deprecated", "retired"].get(usize::from(t.status)).copied().unwrap_or("unknown");
    let class = ["S", "M", "L"].get(usize::from(e.cost_class)).copied().unwrap_or("?");
    json!({
        "table_id": e.table_id,
        "code": String::from_utf8_lossy(&e.code),
        "name": e.public_name,
        "family": String::from_utf8_lossy(&e.family),
        "version": e.version,
        "status": status,
        "cost_class": class,
        "base_weight": e.base_weight,
        "sponsored_weight": t.sponsored_weight,
        "alpha_q16": e.alpha_q16,
        "cal_min": e.cal_min,
        "cal_max": e.cal_max,
        "c_t": t.c_t,
        "u_t": t.u_t,
        "work_offset": e.work_offset,
        "sigil": e.sigil,
        "manifest_hash": hx(&e.manifest_hash),
        "package_hash": hx(&e.package_hash),
        "calibration_commitment": hx(&e.calibration_commitment),
        "activation_height": e.activation_height,
    })
}

/// Dispatches one method call. `subscribe_tips` is handled by the WebSocket layer.
pub fn dispatch(backend: &dyn Backend, method: &str, params: &Value, admin: bool) -> Result<Value, RpcError> {
    dispatch_from(backend, method, params, admin, None)
}

/// [`dispatch`] for a call that came from `client` over the network (`None`: not known).
#[allow(clippy::too_many_lines, reason = "one flat match arm per method of §6.19")]
pub fn dispatch_from(
    backend: &dyn Backend,
    method: &str,
    params: &Value,
    admin: bool,
    client: Option<std::net::IpAddr>,
) -> Result<Value, RpcError> {
    let chain_id = backend.chain_id();
    if method.starts_with("admin_") && !admin {
        return Err(RpcError { code: codes::UNAUTHORISED, message: "admin methods need a bearer token".into() });
    }
    match method {
        "admin_pending_reorg" => Ok(match backend.pending_reorg()? {
            Some((tip, depth)) => json!({ "tip": hx(&tip), "depth": depth }),
            None => Value::Null,
        }),
        "admin_confirm_reorg" => {
            let (hash, status) = backend.confirm_reorg(hex_param(params, "tip")?)?;
            Ok(json!({ "hash": hx(&hash), "status": status }))
        }
        "get_block" => {
            let (hash, block) = backend.block(block_id(params)?)?.ok_or_else(RpcError::not_found)?;
            let txs = block.body.transactions.iter().map(tx_json).collect::<Result<Vec<_>, _>>()?;
            Ok(json!({
                "header": header_json(&hash, &block.header),
                "transactions": txs,
                "share_payouts": block.body.share_payouts.len(),
                "raw": raw(&block)?,
            }))
        }
        "get_header" => {
            let (hash, header) = backend.header(block_id(params)?)?.ok_or_else(RpcError::not_found)?;
            Ok(json!({ "header": header_json(&hash, &header), "raw": raw(&header)? }))
        }
        "get_balance_at" => {
            let a = address_param(params, chain_id, "address")?;
            let h = param(params, "height")
                .and_then(Value::as_u64)
                .ok_or_else(|| RpcError::params("`height` must be an integer"))?;
            let balance = backend.balance_at(&a, h)?.ok_or_else(RpcError::not_found)?;
            Ok(json!({ "address": addr(&a, chain_id), "height": h, "balance": balance }))
        }
        "get_account" => {
            let a = address_param(params, chain_id, "address")?;
            let info = backend.account(&a)?;
            Ok(json!({
                "address": addr(&a, chain_id),
                "balance": info.account.balance,
                "spendable": info.spendable,
                "nonce": info.account.nonce,
                "multisig": info.account.multisig.as_ref().map(|p| json!({
                    "threshold": p.threshold,
                    "keys": p.keys.iter().map(auth_key_json).collect::<Vec<_>>(),
                    "required": p.required,
                })),
                "vesting": info.account.vesting.as_ref().map(|v| json!({
                    "allocation": v.allocation,
                    "start_height": v.start_height,
                    "locked_bps_at_start": v.locked_bps_at_start,
                    "duration_blocks": v.duration_blocks,
                })),
            }))
        }
        "send_transaction" => {
            let tx: SignedTransaction = raw_param(params)?;
            let id = backend.send_transaction(tx)?;
            Ok(json!({ "id": hx(&id) }))
        }
        "get_template" => {
            let miner = address_param(params, chain_id, "miner")?;
            let t = backend.template(miner)?;
            Ok(json!({
                "height": t.template.height,
                "table_id": t.template.table_id,
                "table_version": t.template.table_version,
                "difficulty_bits": t.template.difficulty_bits,
                "rarity_bits": t.template.rarity_bits,
                "hash_bits": t.hash_bits,
                "template_hash": hx(&t.template.hash().map_err(|_| RpcError::internal("encoding"))?),
                "template": raw(&t.template)?,
                "transactions": raw(&t.transactions)?,
                "share_payouts": raw(&t.share_payouts)?,
            }))
        }
        "submit_share" => {
            let share: ShareLeaf = raw_param(params)?;
            let (commitment, status) = backend.submit_share_from(share, client)?;
            Ok(json!({ "commitment": hx(&commitment), "status": status }))
        }
        "submit_block" => {
            let block: Block = raw_param(params)?;
            let (hash, status) = backend.submit_block(block)?;
            Ok(json!({ "hash": hx(&hash), "status": status }))
        }
        "get_table_registry" => {
            let tables = backend.registry()?;
            let sponsorships = backend.sponsorships()?;
            Ok(json!({
                "tables": tables.iter().map(table_json).collect::<Vec<_>>(),
                "sponsorships": sponsorships.iter().map(sponsorship_json).collect::<Vec<_>>(),
            }))
        }
        "get_difficulty" => {
            let d = backend.difficulty()?;
            Ok(json!({
                "height": d.height,
                "table_id": d.table_id,
                "difficulty_bits": d.difficulty_bits,
                "rarity_bits": d.rarity_bits,
                "hash_bits": d.difficulty_bits - d.rarity_bits,
                "calibration_extension_alert": d.calibration_extension_alert,
                // §6.8 step 5: b is phrased as "about 1 attempt in 2^b reaches this rarity".
                "rarity_phrase": format!("about 1 attempt in 2^{} reaches this rarity", Fixed16(d.rarity_bits)),
            }))
        }
        "get_model" => {
            let table_id = param(params, "table_id")
                .and_then(Value::as_u64)
                .and_then(|v| u32::try_from(v).ok())
                .ok_or_else(|| RpcError::params("`table_id` must be an integer"))?;
            let height = match param(params, "height") {
                None | Some(Value::Null) => None,
                Some(v) => Some(v.as_u64().ok_or_else(|| RpcError::params("`height` must be an integer"))?),
            };
            backend.model(table_id, height)
        }
        "get_draw" => {
            let d = backend.draw()?;
            Ok(json!({
                "height": d.height,
                "table_id": d.table_id,
                "total_weight": d.total_weight,
                "active_tables": d.active_tables,
            }))
        }
        "get_network_info" => {
            let n = backend.network()?;
            Ok(json!({
                "chain_id": n.chain_id,
                "network": network(n.chain_id).hrp(),
                "genesis_hash": hx(&n.genesis_hash),
                "height": n.height,
                "tip": hx(&n.tip),
                "peers": n.peers,
                "mempool_transactions": n.mempool_transactions,
                "mempool_bytes": n.mempool_bytes,
                "protocol_version": swanomaly_primitives::params::PROTOCOL_VERSION,
            }))
        }
        "get_tokenomics" => {
            let t = backend.tokenomics()?;
            let account = |label: &str, a: &swanomaly_primitives::state::LabelledAccount| json!({ "label": label, "address": addr(&a.address, chain_id), "balance": a.balance, "spendable": a.spendable });
            Ok(json!({
                "height": t.height,
                "params": {
                    "slow_start_blocks": t.params.slow_start_blocks,
                    "slow_start_initial_bps": t.params.slow_start_initial_bps,
                    "founder_operations_bps": t.params.founder_operations_bps,
                    "founder_vesting_blocks": t.params.founder_vesting_blocks,
                    "testnet_ceiling": t.params.testnet_ceiling,
                    "testnet_conversion_cap": t.params.testnet_conversion_cap,
                    "testnet_tswnm_per_swnm": t.params.testnet_tswnm_per_swnm,
                    "dev_fund_bps": t.params.dev_fund_bps,
                    "launch_dev_fund_bps": t.params.launch_dev_fund_bps,
                    "launch_fund_blocks": t.params.launch_fund_blocks,
                },
                "mined_supply": t.mined_supply,
                "max_supply": swanomaly_primitives::params::MAX_SUPPLY,
                "created_supply": t.created(),
                "total_supply": t.total_supply(),
                "circulating_supply": t.circulating_supply(),
                "round_pool": t.round_pool,
                "sponsorship_pool": t.sponsorship_pool,
                "mining_ceiling": t.mining_ceiling,
                "slow_start_unemitted": t.slow_start_unemitted,
                "slow_start_factor_bps": t.slow_start_factor_bps,
                "operations_account": account("Founder operations account", &t.operations),
                "founder_vesting_account": account("Founder vesting account", &t.founder_vesting),
                "founder_vesting_locked": t.founder_vesting_locked,
                "founder_sponsored": t.founder_sponsored,
                "founder_reserved_for_sponsorship": t.founder_reserved,
                "burned": t.burned,
                "testnet": {
                    "participants": t.testnet_participants,
                    "payouts": t.testnet_payouts,
                    "vesting_locked": t.testnet_vesting_locked,
                    "loyalty_bonuses": t.loyalty_bonuses,
                    "loyalty_locked": t.loyalty_locked,
                },
            }))
        }
        "subscribe_tips" => Err(RpcError::params("subscribe_tips needs the WebSocket endpoint /ws")),
        _ => Err(RpcError { code: codes::METHOD_NOT_FOUND, message: format!("unknown method `{method}`") }),
    }
}

/// Bit units shown in bits with four decimals, using integer arithmetic only.
struct Fixed16(i64);

impl core::fmt::Display for Fixed16 {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let sign = if self.0 < 0 { "-" } else { "" };
        let v = self.0.unsigned_abs();
        let whole = v >> 16;
        let frac = ((v & 0xFFFF) * 10_000) >> 16;
        write!(f, "{sign}{whole}.{frac:04}")
    }
}

/// Handles one JSON-RPC request object; `None` for a notification.
pub fn handle_request(backend: &dyn Backend, request: &Value, admin: bool) -> Option<Value> {
    handle_request_from(backend, request, admin, None)
}

/// [`handle_request`] for a request of `client`.
pub fn handle_request_from(
    backend: &dyn Backend,
    request: &Value,
    admin: bool,
    client: Option<std::net::IpAddr>,
) -> Option<Value> {
    let id = request.get("id").cloned();
    let valid = request.get("jsonrpc").and_then(Value::as_str) == Some("2.0");
    let method = request.get("method").and_then(Value::as_str);
    let response = match (valid, method) {
        (true, Some(m)) => {
            let params = request.get("params").cloned().unwrap_or_else(|| json!({}));
            if params.is_object() {
                dispatch_from(backend, m, &params, admin, client)
            } else {
                Err(RpcError::params("params must be an object of named parameters"))
            }
        }
        _ => Err(RpcError { code: codes::INVALID_REQUEST, message: "invalid request".into() }),
    };
    let id = id?;
    Some(match response {
        Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
        Err(e) => json!({ "jsonrpc": "2.0", "id": id, "error": { "code": e.code, "message": e.message } }),
    })
}

/// The most calls of one batch. A batch takes one rate token, so its length is what bounds the work one request can ask for (review 2026-12-19, H4).
pub const MAX_BATCH: usize = 100;

/// Handles a request body: one request or a batch.
pub fn handle_body(backend: &dyn Backend, body: &[u8], admin: bool) -> Option<Value> {
    handle_body_from(backend, body, admin, None)
}

/// [`handle_body`] for a body sent by `client`.
pub fn handle_body_from(
    backend: &dyn Backend,
    body: &[u8],
    admin: bool,
    client: Option<std::net::IpAddr>,
) -> Option<Value> {
    let Ok(value) = serde_json::from_slice::<Value>(body) else {
        return Some(
            json!({ "jsonrpc": "2.0", "id": null, "error": { "code": codes::PARSE_ERROR, "message": "parse error" } }),
        );
    };
    match value {
        Value::Array(items) if items.is_empty() => Some(
            json!({ "jsonrpc": "2.0", "id": null, "error": { "code": codes::INVALID_REQUEST, "message": "empty batch" } }),
        ),
        Value::Array(items) if items.len() > MAX_BATCH => Some(
            json!({ "jsonrpc": "2.0", "id": null, "error": { "code": codes::INVALID_REQUEST, "message": "batch too long" } }),
        ),
        Value::Array(items) => {
            let out: Vec<Value> = items.iter().filter_map(|r| handle_request_from(backend, r, admin, client)).collect();
            (!out.is_empty()).then_some(Value::Array(out))
        }
        other => handle_request_from(backend, &other, admin, client),
    }
}

#[cfg(test)]
mod tests;
