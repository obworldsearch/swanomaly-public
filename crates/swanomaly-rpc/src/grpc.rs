//! gRPC transport (§6.19, ADR 0018): the methods of the JSON-RPC interface over HTTP/2, served
//! from the same [`Backend`], with the same per-IP rate limit. The `Admin` service needs the
//! metadata `authorization: Bearer <token>`.

use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Instant;

use futures::{Stream, StreamExt};
use tokio_stream::wrappers::BroadcastStream;
use tonic::transport::server::TcpIncoming;
use tonic::{Request, Response, Status};

use swanomaly_primitives::block::BlockHeader;
use swanomaly_primitives::hash::{Hash, encode};
use swanomaly_primitives::{Address, Network};

use crate::delta::{IdCache, Sent};
use crate::proxy::TrustedProxies;
use crate::server::RateLimiter;
use crate::silent::Guard;
use crate::{Backend, BlockId, RpcError, codes};

/// Generated protobuf types and services.
#[allow(missing_docs, clippy::all, clippy::pedantic)]
pub mod pb {
    tonic::include_proto!("swanomaly.node.v1");
}

use pb::admin_server::{Admin, AdminServer};
use pb::node_server::{Node, NodeServer};

fn status(e: &RpcError) -> Status {
    match e.code {
        codes::INVALID_PARAMS => Status::invalid_argument(e.message.clone()),
        codes::NOT_FOUND => Status::not_found(e.message.clone()),
        codes::REJECTED => Status::failed_precondition(e.message.clone()),
        codes::RATE_LIMITED => Status::resource_exhausted(e.message.clone()),
        codes::NOT_SYNCED => Status::unavailable(e.message.clone()),
        codes::UNAUTHORISED => Status::unauthenticated(e.message.clone()),
        _ => Status::internal(e.message.clone()),
    }
}

fn network(chain_id: u32) -> Network {
    Network::from_chain_id(chain_id).unwrap_or(Network::Devnet)
}

fn header_pb(h: &BlockHeader) -> pb::Header {
    pb::Header {
        version: h.version,
        chain_id: h.chain_id,
        height: h.height,
        prev_hash: h.prev_hash.to_vec(),
        timestamp: h.timestamp,
        table_id: h.table_id,
        table_version: h.table_version,
        difficulty_bits: h.difficulty_bits,
        rarity_bits: h.rarity_bits,
        flags: h.flags,
        tx_root: h.tx_root.to_vec(),
        share_root: h.share_root.to_vec(),
        state_root: h.state_root.to_vec(),
        miner: h.miner.encode(network(h.chain_id)).unwrap_or_default(),
        trace_digest: h.trace_digest.to_vec(),
        nonce: h.nonce.to_vec(),
    }
}

fn hash32(bytes: &[u8], what: &str) -> Result<Hash, Status> {
    bytes.try_into().map_err(|_| Status::invalid_argument(format!("{what} must be 32 bytes")))
}

fn raw<T: borsh::BorshSerialize>(v: &T) -> Result<Vec<u8>, Status> {
    encode(v).map_err(|_| Status::internal("encoding"))
}

fn decode<T: borsh::BorshDeserialize>(bytes: &[u8]) -> Result<T, Status> {
    T::try_from_slice(bytes).map_err(|_| Status::invalid_argument("raw does not decode"))
}

/// Runs a blocking backend call off the async runtime.
async fn call<T: Send + 'static>(
    backend: &Arc<dyn Backend>,
    f: impl FnOnce(&dyn Backend) -> Result<T, RpcError> + Send + 'static,
) -> Result<T, Status> {
    let b = Arc::clone(backend);
    tokio::task::spawn_blocking(move || f(b.as_ref()))
        .await
        .map_err(|_| Status::internal("task failed"))?
        .map_err(|e| status(&e))
}

