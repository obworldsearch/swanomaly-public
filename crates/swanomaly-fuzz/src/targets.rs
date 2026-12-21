//! The targets, with seeds taken from a real devnet chain (genesis plus four produced blocks).

#![allow(clippy::panic, reason = "a target reports a failure by panicking")]

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use borsh::{BorshDeserialize, BorshSerialize};
use rand::SeedableRng;
use rand::rngs::StdRng;

use swanomaly_consensus::rules::minimum_fee;
use swanomaly_crypto::auth::{self, HybridKeyPair};
use swanomaly_indexer::Store;
use swanomaly_node::compact::{Gossip, decode_gossip, encode_gossip, short_id};
use swanomaly_node::devnet::{DEVNET_GENESIS_TIME, DevnetKeys};
use swanomaly_node::service::{Node, Shared, answer, mine_block_with_trainer, produce_block_at};
use swanomaly_p2p::{SYNC_MAX_BLOCKS, SYNC_MAX_HEADERS, SnapshotOffer, SyncRequest, SyncResponse};
use swanomaly_primitives::block::{Block, BlockHeader, ShareLeaf, Template};
use swanomaly_primitives::state::{FrozenScore, HeldoutRecord, ModelRecord, TrainingParams};
use swanomaly_primitives::transaction::{
    AuthKey, KeySignature, MultisigPolicy, SignedTransaction, Transaction, TxKind,
};
use swanomaly_primitives::{Address, Network};
use swanomaly_public_api::{AccountView, NodeApi, TableView};
use swanomaly_rpc::{Backend, BlockId};
use swanomaly_state::train::{HeldoutSums, ModelTrainer, TrainError, TrainRequest, Trained};

use crate::{Outcome, Target};

/// A devnet chain in a temporary directory, the public API over its blocks, and a runtime.
pub struct Harness {
    shared: Shared,
    runtime: tokio::runtime::Runtime,
    api: axum::Router,
    blocks: Vec<Block>,
    txs: Vec<SignedTransaction>,
    template: Template,
    keys: Arc<DevnetKeys>,
    dir: PathBuf,
}

