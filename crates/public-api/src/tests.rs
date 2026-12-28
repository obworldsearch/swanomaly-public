//! The public API over a real HTTP server: REST, broadcast, `OpenAPI`,
//! GraphQL limits, the rate limit and the WebSocket stream.

use std::time::Duration;

use futures::StreamExt;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

use swanomaly_indexer::MemoryStore;

use super::*;

struct FakeNode;

#[tonic::async_trait]
impl NodeApi for FakeNode {
    async fn supply(&self) -> Result<SupplyView, String> {
        Ok(SupplyView {
            max_supply: 2_000_000_000_000_000,
            total_supply: 1_088_718_407_798,
            circulating_supply: 5,
            ..SupplyView::default()
        })
    }
    async fn account(&self, address: &str) -> Result<AccountView, String> {
        if address.starts_with("dswnm1") {
            Ok(AccountView {
                address: address.into(),
                balance: 7,
                spendable: 5,
                nonce: 2,
                multisig: false,
                policy: None,
            })
        } else {
            Err("not an address of this network".into())
        }
    }
    async fn send(&self, raw: Vec<u8>) -> Result<String, String> {
        Ok(hex::encode(&raw[..4]))
    }
    async fn tables(&self) -> Result<Vec<TableView>, String> {
        Ok(vec![TableView {
            table_id: 1011,
            code: "ATM-11".into(),
            name: "Mid-latitude blocking".into(),
            family: "ATM".into(),
            version: 1,
            status: "active".into(),
            cost_class: "S".into(),
            weight: 100,
            sponsored_weight: 0,
            sigil: 1,
            activation_height: 0,
        }])
    }
    async fn sponsorships(&self) -> Result<Vec<crate::SponsorshipView>, String> {
        let one = |id: &str, table_id: u32, start: u64| crate::SponsorshipView {
            id: id.into(),
            table_id,
            weight: 5,
            start_height: start,
            end_height: start + 720,
            pool_remaining: 1_000,
        };
        Ok(vec![one("aa", 1011, 10), one("bb", 1003, 20)])
    }
    async fn network(&self) -> Result<NodeNetwork, String> {
        Ok(NodeNetwork { chain_id: 3, network: "dswnm".into(), peers: 2, mempool_transactions: 1, protocol_version: 1 })
    }
    async fn model_weights(&self, table_id: u32, height: Option<u64>) -> Result<Option<AiWeightsView>, String> {
        Ok((table_id == 8010).then(|| AiWeightsView {
            table_id,
            height: height.unwrap_or(42),
            block_hash: "cd".repeat(32),
            version: 42,
            dim: 2,
            hidden: 0,
            weights: vec![-5, 0, 65_536],
            model_hash: "ab".repeat(32),
            training_only: true,
        }))
    }
    async fn models(&self) -> Result<AiView, String> {
        let window = AiWindow {
            window: 0,
            first_version: 1,
            model_version: 0,
            scored_runs: 4,
            brier: Some("0.081000".into()),
            baseline_brier: Some("0.090000".into()),
            skill: Some("0.100000".into()),
        };
        Ok(AiView {
            height: 42,
            training_start_height: 0,
            window_blocks: 0,
            first_scored_height: 0,
            models: vec![AiModelView {
                table_id: 1011,
                code: String::new(),
                version: 7,
                training_only: false,
                task_version: 1,
                k: 32,
                h: 8,
                model_hash: "ab".repeat(32),
                open_window: Some(window),
                last_frozen: None,
            }],
        })
    }
}

fn indexed(height: u64, prev: &str) -> Indexed {
    let hash = format!("{height:064x}");
    let sponsor = TxRow {
        id: format!("b{height}"),
        height,
        position: 1,
        sender: "dswnm1pool".into(),
        nonce: height,
        fee: 10,
        kind: "sponsor_table".into(),
        recipient: Some("dswnm1miner".into()),
        amount: Some(500_000_000),
        table_id: Some(1011),
        memo: None,
        duration_blocks: Some(720),
    };
    let transfer = TxRow { id: format!("t{height}"), kind: "transfer".into(), position: 0, ..sponsor.clone() };
    Indexed {
        block: BlockRow {
            height,
            hash,
            prev_hash: prev.into(),
            timestamp: 1_800_000_000 + height,
            table_id: 1011,
            table_version: 1,
            difficulty_bits: 16 * BIT_UNIT + BIT_UNIT / 4,
            rarity_bits: 8 * BIT_UNIT,
            miner: "dswnm1miner".into(),
            trace_digest: "d".repeat(64),
            nonce: "n".repeat(64),
            tx_count: 2,
            share_count: 1,
        },
        txs: vec![transfer, sponsor],
        shares: vec![ShareRow { height, position: 0, miner: "dswnm1sharer".into(), commitment: "c".repeat(64) }],
    }
}

fn store(n: u64) -> Arc<dyn Store> {
    let s = MemoryStore::default();
    let mut prev = "0".repeat(64);
    for h in 0..n {
        let x = indexed(h, &prev);
        prev.clone_from(&x.block.hash);
        s.append(&x).unwrap();
    }
    Arc::new(s)
}

async fn serve(api: Arc<Api>) -> SocketAddr {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, router(api).into_make_service_with_connect_info::<SocketAddr>()).await.unwrap();
    });
    addr
}