/// A held-out window from the JSON of `Backend::model` (the sums are decimal strings there).
fn heldout_window(w: &serde_json::Value, frozen: bool) -> Option<pb::HeldoutWindow> {
    if w.is_null() {
        return None;
    }
    let text = |k: &str| w[k].as_str().unwrap_or("0").to_string();
    let int = |k: &str| w[k].as_u64().unwrap_or(0);
    Some(pb::HeldoutWindow {
        window: int("window"),
        first_version: int("first_version"),
        score_num: text("score_num"),
        baseline_num: text("baseline_num"),
        n: int("n"),
        model_version: if frozen { int("model_version") } else { 0 },
    })
}

fn model_info(table_id: u32, v: &serde_json::Value) -> pb::ModelInfo {
    let int = |k: &str| u32::try_from(v[k].as_u64().unwrap_or(0)).unwrap_or(u32::MAX);
    pb::ModelInfo {
        table_id,
        task_version: int("task_version"),
        version: v["version"].as_u64().unwrap_or(0),
        k: int("k"),
        h: int("h"),
        model_hash: v["model_hash"].as_str().unwrap_or_default().to_string(),
        open_window: heldout_window(&v["open_window"], false),
        last_frozen: heldout_window(&v["last_frozen_window"], true),
        training_only: v["training_only"].as_bool().unwrap_or(false),
    }
}

/// gRPC calls one client may make at once, and then per second.
const BURST: u32 = 200;
/// See [`BURST`].
const PER_SECOND: u32 = 50;

struct NodeService {
    ids: IdCache,
    backend: Arc<dyn Backend>,
    limiter: Arc<RateLimiter>,
    proxies: TrustedProxies,
}

impl NodeService {
    /// Who is calling. Behind the reverse proxy the peer is the proxy: the client is in `x-forwarded-for`, believed only from a trusted peer.
    fn client<T>(&self, req: &Request<T>) -> Option<std::net::IpAddr> {
        req.remote_addr().map(|a| self.proxies.client_ip_grpc(a.ip(), req.metadata()))
    }

    fn limit<T>(&self, req: &Request<T>) -> Result<(), Status> {
        match self.client(req) {
            Some(ip) if !self.limiter.allow(ip, Instant::now()) => Err(Status::resource_exhausted("rate limited")),
            _ => Ok(()),
        }
    }

    fn address(&self, s: &str) -> Result<Address, Status> {
        Address::decode(s, network(self.backend.chain_id())).map_err(|e| Status::invalid_argument(e.to_string()))
    }
}

fn block_id(req: &pb::BlockRequest) -> Result<BlockId, Status> {
    Ok(match &req.selector {
        Some(pb::block_request::Selector::Hash(h)) => BlockId::Hash(hash32(h, "hash")?),
        Some(pb::block_request::Selector::Height(h)) => BlockId::Height(*h),
        None => BlockId::Tip,
    })
}

type TipStream = Pin<Box<dyn Stream<Item = Result<pb::Tip, Status>> + Send>>;
type WorkStream = Pin<Box<dyn Stream<Item = Result<pb::TemplateReply, Status>> + Send>>;

/// How often a work stream opened before the genesis time looks at the node clock.
const START_POLL: std::time::Duration = std::time::Duration::from_millis(200);
/// Longest gap between two templates on a work stream (§12.2).
const WORK_REFRESH: std::time::Duration = std::time::Duration::from_secs(30);
/// Shortest gap between two templates sent for a change that is not a new tip.
const WORK_UPDATE_GAP: std::time::Duration = std::time::Duration::from_secs(5);

fn template_reply(t: &crate::TemplateInfo) -> Result<pb::TemplateReply, Status> {
    Ok(pb::TemplateReply {
        height: t.template.height,
        table_id: t.template.table_id,
        table_version: t.template.table_version,
        difficulty_bits: t.template.difficulty_bits,
        rarity_bits: t.template.rarity_bits,
        hash_bits: t.hash_bits,
        template_hash: t.template.hash().map_err(|_| Status::internal("encoding"))?.to_vec(),
        template: raw(&t.template)?,
        transactions: raw(&t.transactions)?,
        share_payouts: raw(&t.share_payouts)?,
        ..Default::default()
    })
}