impl Drop for Harness {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// The node behind the public API: offline (the API's own parsing is under test).
struct Offline;

#[tonic::async_trait]
impl NodeApi for Offline {
    async fn account(&self, _address: &str) -> Result<AccountView, String> {
        Err("offline".into())
    }
    async fn send(&self, _raw: Vec<u8>) -> Result<String, String> {
        Err("offline".into())
    }
    async fn tables(&self) -> Result<Vec<TableView>, String> {
        Ok(Vec::new())
    }
}

fn transfer(keys: &DevnetKeys, nonce: u64, memo: &[u8]) -> anyhow::Result<SignedTransaction> {
    let make = |fee: u64| -> anyhow::Result<SignedTransaction> {
        let tx = Transaction {
            chain_id: Network::Devnet.chain_id(),
            sender: keys.faucet.address(),
            nonce,
            fee,
            kind: TxKind::Transfer { to: keys.miner.address(), amount: 1_000, memo: memo.to_vec() },
        };
        let id = tx.id()?;
        let signature = KeySignature::ed25519(0, keys.faucet.public_key(), keys.faucet.sign(&id));
        Ok(SignedTransaction { tx, signatures: vec![signature] })
    };
    make(minimum_fee(borsh::to_vec(&make(0)?)?.len()))
}

/// Seeds for the hybrid signature schemes (ADR 0134): a transfer from a hybrid account, the two
/// conversion transactions of the devnet faucet (admitted by the node), and a multisig of 16 hybrid
/// signers (the stateless rules only; its sender has no policy).
fn hybrid_seeds(keys: &DevnetKeys) -> anyhow::Result<Vec<SignedTransaction>> {
    let faucet_seed = swanomaly_primitives::tagged_hash("swanomaly/devnet/key", &[b"faucet".as_slice(), &[0]].concat());
    let hybrid = HybridKeyPair::from_ed25519_seed(&faucet_seed);
    let chain_id = Network::Devnet.chain_id();
    let hybrid_signed = |sender: Address,
                         nonce: u64,
                         kind: TxKind,
                         indexes: &[u8]|
     -> anyhow::Result<SignedTransaction> {
        let tx = Transaction { chain_id, sender, nonce, fee: 1_000_000, kind };
        let id = tx.id()?;
        let signatures = indexes
            .iter()
            .map(|&key_index| {
                if key_index == 0 && sender != hybrid.address() {
                    Ok(KeySignature::ed25519(0, keys.faucet.public_key(), keys.faucet.sign(&id)))
                } else {
                    Ok(KeySignature { key_index, key: hybrid.public_key(), signature: hybrid.sign_deterministic(&id)? })
                }
            })
            .collect::<anyhow::Result<Vec<_>>>()?;
        Ok(SignedTransaction { tx, signatures })
    };
    let own = AuthKey::Ed25519(keys.faucet.public_key());
    let create = MultisigPolicy { threshold: 2, keys: vec![own, hybrid.public_key()], required: vec![] };
    let update = MultisigPolicy { threshold: 1, keys: vec![hybrid.public_key()], required: vec![] };
    let transfer = TxKind::Transfer { to: keys.miner.address(), amount: 1_000, memo: vec![] };
    let many = MultisigPolicy { threshold: 16, keys: vec![hybrid.public_key(); 16], required: vec![] };
    Ok(vec![
        hybrid_signed(hybrid.address(), 0, transfer, &[0])?,
        hybrid_signed(keys.faucet.address(), 0, TxKind::MultisigCreate { policy: create }, &[0, 1])?,
        hybrid_signed(keys.faucet.address(), 1, TxKind::MultisigUpdate { policy: update }, &[0, 1])?,
        hybrid_signed(
            keys.faucet.address(),
            2,
            TxKind::MultisigCreate { policy: many },
            &(0..16).collect::<Vec<u8>>(),
        )?,
    ])
}

/// A node whose model trainer skips the step: it hands the weights back as they came and scores nothing (ADR 0142).
struct SkipsTraining;

impl ModelTrainer for SkipsTraining {
    fn train(&self, r: &TrainRequest<'_>) -> Result<Trained, TrainError> {
        Ok(Trained { weights: r.weights.to_vec(), heldout: HeldoutSums::default() })
    }
}

impl Harness {
    /// Builds the devnet chain and the API.
    pub fn new() -> anyhow::Result<Harness> {
        let keys = Arc::new(DevnetKeys::derive()?);
        let genesis = swanomaly_state::genesis::build(&keys.launch_genesis_config()?)?;
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_nanos();
        let dir = std::env::temp_dir().join(format!("swanomaly-fuzz-{}-{nanos}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let shared = Shared::new(Node::open(&dir, Some(&genesis))?, None).with_devnet(Arc::clone(&keys));
        let mut rng = StdRng::seed_from_u64(7);
        for i in 1..=4u64 {
            produce_block_at(&shared, &keys, &mut rng, DEVNET_GENESIS_TIME + 120 * i)?;
        }
        let blocks: Vec<Block> =
            (0..=4).filter_map(|h| shared.block(BlockId::Height(h)).ok().flatten().map(|(_, b)| b)).collect();
        anyhow::ensure!(blocks.len() == 5, "devnet seed chain incomplete");
        let mut txs = vec![transfer(&keys, 0, b"fuzz")?, transfer(&keys, 1, &[])?];
        txs.extend(hybrid_seeds(&keys)?);
        let template = shared.template(keys.miner.address())?.template;

        let store = swanomaly_indexer::MemoryStore::default();
        for b in &blocks {
            store.append(&swanomaly_indexer::extract(&b.header.hash()?, b, Network::Devnet)?)?;
        }
        let api = swanomaly_public_api::Api::new(Arc::new(store), Arc::new(Offline), u32::MAX, u32::MAX);
        let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build()?;
        Ok(Harness { shared, runtime, api: swanomaly_public_api::router(api), blocks, txs, template, keys, dir })
    }

    /// ADR 0142: on a chain whose next block is on a table that has a model, a block built by a node that skipped the training step is
    /// refused. Advances the chain with honest blocks until the drawn table has a model. `Ok(true)` when the faulty block is refused.
    ///
    /// # Errors
    ///
    /// When no table with a model is drawn within sixty blocks, or a block cannot be built.
    pub fn refuses_a_skipped_training_step(&self) -> anyhow::Result<bool> {
        let with_model: Vec<u32> =
            swanomaly_node::train::default_training(0, |_| true).models.iter().map(|m| m.table_id).collect();
        let mut rng = StdRng::seed_from_u64(8);
        for i in 5..65u64 {
            let at = DEVNET_GENESIS_TIME + 120 * i;
            let drawn = self.shared.template(self.keys.miner.address())?.template.table_id;
            if with_model.contains(&drawn) {
                let block = mine_block_with_trainer(&self.shared, &self.keys, Arc::new(SkipsTraining), at)?;
                return Ok(self.shared.accept(block, false).is_err());
            }
            produce_block_at(&self.shared, &self.keys, &mut rng, at)?;
        }
        anyhow::bail!("no table with a model was drawn in sixty blocks")
    }
}

fn enc<T: BorshSerialize>(value: &T) -> Vec<u8> {
    borsh::to_vec(value).unwrap_or_default()
}

/// Decodes `data` as `T`; an accepted encoding must be canonical (re-encode to the same bytes),
/// or two byte strings would name the same object.
fn canonical<T: BorshDeserialize + BorshSerialize>(data: &[u8], what: &str) -> Option<T> {
    let value = T::try_from_slice(data).ok()?;
    match borsh::to_vec(&value) {
        Ok(again) if again == data => Some(value),
        Ok(_) => panic!("{what}: a non-canonical encoding was accepted"),
        Err(e) => panic!("{what}: decoded but does not re-encode: {e}"),
    }
}

fn outcome(accepted: bool) -> Outcome {
    if accepted { Outcome::Accepted } else { Outcome::Rejected }
}

fn cbor<T: serde::Serialize>(value: &T) -> Vec<u8> {
    cbor4ii::serde::to_vec(Vec::new(), value).unwrap_or_default()
}

/// Every target over one harness.
///
/// # Panics
///
/// The returned targets panic on a failure (that is how a target reports one); building them
/// does not panic.
#[allow(clippy::too_many_lines, reason = "one block per target")]
pub fn targets(h: &Arc<Harness>) -> Vec<Target> {
    let mut list = Vec::new();
    let blocks: Vec<Vec<u8>> = h.blocks.iter().map(enc).collect();

    list.push(Target {
        name: "template",
        seeds: vec![enc(&h.template)],
        run: Box::new(|d| outcome(canonical::<Template>(d, "template").is_some_and(|t| t.hash().is_ok()))),
    });

    // A share as it travels on the share topic and over `submit_share`: self-contained, so the node replays it alone (ADR 0139).
    let shares: Vec<Vec<u8>> = h
        .blocks
        .iter()
        .skip(1)
        .map(|b| {
            enc(&ShareLeaf {
                template: h.template.clone(),
                nonce: b.header.nonce,
                trace_digest: b.header.trace_digest,
                ticket: [7; 32],
            })
        })
        .collect();
    let hx = Arc::clone(h);
    list.push(Target {
        name: "share",
        seeds: shares,
        run: Box::new(move |d| {
            let Some(share) = canonical::<ShareLeaf>(d, "share") else { return Outcome::Rejected };
            let _ = share.template.hash();
            // The node path: round check, ticket, replay (all refusals, never a panic).
            let _ = hx.shared.submit_share(share);
            Outcome::Accepted
        }),
    });

    let hx = Arc::clone(h);
    list.push(Target {
        name: "transaction",
        seeds: h.txs.iter().map(enc).collect(),
        run: Box::new(move |d| {
            let Some(tx) = canonical::<SignedTransaction>(d, "transaction") else { return Outcome::Rejected };
            let _ = tx.tx.id();
            // Gossip and RPC path: stateless checks, signatures, mempool admission.
            let _ = hx.shared.send_transaction(tx);
            Outcome::Accepted
        }),
    });

    // A signature record on its own: the key tag, the signature tag and their lengths, then both halves
    // checked (the verifier must refuse a mismatch of schemes, never panic).
    list.push(Target {
        name: "key-signature",
        seeds: h.txs.iter().flat_map(|t| t.signatures.iter().map(enc)).collect(),
        run: Box::new(|d| {
            let Some(s) = canonical::<KeySignature>(d, "key signature") else { return Outcome::Rejected };
            let _ = auth::verify(&s.key, &[9; 32], &s.signature);
            Outcome::Accepted
        }),
    });

    let hx = Arc::clone(h);
    list.push(Target {
        name: "block",
        seeds: blocks.clone(),
        run: Box::new(move |d| {
            let Some(block) = canonical::<Block>(d, "block") else { return Outcome::Rejected };
            let _ = block.header.hash();
            // Full consensus validation against the devnet chain.
            let _ = hx.shared.accept(block, false);
            Outcome::Accepted
        }),
    });

    // The model state of a table (ADR 0142): what a block's training step writes and a snapshot carries. An accepted encoding must be
    // canonical, and what decodes must not break the model code that reads it.
    let models = swanomaly_node::train::default_training(0, |_| true).models;
    let mut state: Vec<Vec<u8>> = Vec::new();
    for m in &models {
        let record = ModelRecord {
            task_version: m.task_version,
            version: 3,
            dim: m.dim,
            hidden: m.hidden,
            params: m.params,
            weights: m.weights.clone(),
        };
        state.push(enc(&record));
        let frozen =
            FrozenScore { window: 1, first_version: 0, model_version: 3, score_num: 1 << 70, baseline_num: 9, n: 8 };
        state.push(enc(&HeldoutRecord {
            window: 2,
            first_version: 3,
            score_num: 5,
            baseline_num: 7,
            n: 8,
            frozen: Some(frozen),
        }));
    }
    state.push(enc(&TrainingParams { start_height: 720 }));
    list.push(Target {
        name: "model-state",
        seeds: state,
        run: Box::new(|d| {
            let mut accepted = false;
            if let Some(m) = canonical::<ModelRecord>(d, "model record") {
                accepted = true;
                let _ = swanomaly_node::train::model_hash(m.dim, m.hidden, &m.weights);
            }
            accepted |= canonical::<HeldoutRecord>(d, "heldout record").is_some();
            accepted |= canonical::<TrainingParams>(d, "training params").is_some();
            outcome(accepted)
        }),
    });

    let hx = Arc::clone(h);
    let mut gossip: Vec<Vec<u8>> = h.blocks.iter().map(encode_gossip).collect();
    gossip.extend(blocks.iter().map(|b| [&[0u8][..], b].concat()));
    list.push(Target {
        name: "gossip-block",
        seeds: gossip,
        run: Box::new(move |d| {
            let block = match decode_gossip(d) {
                Some(Gossip::Full(b)) => Some(b),
                Some(Gossip::Compact(c)) => {
                    let _ = c.header.hash();
                    c.rebuild(|s| hx.txs.iter().find(|t| short_id(t) == *s).cloned())
                }
                None => return Outcome::Rejected,
            };
            if let Some(b) = block {
                let _ = hx.shared.accept(b, true);
            }
            Outcome::Accepted
        }),
    });

    let mut addresses = Vec::new();
    for b in &h.blocks {
        for n in [Network::Mainnet, Network::Testnet, Network::Devnet] {
            addresses.push(b.header.miner.encode(n).unwrap_or_default().into_bytes());
        }
    }
    addresses.push(Address::protocol_account("treasury").encode(Network::Devnet).unwrap_or_default().into_bytes());
    list.push(Target {
        name: "address",
        seeds: addresses,
        run: Box::new(|d| {
            let Ok(s) = std::str::from_utf8(d) else { return Outcome::Rejected };
            let mut accepted = false;
            for n in [Network::Mainnet, Network::Testnet, Network::Devnet] {
                if let Ok(a) = Address::decode(s, n) {
                    accepted = true;
                    match a.encode(n) {
                        Ok(again) if again.eq_ignore_ascii_case(s) => {}
                        Ok(again) => panic!("address: {s:?} decodes but encodes as {again:?}"),
                        Err(e) => panic!("address: decoded but does not encode: {e}"),
                    }
                }
            }
            outcome(accepted)
        }),
    });

    let hx = Arc::clone(h);
    let hashes: Vec<[u8; 32]> = h.blocks.iter().filter_map(|b| b.header.hash().ok()).collect();
    list.push(Target {
        name: "sync-request",
        seeds: vec![
            cbor(&SyncRequest::Status),
            cbor(&SyncRequest::Blocks { from_height: 1, count: 3 }),
            cbor(&SyncRequest::Headers { from_height: 0, count: 5 }),
            cbor(&SyncRequest::BlocksByHash { hashes: hashes.clone() }),
            cbor(&SyncRequest::SnapshotList),
            cbor(&SyncRequest::SnapshotChunk { height: 0, index: 0 }),
        ],
        run: Box::new(move |d| {
            let Ok(request) = cbor4ii::serde::from_slice::<SyncRequest>(d) else { return Outcome::Rejected };
            let reply = hx.runtime.block_on(answer(&hx.shared, request));
            match reply {
                Some(SyncResponse::Blocks(b)) if b.len() > SYNC_MAX_BLOCKS as usize => {
                    panic!("sync: {} blocks in one response", b.len())
                }
                Some(SyncResponse::Headers(x)) if x.len() > SYNC_MAX_HEADERS as usize => {
                    panic!("sync: {} headers in one response", x.len())
                }
                _ => {}
            }
            Outcome::Accepted
        }),
    });

    let headers: Vec<Vec<u8>> = h.blocks.iter().map(|b| enc(&b.header)).collect();
    list.push(Target {
        name: "sync-response",
        seeds: vec![
            cbor(&SyncResponse::Status {
                genesis: hashes.first().copied().unwrap_or_default(),
                height: 4,
                tip: [1; 32],
                tip_work: [2; 32],
            }),
            cbor(&SyncResponse::Blocks(blocks.clone())),
            cbor(&SyncResponse::Headers(headers)),
            cbor(&SyncResponse::Snapshots(vec![SnapshotOffer {
                height: 4,
                block_hash: [2; 32],
                state_root: [3; 32],
                size: 10,
                chunk_hashes: vec![[4; 32]],
            }])),
            cbor(&SyncResponse::Chunk { height: 4, index: 0, data: vec![1, 2, 3] }),
        ],
        run: Box::new(|d| {
            let Ok(response) = cbor4ii::serde::from_slice::<SyncResponse>(d) else { return Outcome::Rejected };
            match response {
                SyncResponse::Blocks(list) => list.iter().for_each(|b| {
                    let _ = Block::try_from_slice(b);
                }),
                SyncResponse::Headers(list) => list.iter().for_each(|x| {
                    let _ = BlockHeader::try_from_slice(x).map(|hd| hd.hash());
                }),
                _ => {}
            }
            Outcome::Accepted
        }),
    });

    let hx = Arc::clone(h);
    let raw_tx = h.txs.first().map_or_else(String::new, |t| hex::encode(enc(t)));
    let tip = hashes.last().map_or_else(String::new, hex::encode);
    let address = h.template.miner.encode(Network::Devnet).unwrap_or_default();
    let rpc = |method: &str, params: serde_json::Value| {
        serde_json::json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params }).to_string().into_bytes()
    };
    list.push(Target {
        name: "rpc-json",
        seeds: vec![
            rpc("get_block", serde_json::json!({ "height": 2 })),
            rpc("get_block", serde_json::json!({ "hash": tip })),
            rpc("get_header", serde_json::json!({ "height": 1 })),
            rpc("get_account", serde_json::json!({ "address": address })),
            rpc("send_transaction", serde_json::json!({ "raw": raw_tx })),
            rpc("get_template", serde_json::json!({ "miner": address })),
            rpc("get_difficulty", serde_json::json!({})),
            rpc("get_draw", serde_json::json!({})),
            rpc("admin_pending_reorg", serde_json::json!({})),
            format!("[{},{}]", String::from_utf8_lossy(&rpc("get_draw", serde_json::json!({}))), "{}").into_bytes(),
        ],
        run: Box::new(move |d| {
            let reply = swanomaly_rpc::handle_body(&hx.shared, d, false);
            outcome(reply.is_some_and(|v| v.get("result").is_some()))
        }),
    });