/// A minimal HTTP/1.1 client: (status, body).
async fn http(addr: SocketAddr, method: &str, path: &str, body: &str) -> (u16, String) {
    http_with(addr, method, path, body, &[]).await
}

/// [`http`] with extra request headers.
async fn http_with(addr: SocketAddr, method: &str, path: &str, body: &str, headers: &[(&str, &str)]) -> (u16, String) {
    let mut s = tokio::net::TcpStream::connect(addr).await.unwrap();
    let extra = headers.iter().map(|(k, v)| format!("{k}: {v}\r\n")).collect::<Vec<_>>().concat();
    let req = format!(
        "{method} {path} HTTP/1.1\r\nHost: x\r\n{extra}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    s.write_all(req.as_bytes()).await.unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).await.unwrap();
    let status = out[9..12].parse().unwrap();
    let body = out.split_once("\r\n\r\n").map_or_else(String::new, |(_, b)| b.to_string());
    // Chunked bodies: keep the JSON part.
    let body = body
        .find(['{', '['])
        .map_or(body.clone(), |i| body[i..=body.rfind(['}', ']']).unwrap_or(body.len() - 1)].to_string());
    (status, body)
}

fn json(s: &str) -> serde_json::Value {
    serde_json::from_str(s).unwrap_or_else(|e| panic!("{e}: {s}"))
}

/// A node that serves empty blocks and counts how often it is read.
#[derive(Default)]
struct ProofNode {
    blocks: std::sync::Mutex<std::collections::BTreeMap<u64, Vec<u8>>>,
    reads: std::sync::atomic::AtomicU32,
    refuse_next: std::sync::atomic::AtomicBool,
}

#[tonic::async_trait]
impl NodeApi for ProofNode {
    async fn account(&self, address: &str) -> Result<AccountView, String> {
        FakeNode.account(address).await
    }
    async fn send(&self, raw: Vec<u8>) -> Result<String, String> {
        FakeNode.send(raw).await
    }
    async fn tables(&self) -> Result<Vec<TableView>, String> {
        FakeNode.tables().await
    }
    async fn network(&self) -> Result<NodeNetwork, String> {
        FakeNode.network().await
    }
    async fn raw_block(&self, height: u64) -> Result<Vec<u8>, String> {
        use std::sync::atomic::Ordering;
        if self.refuse_next.swap(false, Ordering::SeqCst) {
            return Err("rate limited".into());
        }
        self.reads.fetch_add(1, Ordering::SeqCst);
        tokio::time::sleep(Duration::from_millis(2)).await;
        self.blocks.lock().unwrap().get(&height).cloned().ok_or_else(|| "not found".into())
    }
}

/// A block with nothing in it but its height and a timestamp: its hash and its encoding.
fn empty_block(height: u64, timestamp: u64) -> (String, Vec<u8>) {
    use swanomaly_primitives::block::{Block, BlockBody, BlockHeader};
    let block = Block {
        header: BlockHeader {
            version: 1,
            chain_id: 3,
            height,
            prev_hash: [1; 32],
            timestamp,
            table_id: 1011,
            table_version: 1,
            difficulty_bits: 16 * BIT_UNIT,
            rarity_bits: 8 * BIT_UNIT,
            flags: 0,
            tx_root: [0; 32],
            share_root: [0; 32],
            state_root: [0; 32],
            miner: swanomaly_primitives::Address([9; 21]),
            trace_digest: [0; 32],
            nonce: [0; 32],
        },
        body: BlockBody { transactions: Vec::new(), share_payouts: Vec::new() },
    };
    (hex::encode(block.header.hash().unwrap()), swanomaly_primitives::hash::encode(&block).unwrap())
}

/// An indexed chain of `n` such blocks and the node that holds them.
fn proof_chain(n: u64) -> (Arc<MemoryStore>, Arc<ProofNode>) {
    let (store, node) = (Arc::new(MemoryStore::default()), Arc::new(ProofNode::default()));
    let mut prev = "0".repeat(64);
    for height in 0..n {
        let (hash, raw) = empty_block(height, 1_800_000_000 + height);
        let mut x = indexed(height, &prev);
        x.block.hash.clone_from(&hash);
        prev = hash;
        store.append(&x).unwrap();
        node.blocks.lock().unwrap().insert(height, raw);
    }
    (store, node)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn several_visitors_verifying_the_chain_read_each_block_from_the_node_once() {
    use std::sync::atomic::Ordering;
    let (store, node) = proof_chain(75);
    let addr = serve(Api::new(store, Arc::clone(&node) as Arc<dyn NodeApi>, 1_000, 1_000)).await;
    let visitors: Vec<_> = (0..8)
        .map(|_| {
            tokio::spawn(async move {
                for from in [0, 25, 50] {
                    let (code, body) = http(addr, "GET", &format!("/v1/proofs?from={from}&limit=25"), "").await;
                    assert_eq!(code, 200, "{body}");
                    let list = json(&body);
                    assert_eq!(list.as_array().unwrap().len(), 25);
                    assert_eq!(list[0]["height"].as_u64(), Some(from));
                }
            })
        })
        .collect();
    for v in visitors {
        v.await.unwrap();
    }
    assert_eq!(node.reads.load(Ordering::SeqCst), 75, "600 proofs served");
}

#[tokio::test]
async fn a_node_refusal_is_a_retry_and_a_replaced_block_is_read_again() {
    use std::sync::atomic::Ordering;
    let (store, node) = proof_chain(3);
    let api = Api::new(Arc::clone(&store) as Arc<dyn Store>, Arc::clone(&node) as Arc<dyn NodeApi>, 100, 100);
    let addr = serve(api).await;
    node.refuse_next.store(true, Ordering::SeqCst);
    assert_eq!(http(addr, "GET", "/v1/proofs?from=2", "").await.0, 429);
    let (code, body) = http(addr, "GET", "/v1/proofs?from=2", "").await;
    assert_eq!(code, 200);
    let first = json(&body)[0]["hash"].as_str().unwrap().to_string();
    assert_eq!(http(addr, "GET", "/v1/proofs?from=2", "").await.0, 200);
    assert_eq!(node.reads.load(Ordering::SeqCst), 1);
    // A reorganisation replaces block 2: the node has it first, then the indexer.
    let (second, raw) = empty_block(2, 1_900_000_000);
    node.blocks.lock().unwrap().insert(2, raw);
    // Until the indexer follows, the visitor gets the block of the chain the API shows.
    let (_, body) = http(addr, "GET", "/v1/proofs?from=2", "").await;
    assert_eq!(json(&body)[0]["hash"].as_str(), Some(first.as_str()));
    let parent = store.hash_at(1).unwrap().unwrap();
    store.rollback_to(1).unwrap();
    let mut x = indexed(2, &parent);
    x.block.hash.clone_from(&second);
    store.append(&x).unwrap();
    let (_, body) = http(addr, "GET", "/v1/proofs?from=2", "").await;
    assert_eq!(json(&body)[0]["hash"].as_str(), Some(second.as_str()));
    assert_eq!(node.reads.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn rest_serves_public_chain_data() {
    let addr = serve(Api::new(store(5), Arc::new(FakeNode), 1_000, 1_000)).await;
    let (code, body) = http(addr, "GET", "/v1/status", "").await;
    assert_eq!((code, json(&body)["height"].as_u64()), (200, Some(4)));
    let (_, body) = http(addr, "GET", "/v1/blocks?limit=2", "").await;
    let list = json(&body);
    assert_eq!(list.as_array().unwrap().iter().map(|b| b["height"].as_u64().unwrap()).collect::<Vec<_>>(), vec![4, 3]);
    assert_eq!(list[0]["rarity_bits"], "8.00");
    assert_eq!(list[0]["difficulty_bits"], "16.25");
    assert_eq!(list[1]["confirmations"], 2);
    let (_, by_height) = http(addr, "GET", "/v1/blocks/2", "").await;
    let (_, by_hash) = http(addr, "GET", &format!("/v1/blocks/{:064x}", 2), "").await;
    assert_eq!(json(&by_height), json(&by_hash));
    assert_eq!(json(&by_height)["shares"][0]["miner"], "dswnm1sharer");
    assert_eq!(http(addr, "GET", "/v1/blocks/99", "").await.0, 404);
    assert_eq!(http(addr, "GET", "/v1/blocks/zz", "").await.0, 400);
    let (_, t) = http(addr, "GET", "/v1/tx/b3", "").await;
    let t = json(&t);
    assert_eq!((t["kind"].as_str(), t["amount"].as_u64()), (Some("sponsor_table"), Some(500_000_000)));
    // A removed listing is gone.
    assert_eq!(http(addr, "GET", "/v1/discoveries", "").await.0, 404);
    let (_, txs) = http(addr, "GET", "/v1/address/dswnm1miner/txs?limit=3", "").await;
    assert_eq!(json(&txs).as_array().unwrap().len(), 3);
    let (code, tables) = http(addr, "GET", "/v1/tables", "").await;
    assert_eq!((code, json(&tables)[0]["code"].as_str()), (200, Some("ATM-11")));
    assert!(!tables.contains("cal"), "no calibration field is public");
    let (code, acct) = http(addr, "GET", "/v1/address/dswnm1miner", "").await;
    assert_eq!((code, json(&acct)["spendable"].as_u64()), (200, Some(5)));
    assert_eq!(http(addr, "GET", "/v1/address/nonsense", "").await.0, 400);
}

#[tokio::test]
async fn every_address_is_listed_with_its_balance_page_by_page() {
    let addr = serve(Api::new(store(5), Arc::new(FakeNode), 1_000, 1_000)).await;
    let (code, body) = http(addr, "GET", "/v1/addresses", "").await;
    let r = json(&body);
    assert_eq!((code, r["height"].as_u64(), r["complete"].as_bool()), (200, Some(4), Some(true)));
    assert_eq!((r["total"].as_u64(), r["offset"].as_u64()), (Some(3), Some(0)));
    let all = r["addresses"].as_array().unwrap().clone();
    let mut names: Vec<&str> = all.iter().map(|a| a["address"].as_str().unwrap()).collect();
    names.sort_unstable();
    assert_eq!(names, ["dswnm1miner", "dswnm1pool", "dswnm1sharer"]);
    assert!(all.iter().all(|a| a["balance"] == 7 && a["spendable"] == 5 && a["first_height"] == 0));
    let miner = all.iter().find(|a| a["address"] == "dswnm1miner").unwrap();
    assert_eq!(miner["roles"], serde_json::json!(["miner", "recipient"]));
    // Two pages hold the same addresses in the same order; past the end the page is empty.
    let (_, first) = http(addr, "GET", "/v1/addresses?limit=2", "").await;
    let (_, second) = http(addr, "GET", "/v1/addresses?limit=2&offset=2", "").await;
    let mut paged = json(&first)["addresses"].as_array().unwrap().clone();
    paged.extend(json(&second)["addresses"].as_array().unwrap().clone());
    assert_eq!(paged, all);
    let (code, body) = http(addr, "GET", "/v1/addresses?offset=9", "").await;
    assert_eq!((code, json(&body)["addresses"].as_array().map(Vec::len)), (200, Some(0)));
    assert_eq!(http(addr, "GET", "/v1/addresses?offset=-1", "").await.0, 400);
}

#[tokio::test]
async fn a_supply_figure_alone_is_plain_text_in_swnm() {
    let addr = serve(Api::new(store(5), Arc::new(FakeNode), 1_000, 1_000)).await;
    let (_, body) = http(addr, "GET", "/v1/supply", "").await;
    let all = json(&body);
    for (figure, field) in [("circulating", "circulating_supply"), ("total", "total_supply"), ("max", "max_supply")] {
        let (code, text) = http(addr, "GET", &format!("/v1/supply/{figure}"), "").await;
        let cygnets = all[field].as_u64().unwrap();
        assert_eq!((code, text), (200, format!("{}.{:08}", cygnets / 100_000_000, cygnets % 100_000_000)));
    }
    assert_eq!(http(addr, "GET", "/v1/supply/price", "").await.0, 404);
}

#[tokio::test]
async fn rewards_and_network() {
    use swanomaly_primitives::Network;
    let chain = Network::Devnet.chain_id();
    let addr = serve(Api::new(store(5), Arc::new(FakeNode), 1_000, 1_000)).await;
    // Blocks won: every block of the fake chain pays "dswnm1miner"; each holds 20 cygnets of fees.
    let (code, body) = http(addr, "GET", "/v1/address/dswnm1miner/rewards?limit=3", "").await;
    let r = json(&body);
    assert_eq!(code, 200);
    let heights: Vec<u64> = r["blocks"].as_array().unwrap().iter().map(|b| b["height"].as_u64().unwrap()).collect();
    assert_eq!(heights, vec![4, 3, 2]);
    assert_eq!(r["blocks"][0]["fees"], 20);
    assert_eq!(r["blocks"][0]["reward"].as_u64(), Some(winner_reward(chain, 4, 20)));
    // Devnet pays the full subsidy from block 1: 30% of 90% of 10 SWNM plus half the fees, for life
    // (ADR 0128: the Development Fund is 10% before and after block 131,401).
    assert_eq!(winner_reward(chain, 4, 20), 270_000_000 + 10);
    assert_eq!(winner_reward(chain, 131_401, 20), 270_000_000 + 10);
    assert_eq!(r["shares"].as_array().map(Vec::len), Some(0), "the winner holds no share here");
    let (_, body) = http(addr, "GET", "/v1/address/dswnm1sharer/rewards?before=4", "").await;
    let r = json(&body);
    assert_eq!(r["blocks"].as_array().map(Vec::len), Some(0));
    assert_eq!(r["shares"][0]["height"], 3);
    assert_eq!((r["shares"][0]["shares"].as_u64(), r["shares"][0]["paid"].as_u64()), (Some(1), Some(1)));
    // A listed share is worth pool / SHARE_POOL_SLOTS and its miner gets half (ADR 0177); the rest of the pool is carried. Block 2
    // lists a share of block 1's share part. Block 3 pays from block 2's part, plus what block 2 left unpaid, plus the first release of
    // block 1's sponsorship (250,000,000 over 720 blocks: 347,223).
    // What the miner of a listed share gets from a pool: its value less the builder's part.
    let sharer = |pool: u64| {
        let v = pool / swanomaly_primitives::params::SHARE_POOL_SLOTS;
        v - v * swanomaly_primitives::params::SHARE_PRODUCER_BPS / 10_000
    };
    let first = 900_000_000 * swanomaly_primitives::params::ROUND_POOL_BPS_OF_M / 10_000;
    let second = first - first / swanomaly_primitives::params::SHARE_POOL_SLOTS + first + 347_223;
    assert_eq!(r["shares"][1]["per_share"].as_u64(), Some(sharer(first)));
    assert_eq!(r["shares"][0]["per_share"].as_u64(), Some(sharer(second)));
    assert_eq!(r["shares"][0]["amount"].as_u64(), Some(sharer(second)));
    assert_eq!(per_share_reward(0, 1), 0, "an empty pool pays nothing");
    // The builder's part of the listed share of blocks 2 and 3 is what their miner does not get.
    for (height, pool) in [(2, first), (3, second)] {
        let (_, body) = http(addr, "GET", &format!("/v1/blocks/{height}"), "").await;
        let v = pool / swanomaly_primitives::params::SHARE_POOL_SLOTS;
        assert_eq!(json(&body)["listing_reward"].as_u64(), Some(v - sharer(pool)), "block {height}: {body}");
        // The rewards of the address that built the block state the same amount.
        let (_, body) = http(addr, "GET", "/v1/address/dswnm1miner/rewards", "").await;
        let r = json(&body);
        let mine = r["blocks"].as_array().unwrap().iter().find(|b| b["height"] == height).unwrap();
        assert_eq!(mine["listing_reward"].as_u64(), Some(v - sharer(pool)));
    }

    let (code, body) = http(addr, "GET", "/v1/network", "").await;
    let n = json(&body);
    assert_eq!((code, n["height"].as_u64(), n["window_blocks"].as_u64()), (200, Some(4), Some(5)));
    assert_eq!((n["window_seconds"].as_u64(), n["mean_block_time_ms"].as_u64()), (Some(4), Some(1_000)));
    assert_eq!(n["window_shares"].as_u64(), Some(5));
    assert_eq!(n["difficulty_bits"], "16.25");
    assert_eq!(n["node"]["peers"], 2);
    // At least the miner and the share holder of the indexed blocks have been seen.
    assert!(n["addresses_seen"].as_u64().unwrap() >= 2, "wallets seen: {}", n["addresses_seen"]);
    assert_eq!(n["series"].as_array().unwrap().len(), 5);

    let (code, _) = http(addr, "GET", "/v1/committee", "").await;
    assert_eq!(code, 404, "there is no committee");
    assert_eq!(http(addr, "GET", "/v1/bounties", "").await.0, 404, "ADR 0143: no bounty endpoint");
}

#[tokio::test]
async fn broadcast_accepts_only_signed_transactions() {
    use swanomaly_primitives::transaction::{KeySignature, SignedTransaction, Transaction, TxKind};
    let addr = serve(Api::new(store(1), Arc::new(FakeNode), 1_000, 1_000)).await;
    assert_eq!(http(addr, "POST", "/v1/tx", r#"{"raw":"zz"}"#).await.0, 400);
    assert_eq!(http(addr, "POST", "/v1/tx", r#"{"raw":"0011"}"#).await.0, 400);
    let a = swanomaly_primitives::Address::from_ed25519_public_key(&[1; 32]);
    let stx = SignedTransaction {
        tx: Transaction {
            chain_id: 3,
            sender: a,
            nonce: 0,
            fee: 1,
            kind: TxKind::Transfer { to: a, amount: 1, memo: vec![] },
        },
        signatures: vec![KeySignature::ed25519(0, [1; 32], [0; 64])],
    };
    let raw = hex::encode(borsh::to_vec(&stx).unwrap());
    let (code, body) = http(addr, "POST", "/v1/tx", &format!(r#"{{"raw":"{raw}"}}"#)).await;
    assert_eq!((code, json(&body)["id"].as_str().unwrap()), (200, &raw[..8]));
    let huge = format!(r#"{{"raw":"{}"}}"#, "00".repeat(MAX_TX_BYTES));
    assert_eq!(http(addr, "POST", "/v1/tx", &huge).await.0, 413);
    // A body holding the 16 hybrid signers of a multisig (about 90 KB of transaction, 180 KB of hex) is
    // not refused for its size: the limit leaves room for ADR 0134 (it fails later, as bytes that are not a transaction).
    let sixteen = format!(r#"{{"raw":"{}"}}"#, "00".repeat(100_000));
    assert_ne!(http(addr, "POST", "/v1/tx", &sixteen).await.0, 413);
}

#[tokio::test]
async fn the_ai_route_names_the_tables_and_states_the_score_windows() {
    let addr = serve(Api::new(store(3), Arc::new(FakeNode), 1_000, 1_000)).await;
    let (code, body) = http(addr, "GET", "/v1/ai", "").await;
    assert_eq!(code, 200);
    let v = json(&body);
    assert_eq!(v["window_blocks"], 720);
    // Nothing is scored before block 720, whatever the training start.
    assert_eq!(v["first_scored_height"], 720);
    let m = &v["models"][0];
    assert_eq!(m["code"], "ATM-11");
    assert_eq!(m["version"], 7);
    assert_eq!(m["open_window"]["skill"], "0.100000");
    assert!(m["last_frozen"].is_null());
}

#[tokio::test]
async fn the_weights_route_serves_a_model_at_a_height_and_404_where_there_is_none() {
    let addr = serve(Api::new(store(3), Arc::new(FakeNode), 1_000, 1_000)).await;
    let (code, body) = http(addr, "GET", "/v1/ai/8010/weights?height=17", "").await;
    assert_eq!(code, 200);
    let v = json(&body);
    assert_eq!((v["height"].as_u64(), v["training_only"].as_bool()), (Some(17), Some(true)));
    assert_eq!(v["weights"], serde_json::json!([-5, 0, 65_536]));
    assert_eq!(http(addr, "GET", "/v1/ai/1003/weights", "").await.0, 404);
    assert_eq!(http(addr, "GET", "/v1/ai/abc/weights", "").await.0, 400);
}

#[tokio::test]
async fn every_refusal_has_the_same_json_shape() {
    let addr = serve(Api::new(store(1), Arc::new(FakeNode), 1_000, 1_000)).await;
    for (method, path, body, status) in [
        ("GET", "/v1/blocks?limit=abc", "", 400),
        ("GET", "/v1/ai/abc/weights", "", 400),
        ("GET", "/v1/proofs", "", 400),
        ("GET", "/v1/nothing", "", 404),
        ("POST", "/v1/tx", "{}", 422),
        ("POST", "/v1/tx", "not json", 400),
        ("POST", "/v1/status", "", 405),
    ] {
        let (code, out) = http(addr, method, path, body).await;
        assert_eq!(code, status, "{method} {path}: {out}");
        assert!(json(&out)["error"].as_str().is_some_and(|m| !m.is_empty()), "{method} {path}: {out}");
    }
}

#[test]
fn six_digit_decimals() {
    assert_eq!(micro_decimal(0), "0.000000");
    assert_eq!(micro_decimal(1_500), "0.001500");
    assert_eq!(micro_decimal(-1_500_000), "-1.500000");
}

#[tokio::test]
async fn openapi_documents_every_route_and_graphql_is_bounded() {
    let doc = json(OPENAPI);
    assert_eq!(doc["openapi"], "3.1.0");
    for (method, path) in ROUTES {
        assert!(doc["paths"][path][method].is_object(), "{method} {path} undocumented");
    }
    assert_eq!(
        doc["paths"].as_object().unwrap().len(),
        ROUTES.iter().map(|(_, p)| p).collect::<std::collections::BTreeSet<_>>().len()
    );
    let addr = serve(Api::new(store(3), Arc::new(FakeNode), 1_000, 1_000)).await;
    let (_, body) = http(addr, "GET", "/v1/openapi.json", "").await;
    assert_eq!(json(&body), doc);
    let q = r#"{"query":"{ blocks(limit: 2) { height rarityBits } transaction(id: \"b1\") { kind } }"}"#;
    let (_, body) = http(addr, "POST", "/v1/graphql", q).await;
    let r = json(&body);
    assert_eq!(r["data"]["blocks"][0]["height"], 2);
    assert_eq!(r["data"]["transaction"]["kind"], "sponsor_table");
    let deep = r#"{"query":"{ block(height: 1) { block { height } transactions { id } shares { miner } } __schema { types { fields { type { ofType { ofType { name } } } } } } }"}"#;
    let (_, body) = http(addr, "POST", "/v1/graphql", deep).await;
    assert!(json(&body)["errors"].is_array(), "depth limit");
    // No mutation exists.
    let (_, body) = http(addr, "POST", "/v1/graphql", r#"{"query":"mutation { x }"}"#).await;
    assert!(json(&body)["errors"].is_array());
}

#[tokio::test]
async fn the_rate_limit_answers_429() {
    // No refill: exactly three of the five pass, however slow the machine.
    let api = Api::new(store(1), Arc::new(FakeNode), 3, 0);
    let addr = serve(Arc::clone(&api)).await;
    let codes: Vec<u16> = futures::future::join_all((0..5).map(|_| http(addr, "GET", "/v1/status", "")))
        .await
        .iter()
        .map(|(c, _)| *c)
        .collect();
    assert_eq!(codes.iter().filter(|c| **c == 200).count(), 3);
    assert_eq!(codes.iter().filter(|c| **c == 429).count(), 2);
    // Metrics: route templates and status classes only, never a raw path (deploy/monitoring).
    let text = api.metrics_text();
    assert!(
        text.contains("swanomaly_api_requests_total{method=\"get\",route=\"/v1/status\",class=\"2xx\"} 3\n"),
        "{text}"
    );
    assert!(text.contains("swanomaly_api_rate_limited_total 2\n"), "{text}");
    assert!(text.contains("swanomaly_api_request_seconds_count 3\n"), "{text}");
}

#[tokio::test]
async fn the_stream_replays_from_a_height_then_goes_live() {
    let s = MemoryStore::default();
    let mut prev = "0".repeat(64);
    for h in 0..3 {
        let x = indexed(h, &prev);
        prev.clone_from(&x.block.hash);
        s.append(&x).unwrap();
    }
    let s = Arc::new(s);
    let api = Api::new(Arc::clone(&s) as Arc<dyn Store>, Arc::new(FakeNode), 1_000, 1_000);
    spawn_tip_watcher(Arc::clone(&api), Duration::from_millis(20));
    let addr = serve(api).await;
    let (mut ws, _) = tokio_tungstenite::connect_async(format!("ws://{addr}/v1/stream?from=1")).await.unwrap();
    let mut heights = Vec::new();
    for _ in 0..2 {
        let m = ws.next().await.unwrap().unwrap();
        heights.push(json(m.to_text().unwrap())["height"].as_u64().unwrap());
    }
    assert_eq!(heights, vec![1, 2]);
    tokio::time::sleep(Duration::from_millis(100)).await;
    s.append(&indexed(3, &prev)).unwrap();
    let m = tokio::time::timeout(Duration::from_secs(5), ws.next()).await.unwrap().unwrap().unwrap();
    assert_eq!(json(m.to_text().unwrap())["height"], 3);
}

#[test]
fn a_hybrid_account_policy_is_shown_without_the_large_key() {
    use swanomaly_primitives::transaction::{AuthKey, MultisigPolicy};
    let hybrid = AuthKey::Hybrid { ed25519: [7; 32], ml_dsa_65: Box::new([9; 1952]) };
    let view = PolicyView::of(&MultisigPolicy { threshold: 1, keys: vec![hybrid.clone()], required: vec![] });
    assert_eq!(view.needed, 1);
    assert_eq!(view.keys.len(), 1);
    assert_eq!(view.keys[0].scheme, "hybrid");
    assert_eq!(view.keys[0].ed25519, hex::encode([7; 32]));
    // the known hybrid address of this key (swanomaly-primitives address tests), version byte 0x01
    assert_eq!(view.keys[0].key_id, "01dcc19f3eb74d84b491dc77bc81aca2c49cd9d77f");
    let json = serde_json::to_string(&view).unwrap();
    assert!(json.len() < 400, "the 1,952-byte ML-DSA key is not repeated: {} bytes", json.len());
    let plain =
        PolicyView::of(&MultisigPolicy { threshold: 2, keys: vec![AuthKey::Ed25519([1; 32]); 3], required: vec![0] });
    assert_eq!((plain.needed, plain.required.clone(), plain.keys[1].scheme.as_str()), (2, vec![0], "ed25519"));
}

/// An API behind a proxy list whose buckets never refill: the tests count requests, whatever time the machine takes to make them.
fn behind(proxies: &[&str], burst: u32) -> Arc<Api> {
    let options = ApiOptions { trusted_proxies: TrustedProxies::parse(proxies).unwrap(), ..ApiOptions::default() };
    Api::with_options(store(1), Arc::new(FakeNode), burst, 0, options)
}

/// Statuses of `n` sequential requests that claim to come from `client` through the proxy.
async fn forwarded(addr: SocketAddr, client: &str, n: usize) -> Vec<u16> {
    let mut out = Vec::new();
    for _ in 0..n {
        out.push(http_with(addr, "GET", "/v1/status", "", &[("X-Forwarded-For", client)]).await.0);
    }
    out
}

#[tokio::test]
async fn behind_a_trusted_proxy_every_client_has_its_own_bucket() {
    // The test client connects from 127.0.0.1, which is the trusted proxy here (finding A-1).
    let addr = serve(behind(&["127.0.0.1"], 3)).await;
    let noisy = forwarded(addr, "203.0.113.1", 6).await;
    assert_eq!(noisy.iter().filter(|c| **c == 200).count(), 3, "{noisy:?}");
    assert_eq!(noisy.iter().filter(|c| **c == 429).count(), 3, "{noisy:?}");
    // An innocent client behind the same proxy is not affected by the noisy one.
    assert_eq!(forwarded(addr, "203.0.113.2", 3).await, vec![200, 200, 200]);
    assert_eq!(forwarded(addr, "2001:db8::2", 3).await, vec![200, 200, 200]);
}

#[tokio::test]
async fn an_untrusted_peer_cannot_pick_its_own_bucket_with_the_header() {
    // The proxy list does not hold the loopback address the test connects from: the header must be ignored.
    let addr = serve(behind(&["10.0.0.0/8"], 3)).await;
    let mut codes = Vec::new();
    for i in 0..6 {
        codes.extend(forwarded(addr, &format!("203.0.113.{i}"), 1).await);
    }
    assert_eq!(codes.iter().filter(|c| **c == 200).count(), 3, "spoofed headers gave fresh buckets: {codes:?}");
    // With no list at all (the default) the same holds.
    let addr = serve(Api::new(store(1), Arc::new(FakeNode), 3, 0)).await;
    let mut codes = Vec::new();
    for i in 0..6 {
        codes.extend(forwarded(addr, &format!("198.51.100.{i}"), 1).await);
    }
    assert_eq!(codes.iter().filter(|c| **c == 200).count(), 3, "{codes:?}");
}

#[tokio::test]
async fn a_trusted_proxy_cannot_be_fooled_by_a_forged_left_part() {
    let addr = serve(behind(&["127.0.0.1"], 3)).await;
    // The proxy appends the real address on the right; whatever the client put on the left is not the key.
    let mut codes = Vec::new();
    for i in 0..6 {
        codes.extend(forwarded(addr, &format!("192.0.2.{i}, 203.0.113.50"), 1).await);
    }
    assert_eq!(codes.iter().filter(|c| **c == 200).count(), 3, "{codes:?}");
    // A garbage header falls back to the peer, which is one shared bucket (the old behaviour), never a free pass.
    let addr = serve(behind(&["127.0.0.1"], 3)).await;
    let mut codes = Vec::new();
    for i in 0..6 {
        codes.extend(forwarded(addr, &format!("junk{i}"), 1).await);
    }
    assert_eq!(codes.iter().filter(|c| **c == 200).count(), 3, "{codes:?}");
}

fn streams(max_total: usize, max_per_ip: usize, ping_ms: u64, idle_ms: u64) -> Arc<Api> {
    let options = ApiOptions {
        streams: StreamLimits {
            max_total,
            max_per_ip,
            ping_every: Duration::from_millis(ping_ms),
            idle_timeout: Duration::from_millis(idle_ms),
        },
        ..ApiOptions::default()
    };
    Api::with_options(store(2), Arc::new(FakeNode), 10_000, 10_000, options)
}

#[tokio::test]
async fn the_stream_is_capped_per_address_and_in_total_and_the_slot_comes_back() {
    let api = streams(3, 2, 30_000, 90_000);
    let addr = serve(Arc::clone(&api)).await;
    let url = format!("ws://{addr}/v1/stream");
    let (first, _) = tokio_tungstenite::connect_async(&url).await.unwrap();
    let (_second, _) = tokio_tungstenite::connect_async(&url).await.unwrap();
    // The third from the same address is refused: 429, not an upgrade.
    let refused = tokio_tungstenite::connect_async(&url).await.unwrap_err();
    assert!(refused.to_string().contains("429"), "{refused}");
    assert_eq!(api.stream_cap.open(), 2);
    // Closing one gives its slot back.
    drop(first);
    let mut reopened = false;
    for _ in 0..50 {
        if tokio_tungstenite::connect_async(&url).await.is_ok() {
            reopened = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(reopened, "the slot of a closed stream is never freed");
}

#[tokio::test]
async fn the_total_stream_cap_answers_503() {
    // Behind a proxy, three different clients fill a total of two.
    let options = ApiOptions {
        trusted_proxies: TrustedProxies::parse(&["127.0.0.1"]).unwrap(),
        streams: StreamLimits { max_total: 2, max_per_ip: 2, ..StreamLimits::default() },
    };
    let api = Api::with_options(store(2), Arc::new(FakeNode), 10_000, 10_000, options);
    let addr = serve(api).await;
    let mut kept = Vec::new();
    for client in ["203.0.113.1", "203.0.113.2"] {
        let mut req = format!("ws://{addr}/v1/stream").into_client_request().unwrap();
        req.headers_mut().insert("x-forwarded-for", client.parse().unwrap());
        kept.push(tokio_tungstenite::connect_async(req).await.unwrap());
    }
    let mut req = format!("ws://{addr}/v1/stream").into_client_request().unwrap();
    req.headers_mut().insert("x-forwarded-for", "203.0.113.3".parse().unwrap());
    let refused = tokio_tungstenite::connect_async(req).await.unwrap_err();
    assert!(refused.to_string().contains("503"), "{refused}");
}

#[tokio::test]
async fn a_silent_stream_is_closed_and_a_live_one_is_kept() {
    let api = streams(10, 10, 50, 200);
    let addr = serve(Arc::clone(&api)).await;
    let url = format!("ws://{addr}/v1/stream");
    // One client that is never polled: it cannot answer pings, so it is silent.
    let (_dead, _) = tokio_tungstenite::connect_async(&url).await.unwrap();
    // One client that is polled: the library answers the pings by itself.
    let (mut live, _) = tokio_tungstenite::connect_async(&url).await.unwrap();
    // Reading answers the server's pings (the library queues a pong) and shows them to us: only pings may arrive on a quiet chain.
    let end = tokio::time::Instant::now() + Duration::from_millis(900);
    let mut pings = 0;
    loop {
        match tokio::time::timeout_at(end, live.next()).await {
            Err(_) => break,
            Ok(Some(Ok(tokio_tungstenite::tungstenite::Message::Ping(_)))) => pings += 1,
            Ok(other) => panic!("only pings were expected on a quiet chain: {other:?}"),
        }
    }
    assert!(pings >= 3, "the server pings every 50 ms in this test: {pings}");
    assert_eq!(api.stream_cap.open(), 1, "the silent stream is reaped, the live one stays");
}

#[tokio::test]
async fn heights_the_store_cannot_hold_are_client_errors_not_500() {
    let addr = serve(Api::new(store(3), Arc::new(FakeNode), 1_000, 1_000)).await;
    for path in [
        "/v1/blocks?before=9223372036854775808",
        "/v1/blocks?before=18446744073709551615",
        "/v1/address/dswnm1x/rewards?before=9223372036854775808",
    ] {
        assert_eq!(http(addr, "GET", path, "").await.0, 400, "{path}");
    }
    for path in ["/v1/blocks/9223372036854775808", "/v1/blocks/18446744073709551615"] {
        assert_eq!(http(addr, "GET", path, "").await.0, 404, "{path}");
    }
    assert_eq!(http(addr, "GET", "/v1/blocks?before=9223372036854775807", "").await.0, 200);
    let q = r#"{"query":"{ block(height: 9223372036854775808) { block { height } } }"}"#;
    let (_, body) = http(addr, "POST", "/v1/graphql", q).await;
    assert!(json(&body)["data"]["block"].is_null(), "{body}");
}

/// ADR 0169 option A: the running sponsorship campaigns are public chain data, and a table can be asked for alone.
#[tokio::test]
async fn running_sponsorships_are_served_and_filtered_by_table() {
    let addr = serve(Api::new(store(1), Arc::new(FakeNode), 1_000, 1_000)).await;
    let (code, all) = http(addr, "GET", "/v1/sponsorships", "").await;
    assert_eq!(code, 200);
    let all: serde_json::Value = serde_json::from_str(&all).unwrap();
    assert_eq!(all.as_array().unwrap().len(), 2);
    let (code, one) = http(addr, "GET", "/v1/sponsorships?table_id=1003", "").await;
    assert_eq!(code, 200);
    let one: serde_json::Value = serde_json::from_str(&one).unwrap();
    assert_eq!(one.as_array().unwrap().len(), 1);
    assert_eq!(one[0]["id"], "bb");
    assert_eq!(one[0]["end_height"], 740);
    assert_eq!(one[0]["pool_remaining"], 1_000);
    let (_, none) = http(addr, "GET", "/v1/sponsorships?table_id=7", "").await;
    assert_eq!(none.trim(), "[]");
}