#[tonic::async_trait]
impl Node for NodeService {
    async fn get_block(&self, req: Request<pb::BlockRequest>) -> Result<Response<pb::BlockReply>, Status> {
        self.limit(&req)?;
        let id = block_id(req.get_ref())?;
        let (hash, block) =
            call(&self.backend, move |b| b.block(id)).await?.ok_or_else(|| Status::not_found("not found"))?;
        Ok(Response::new(pb::BlockReply {
            hash: hash.to_vec(),
            header: Some(header_pb(&block.header)),
            transaction_count: u32::try_from(block.body.transactions.len()).unwrap_or(u32::MAX),
            share_payouts: u32::try_from(block.body.share_payouts.len()).unwrap_or(u32::MAX),
            raw: raw(&block)?,
        }))
    }

    async fn get_header(&self, req: Request<pb::BlockRequest>) -> Result<Response<pb::HeaderReply>, Status> {
        self.limit(&req)?;
        let id = block_id(req.get_ref())?;
        let (hash, header) =
            call(&self.backend, move |b| b.header(id)).await?.ok_or_else(|| Status::not_found("not found"))?;
        Ok(Response::new(pb::HeaderReply { hash: hash.to_vec(), header: Some(header_pb(&header)), raw: raw(&header)? }))
    }

    async fn get_account(&self, req: Request<pb::AccountRequest>) -> Result<Response<pb::AccountReply>, Status> {
        self.limit(&req)?;
        let address = self.address(&req.get_ref().address)?;
        let info = call(&self.backend, move |b| b.account(&address)).await?;
        Ok(Response::new(pb::AccountReply {
            address: req.into_inner().address,
            balance: info.account.balance,
            spendable: info.spendable,
            nonce: info.account.nonce,
            multisig: info.account.multisig.is_some(),
            vesting: info.account.vesting.is_some(),
            multisig_policy: match &info.account.multisig {
                Some(p) => borsh::to_vec(p).map_err(|_| Status::internal("encoding"))?,
                None => Vec::new(),
            },
        }))
    }

    async fn get_balance_at(&self, req: Request<pb::BalanceAtRequest>) -> Result<Response<pb::BalanceAtReply>, Status> {
        self.limit(&req)?;
        let address = self.address(&req.get_ref().address)?;
        let height = req.get_ref().height;
        let balance = call(&self.backend, move |b| b.balance_at(&address, height))
            .await?
            .ok_or_else(|| Status::not_found("no balance history at that height"))?;
        Ok(Response::new(pb::BalanceAtReply { balance }))
    }

    async fn send_transaction(&self, req: Request<pb::RawRequest>) -> Result<Response<pb::TransactionReply>, Status> {
        self.limit(&req)?;
        let tx = decode(&req.get_ref().raw)?;
        let id = call(&self.backend, move |b| b.send_transaction(tx)).await?;
        Ok(Response::new(pb::TransactionReply { id: id.to_vec() }))
    }

    async fn get_template(&self, req: Request<pb::TemplateRequest>) -> Result<Response<pb::TemplateReply>, Status> {
        self.limit(&req)?;
        let miner = self.address(&req.get_ref().miner)?;
        let client = self.client(&req);
        let t = call(&self.backend, move |b| b.template_for(miner, client)).await?;
        Ok(Response::new(template_reply(&t)?))
    }

    type SubscribeWorkStream = WorkStream;