    let hx = Arc::clone(h);
    let api_seeds = [
        "GET /v1/status".to_string(),
        "GET /v1/blocks?before=4&limit=2".to_string(),
        "GET /v1/blocks/2".to_string(),
        format!("GET /v1/blocks/{tip}"),
        format!("GET /v1/tx/{}", "ab".repeat(32)),
        format!("GET /v1/address/{address}"),
        format!("GET /v1/address/{address}/txs?before=3&limit=5"),
        "GET /v1/tables".to_string(),
        "GET /v1/openapi.json".to_string(),
        format!("POST /v1/tx\n{{\"raw\":\"{raw_tx}\"}}"),
        "POST /v1/graphql\n{\"query\":\"{ blocks(limit: 2) { height hash miner } }\"}".to_string(),
        "POST /v1/graphql\n{\"query\":\"query($h: Int!) { block(height: $h) { height } }\",\"variables\":{\"h\":1}}"
            .to_string(),
    ];
    list.push(Target {
        name: "public-api",
        seeds: api_seeds.iter().map(|s| s.as_bytes().to_vec()).collect(),
        run: Box::new(move |d| api_request(&hx, d)),
    });

    // The signature verifiers on raw keys and signatures (gate 4 of ADR 0144, finding S2).
    list.extend(crate::raw_sig::targets());
    list
}

/// `METHOD PATH[?QUERY]\nBODY` through the public API's router.
fn api_request(h: &Harness, d: &[u8]) -> Outcome {
    use tower::ServiceExt;
    let text = String::from_utf8_lossy(d);
    let (head, body) = text.split_once('\n').unwrap_or((&text, ""));
    let Some((method, path)) = head.split_once(' ') else { return Outcome::Rejected };
    let Ok(mut request) = axum::http::Request::builder()
        .method(method)
        .uri(path)
        .header("content-type", "application/json")
        .body(axum::body::Body::from(body.to_string()))
    else {
        return Outcome::Rejected;
    };
    request.extensions_mut().insert(axum::extract::ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 40_000))));
    let router = h.api.clone();
    let reply =
        h.runtime.block_on(async move { tokio::time::timeout(Duration::from_secs(10), router.oneshot(request)).await });
    match reply {
        Err(elapsed) => panic!("public API: {method} {path} hangs ({elapsed})"),
        Ok(Err(e)) => match e {},
        Ok(Ok(response)) => {
            let status = response.status();
            assert!(!status.is_server_error(), "public API: {method} {path} answers {status}");
            outcome(status.is_success())
        }
    }
}