    async fn subscribe_work(&self, req: Request<pb::TemplateRequest>) -> Result<Response<WorkStream>, Status> {
        self.limit(&req)?;
        let miner = self.address(&req.get_ref().miner)?;
        let client = self.client(&req);
        let backend = Arc::clone(&self.backend);
        let (short_body, ids) = (req.get_ref().short_body, self.ids.clone());
        let mut tips = backend.subscribe_tips();
        let mut updates = backend.subscribe_work_updates();
        let (tx, rx) = tokio::sync::mpsc::channel(4);
        tokio::spawn(async move {
            use tokio::sync::broadcast::error::RecvError;
            let mut refresh = tokio::time::interval_at(tokio::time::Instant::now() + WORK_REFRESH, WORK_REFRESH);
            let mut updates_open = true;
            let mut sent = Sent::default();
            // Before the genesis time the stream stays open and silent: an error here would send a miner into its growing reconnect pause.
            while backend.not_started() {
                tokio::select! {
                    () = tx.closed() => return,
                    () = tokio::time::sleep(START_POLL) => {}
                }
            }
            'work: loop {
                let reply = call(&backend, move |b| b.template_for(miner, client)).await.and_then(|t| {
                    let full = template_reply(&t)?;
                    if short_body {
                        sent.shorten(full, &t, &ids).map_err(|_| Status::internal("encoding"))
                    } else {
                        Ok(full)
                    }
                });
                let failed = reply.is_err();
                if tx.send(reply).await.is_err() || failed {
                    break;
                }
                let sent_at = tokio::time::Instant::now();
                // A change that is not a new tip (the shares of the closed round, the transactions of the pool) comes many times a
                // second: it is noted and answered once per WORK_UPDATE_GAP. A new tip is always answered at once.
                let mut pending = false;
                loop {
                    tokio::select! {
                        r = tips.recv() => {
                            if matches!(r, Err(RecvError::Closed)) {
                                break 'work;
                            }
                            break;
                        }
                        r = updates.recv(), if updates_open => {
                            if matches!(r, Err(RecvError::Closed)) {
                                updates_open = false;
                            } else {
                                pending = true;
                            }
                        }
                        () = tokio::time::sleep_until(sent_at + WORK_UPDATE_GAP), if pending => break,
                        _ = refresh.tick() => break,
                        () = tx.closed() => break 'work,
                    }
                }
            }
        });
        Ok(Response::new(Box::pin(tokio_stream::wrappers::ReceiverStream::new(rx))))
    }

    async fn submit_block(&self, req: Request<pb::RawRequest>) -> Result<Response<pb::SubmitReply>, Status> {
        self.limit(&req)?;
        let block = decode(&req.get_ref().raw)?;
        let (hash, status) = call(&self.backend, move |b| b.submit_block(block)).await?;
        Ok(Response::new(pb::SubmitReply { hash: hash.to_vec(), status }))
    }

    async fn submit_share(&self, req: Request<pb::RawRequest>) -> Result<Response<pb::SubmitReply>, Status> {
        self.limit(&req)?;
        let client = self.client(&req);
        let share = decode(&req.get_ref().raw)?;
        let (hash, status) = call(&self.backend, move |b| b.submit_share_from(share, client)).await?;
        Ok(Response::new(pb::SubmitReply { hash: hash.to_vec(), status }))
    }

    async fn get_table_registry(&self, req: Request<pb::Empty>) -> Result<Response<pb::RegistryReply>, Status> {
        self.limit(&req)?;
        let tables = call(&self.backend, Backend::registry).await?;
        let statuses = ["scheduled", "active", "deprecated", "retired"];
        let classes = ["S", "M", "L"];
        let tables = tables
            .iter()
            .map(|t| {
                let e = &t.entry;
                pb::Table {
                    table_id: e.table_id,
                    code: String::from_utf8_lossy(&e.code).into_owned(),
                    name: e.public_name.clone(),
                    family: String::from_utf8_lossy(&e.family).into_owned(),
                    version: e.version,
                    status: statuses.get(usize::from(t.status)).copied().unwrap_or("unknown").into(),
                    cost_class: classes.get(usize::from(e.cost_class)).copied().unwrap_or("?").into(),
                    base_weight: e.base_weight,
                    sponsored_weight: t.sponsored_weight,
                    alpha_q16: e.alpha_q16,
                    cal_min: e.cal_min,
                    cal_max: e.cal_max,
                    c_t: t.c_t,
                    u_t: t.u_t,
                    work_offset: e.work_offset,
                    sigil: u32::from(e.sigil),
                    manifest_hash: e.manifest_hash.to_vec(),
                    package_hash: e.package_hash.to_vec(),
                    calibration_commitment: e.calibration_commitment.to_vec(),
                    activation_height: e.activation_height,
                }
            })
            .collect();
        let sponsorships = call(&self.backend, Backend::sponsorships)
            .await?
            .iter()
            .map(|s| pb::Sponsorship {
                id: s.id.to_vec(),
                table_id: s.table_id,
                weight: s.weight,
                start_height: s.start_height,
                end_height: s.end_height,
                pool_remaining: s.pool_remaining,
            })
            .collect();
        Ok(Response::new(pb::RegistryReply { tables, sponsorships }))
    }

    async fn get_difficulty(&self, req: Request<pb::Empty>) -> Result<Response<pb::DifficultyReply>, Status> {
        self.limit(&req)?;
        let d = call(&self.backend, Backend::difficulty).await?;
        Ok(Response::new(pb::DifficultyReply {
            height: d.height,
            table_id: d.table_id,
            difficulty_bits: d.difficulty_bits,
            rarity_bits: d.rarity_bits,
            hash_bits: d.difficulty_bits - d.rarity_bits,
            calibration_extension_alert: d.calibration_extension_alert,
        }))
    }

    async fn get_draw(&self, req: Request<pb::Empty>) -> Result<Response<pb::DrawReply>, Status> {
        self.limit(&req)?;
        let d = call(&self.backend, Backend::draw).await?;
        Ok(Response::new(pb::DrawReply {
            height: d.height,
            table_id: d.table_id,
            total_weight: d.total_weight,
            active_tables: u32::try_from(d.active_tables).unwrap_or(u32::MAX),
        }))
    }

    async fn get_network_info(&self, req: Request<pb::Empty>) -> Result<Response<pb::NetworkInfoReply>, Status> {
        self.limit(&req)?;
        let n = call(&self.backend, Backend::network).await?;
        Ok(Response::new(pb::NetworkInfoReply {
            chain_id: n.chain_id,
            network: network(n.chain_id).hrp().into(),
            genesis_hash: n.genesis_hash.to_vec(),
            height: n.height,
            tip: n.tip.to_vec(),
            peers: u32::try_from(n.peers).unwrap_or(u32::MAX),
            mempool_transactions: u32::try_from(n.mempool_transactions).unwrap_or(u32::MAX),
            mempool_bytes: u64::try_from(n.mempool_bytes).unwrap_or(u64::MAX),
            protocol_version: swanomaly_primitives::params::PROTOCOL_VERSION,
        }))
    }

    async fn get_models(&self, req: Request<pb::Empty>) -> Result<Response<pb::ModelsReply>, Status> {
        self.limit(&req)?;
        // Every registered table is asked; the ones without a model answer with an error and are left out.
        let reply = call(&self.backend, |b| {
            let mut models = Vec::new();
            let (mut height, mut start) = (0, 0);
            for t in b.registry()? {
                let Ok(v) = b.model(t.entry.table_id, None) else { continue };
                height = v["height"].as_u64().unwrap_or(height);
                start = v["training_start_height"].as_u64().unwrap_or(start);
                models.push(model_info(t.entry.table_id, &v));
            }
            Ok(pb::ModelsReply { height, training_start_height: start, models })
        })
        .await?;
        Ok(Response::new(reply))
    }

    async fn get_model_weights(
        &self,
        req: Request<pb::ModelWeightsRequest>,
    ) -> Result<Response<pb::ModelWeightsReply>, Status> {
        self.limit(&req)?;
        let pb::ModelWeightsRequest { table_id, height } = req.into_inner();
        let v = call(&self.backend, move |b| b.model(table_id, height)).await?;
        let int = |k: &str| u32::try_from(v[k].as_u64().unwrap_or(0)).unwrap_or(u32::MAX);
        let weights = v["weights"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|w| w.as_i64().and_then(|w| i32::try_from(w).ok()))
            .collect();
        Ok(Response::new(pb::ModelWeightsReply {
            height: v["height"].as_u64().unwrap_or(0),
            block_hash: v["block_hash"].as_str().and_then(|h| hex::decode(h).ok()).unwrap_or_default(),
            dim: int("dim"),
            hidden: int("hidden"),
            weights,
            model: Some(model_info(table_id, &v)),
        }))
    }

    async fn get_supply(&self, req: Request<pb::Empty>) -> Result<Response<pb::SupplyReply>, Status> {
        self.limit(&req)?;
        let t = call(&self.backend, Backend::tokenomics).await?;
        Ok(Response::new(pb::SupplyReply {
            height: t.height,
            max_supply: swanomaly_primitives::params::MAX_SUPPLY,
            mining_ceiling: t.mining_ceiling,
            mined_supply: t.mined_supply,
            created_supply: t.created(),
            total_supply: t.total_supply(),
            circulating_supply: t.circulating_supply(),
            burned: t.burned,
            founder_vesting_locked: t.founder_vesting_locked,
            testnet_vesting_locked: t.testnet_vesting_locked,
            loyalty_locked: t.loyalty_locked,
            sponsorship_pool: t.sponsorship_pool,
            round_pool: t.round_pool,
            operations_balance: t.operations.balance,
        }))
    }

    type SubscribeTipsStream = TipStream;

    async fn subscribe_tips(&self, req: Request<pb::Empty>) -> Result<Response<TipStream>, Status> {
        self.limit(&req)?;
        let stream = BroadcastStream::new(self.backend.subscribe_tips())
            .filter_map(|t| async move { t.ok().map(|t| Ok(pb::Tip { height: t.height, hash: t.hash.to_vec() })) });
        Ok(Response::new(Box::pin(stream)))
    }
}

struct AdminService {
    backend: Arc<dyn Backend>,
    token: Option<String>,
}

impl AdminService {
    fn authorise<T>(&self, req: &Request<T>) -> Result<(), Status> {
        let given =
            req.metadata().get("authorization").and_then(|v| v.to_str().ok()).and_then(|v| v.strip_prefix("Bearer "));
        match (&self.token, given) {
            (Some(token), Some(given))
                if token.len() == given.len()
                    && token.bytes().zip(given.bytes()).fold(0u8, |acc, (a, b)| acc | (a ^ b)) == 0 =>
            {
                Ok(())
            }
            _ => Err(Status::unauthenticated("admin methods need a bearer token")),
        }
    }
}

#[tonic::async_trait]
impl Admin for AdminService {
    async fn pending_reorg(&self, req: Request<pb::Empty>) -> Result<Response<pb::PendingReorgReply>, Status> {
        self.authorise(&req)?;
        let pending = call(&self.backend, Backend::pending_reorg).await?;
        Ok(Response::new(match pending {
            Some((tip, depth)) => pb::PendingReorgReply { pending: true, tip: tip.to_vec(), depth },
            None => pb::PendingReorgReply { pending: false, tip: Vec::new(), depth: 0 },
        }))
    }

    async fn confirm_reorg(&self, req: Request<pb::ConfirmReorgRequest>) -> Result<Response<pb::SubmitReply>, Status> {
        self.authorise(&req)?;
        let tip = hash32(&req.get_ref().tip, "tip")?;
        let (hash, status) = call(&self.backend, move |b| b.confirm_reorg(tip)).await?;
        Ok(Response::new(pb::SubmitReply { hash: hash.to_vec(), status }))
    }
}

/// The gRPC routes for a backend (exposed for tests).
pub fn routes(backend: Arc<dyn Backend>, admin_token: Option<String>) -> tonic::service::Routes {
    routes_behind(backend, admin_token, TrustedProxies::none())
}

/// [`routes`] for a node behind a reverse proxy: the rate limit is kept per client address taken from the proxy's
/// `x-forwarded-for`, believed only when the socket peer is in `proxies` (review finding A-1).
pub fn routes_behind(
    backend: Arc<dyn Backend>,
    admin_token: Option<String>,
    proxies: TrustedProxies,
) -> tonic::service::Routes {
    routes_limited(backend, admin_token, proxies, RateLimiter::new(BURST, PER_SECOND))
}

/// [`routes_behind`] with a given limiter (tests take one that never refills, so that they count calls and not time).
pub(crate) fn routes_limited(
    backend: Arc<dyn Backend>,
    admin_token: Option<String>,
    proxies: TrustedProxies,
    limiter: RateLimiter,
) -> tonic::service::Routes {
    let limiter = Arc::new(limiter);
    tonic::service::Routes::new(NodeServer::new(NodeService {
        ids: IdCache::default(),
        backend: Arc::clone(&backend),
        limiter,
        proxies,
    }))
    .add_service(AdminServer::new(AdminService { backend, token: admin_token }))
}

/// Serves gRPC on `listen` until the task is dropped.
pub async fn serve(backend: Arc<dyn Backend>, listen: SocketAddr, admin_token: Option<String>) -> std::io::Result<()> {
    serve_behind(backend, listen, admin_token, TrustedProxies::none()).await
}

/// [`serve`] behind a reverse proxy (see [`routes_behind`]).
pub async fn serve_behind(
    backend: Arc<dyn Backend>,
    listen: SocketAddr,
    admin_token: Option<String>,
    proxies: TrustedProxies,
) -> std::io::Result<()> {
    let listener = tokio::net::TcpListener::bind(listen).await?;
    tracing::info!(addr = %listen, behind_proxy = !proxies.is_empty(), "gRPC listening");
    serve_on(Guard::default(), listener, routes_behind(backend, admin_token, proxies)).await
}

/// Serves `routes` on `listener`, silent connections closed (see `silent`).
pub(crate) async fn serve_on(
    guard: Guard,
    listener: tokio::net::TcpListener,
    routes: tonic::service::Routes,
) -> std::io::Result<()> {
    let guard_pings = guard.deadlines();
    let routes = tonic::service::Routes::from(guard.track(routes.into_axum_router()));
    let incoming = TcpIncoming::from(listener).with_nodelay(Some(true)).map(move |io| io.map(|io| guard.wrap(io)));
    tonic::transport::Server::builder()
        .http2_keepalive_interval(Some(guard_pings.ping_every))
        .http2_keepalive_timeout(Some(guard_pings.ping_timeout))
        .add_routes(routes)
        .serve_with_incoming(incoming)
        .await
        .map_err(std::io::Error::other)
}

#[cfg(test)]
mod model_tests {
    use super::model_info;
    use serde_json::json;

    /// The JSON of `get_model` (service.rs) is read back into the typed reply, window sums included as decimal strings.
    #[test]
    fn a_model_reply_carries_the_open_and_the_frozen_window() {
        let v = json!({
            "height": 900, "table_id": 8002, "training_start_height": 0, "task_version": 1, "version": 12, "k": 32, "h": 8,
            "model_hash": "ab12",
            "open_window": { "window": 1, "first_version": 10, "score_num": "340282366920938463463374607431768211455", "baseline_num": "5", "n": 3 },
            "last_frozen_window": { "window": 0, "first_version": 1, "model_version": 9, "score_num": "7", "baseline_num": "8", "n": 100 },
        });
        let m = model_info(8002, &v);
        assert_eq!((m.table_id, m.version, m.k, m.h, m.model_hash.as_str()), (8002, 12, 32, 8, "ab12"));
        let open = m.open_window.unwrap();
        assert_eq!((open.window, open.n, open.model_version), (1, 3, 0));
        assert_eq!(open.score_num, "340282366920938463463374607431768211455");
        let frozen = m.last_frozen.unwrap();
        assert_eq!((frozen.window, frozen.model_version, frozen.n), (0, 9, 100));
        assert!(model_info(1, &json!({ "open_window": null })).open_window.is_none());
    }
}
