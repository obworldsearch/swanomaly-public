//! Dispatcher tests against a mock backend.

use std::net::{IpAddr, Ipv4Addr};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use swanomaly_primitives::block::{Block, BlockHeader};
use swanomaly_primitives::hash::Hash;
use swanomaly_primitives::state::{Account, TableState};
use swanomaly_primitives::transaction::SignedTransaction;
use swanomaly_primitives::{Address, Network};

use crate::server::RateLimiter;
use crate::{
    AccountInfo, Backend, BlockId, DifficultyInfo, DrawInfo, NetworkInfo, RpcError, TemplateInfo, TipEvent, codes,
    handle_body,
};

struct Mock;

impl Backend for Mock {
    fn chain_id(&self) -> u32 {
        3
    }
    fn block(&self, _: BlockId) -> Result<Option<(Hash, Block)>, RpcError> {
        Ok(None)
    }
    fn header(&self, _: BlockId) -> Result<Option<(Hash, BlockHeader)>, RpcError> {
        Ok(None)
    }
    fn account(&self, _: &Address) -> Result<AccountInfo, RpcError> {
        Ok(AccountInfo { account: Account { balance: 42, nonce: 7, ..Account::default() }, spendable: 40 })
    }
    fn send_transaction(&self, _: SignedTransaction) -> Result<Hash, RpcError> {
        Err(RpcError::rejected("fee below the minimum"))
    }
    fn template(&self, miner: Address) -> Result<TemplateInfo, RpcError> {
        Ok(TemplateInfo {
            template: swanomaly_primitives::block::Template {
                version: 1,
                chain_id: 3,
                height: 5,
                prev_hash: [2; 32],
                timestamp: 1_800_000_000,
                table_id: 1011,
                table_version: 1,
                difficulty_bits: 12 * 65_536,
                rarity_bits: 9 * 65_536,
                flags: 0,
                tx_root: [0; 32],
                share_root: [0; 32],
                state_root: [0; 32],
                miner,
            },
            transactions: Vec::new(),
            share_payouts: Vec::new(),
            hash_bits: 3 * 65_536,
        })
    }
    fn submit_block(&self, _: Block) -> Result<(Hash, String), RpcError> {
        Err(RpcError::internal("unused"))
    }
    fn registry(&self) -> Result<Vec<TableState>, RpcError> {
        Ok(Vec::new())
    }
    fn difficulty(&self) -> Result<DifficultyInfo, RpcError> {
        Ok(DifficultyInfo {
            height: 5,
            table_id: 1011,
            difficulty_bits: 12 * 65_536,
            rarity_bits: 9 * 65_536 + 4_096,
            calibration_extension_alert: false,
        })
    }
    fn draw(&self) -> Result<DrawInfo, RpcError> {
        Ok(DrawInfo { height: 5, table_id: 1011, total_weight: 21_570, active_tables: 227 })
    }
    fn network(&self) -> Result<NetworkInfo, RpcError> {
        Ok(NetworkInfo {
            chain_id: 3,
            genesis_hash: [1; 32],
            height: 4,
            tip: [2; 32],
            peers: 0,
            mempool_transactions: 0,
            mempool_bytes: 0,
        })
    }
    fn subscribe_tips(&self) -> tokio::sync::broadcast::Receiver<TipEvent> {
        tokio::sync::broadcast::channel(1).1
    }
    fn pending_reorg(&self) -> Result<Option<(Hash, u64)>, RpcError> {
        Ok(Some(([4; 32], 800)))
    }
    fn confirm_reorg(&self, tip: Hash) -> Result<(Hash, String), RpcError> {
        Ok((tip, "reorganised".into()))
    }
}

fn call(body: &Value) -> Option<Value> {
    handle_body(&Mock, body.to_string().as_bytes(), false)
}

#[test]
fn the_committee_and_bounty_methods_are_gone() {
    let r = call(&json!({"jsonrpc": "2.0", "id": 1, "method": "get_committee"})).unwrap();
    assert_eq!(r["error"]["code"], codes::METHOD_NOT_FOUND, "ADR 0139: there is no committee to ask about");
    let r = call(&json!({"jsonrpc": "2.0", "id": 2, "method": "get_bounties"})).unwrap();
    assert_eq!(r["error"]["code"], codes::METHOD_NOT_FOUND, "ADR 0143: the bounty feature is gone");
}

#[test]
fn methods_answer_with_results_and_errors() {
    let r = call(&json!({"jsonrpc": "2.0", "id": 1, "method": "get_network_info"})).unwrap();
    assert_eq!(r["result"]["network"], "dswnm");
    assert_eq!(r["result"]["height"], 4);

    let a = Address::from_ed25519_public_key(&[9; 32]).encode(Network::Devnet).unwrap();
    let r = call(&json!({"jsonrpc": "2.0", "id": 2, "method": "get_account", "params": {"address": a}})).unwrap();
    assert_eq!(r["result"]["balance"], 42);
    assert_eq!(r["result"]["spendable"], 40);

    let wrong_net = Address::from_ed25519_public_key(&[9; 32]).encode(Network::Mainnet).unwrap();
    let r =
        call(&json!({"jsonrpc": "2.0", "id": 3, "method": "get_account", "params": {"address": wrong_net}})).unwrap();
    assert_eq!(r["error"]["code"], codes::INVALID_PARAMS);

    let r = call(&json!({"jsonrpc": "2.0", "id": 4, "method": "get_block", "params": {"height": 99}})).unwrap();
    assert_eq!(r["error"]["code"], codes::NOT_FOUND);

    let r = call(&json!({"jsonrpc": "2.0", "id": 5, "method": "get_difficulty"})).unwrap();
    assert_eq!(r["result"]["hash_bits"], 3 * 65_536 - 4_096);
    assert_eq!(r["result"]["rarity_phrase"], "about 1 attempt in 2^9.0625 reaches this rarity");

    let r = call(&json!({"jsonrpc": "2.0", "id": 6, "method": "send_transaction", "params": {"raw": "zz"}})).unwrap();
    assert_eq!(r["error"]["code"], codes::INVALID_PARAMS);

    let r = call(&json!({"jsonrpc": "2.0", "id": 7, "method": "no_such_method"})).unwrap();
    assert_eq!(r["error"]["code"], codes::METHOD_NOT_FOUND);

    let r = call(&json!({"jsonrpc": "2.0", "id": 8, "method": "get_draw", "params": [1]})).unwrap();
    assert_eq!(r["error"]["code"], codes::INVALID_PARAMS, "positional parameters are not accepted");
}

#[test]
fn json_rpc_framing() {
    let r = handle_body(&Mock, b"{not json", false).unwrap();
    assert_eq!(r["error"]["code"], codes::PARSE_ERROR);
    let r = call(&json!({"id": 1, "method": "get_draw"})).unwrap();
    assert_eq!(r["error"]["code"], codes::INVALID_REQUEST, "missing jsonrpc 2.0");
    assert!(call(&json!({"jsonrpc": "2.0", "method": "get_draw"})).is_none(), "notifications get no reply");
    let r = call(&json!([
        {"jsonrpc": "2.0", "id": 1, "method": "get_draw"},
        {"jsonrpc": "2.0", "method": "get_draw"},
        {"jsonrpc": "2.0", "id": 2, "method": "get_table_registry"}
    ]))
    .unwrap();
    assert_eq!(r.as_array().unwrap().len(), 2);
    assert_eq!(call(&json!([])).unwrap()["error"]["code"], codes::INVALID_REQUEST);
}

#[test]
fn rate_limiter_refills() {
    let limiter = RateLimiter::new(3, 10);
    let ip = IpAddr::V4(Ipv4Addr::LOCALHOST);
    let t0 = Instant::now();
    assert!((0..3).all(|_| limiter.allow(ip, t0)));
    assert!(!limiter.allow(ip, t0));
    assert!(limiter.allow(ip, t0 + Duration::from_millis(100)), "10 per second refills one token in 100 ms");
    assert!(limiter.allow(IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1)), t0), "buckets are per IP");
}

#[test]
fn a_request_that_costs_many_tokens_takes_all_or_none() {
    let limiter = RateLimiter::new(120, 30);
    let ip = IpAddr::V4(Ipv4Addr::LOCALHOST);
    let t0 = Instant::now();
    assert!(limiter.allow_many(ip, 100, t0));
    assert!(!limiter.allow_many(ip, 25, t0), "20 tokens are left");
    assert!(limiter.allow_many(ip, 20, t0), "the refused request took nothing");
    // A proofs page of 25 blocks is affordable again within a second.
    assert!(limiter.allow_many(ip, 25, t0 + Duration::from_secs(1)));
}

#[test]
fn admin_methods_need_the_bearer_token() {
    let req = json!({"jsonrpc": "2.0", "id": 1, "method": "admin_pending_reorg"}).to_string();
    let r = handle_body(&Mock, req.as_bytes(), false).unwrap();
    assert_eq!(r["error"]["code"], codes::UNAUTHORISED);
    let r = handle_body(&Mock, req.as_bytes(), true).unwrap();
    assert_eq!(r["result"]["depth"], 800);
    let confirm =
        json!({"jsonrpc": "2.0", "id": 2, "method": "admin_confirm_reorg", "params": {"tip": hex::encode([4u8; 32])}});
    let r = handle_body(&Mock, confirm.to_string().as_bytes(), true).unwrap();
    assert_eq!(r["result"]["status"], "reorganised");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn grpc_serves_the_same_methods() {
    use crate::grpc::pb;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let routes = crate::grpc::routes(std::sync::Arc::new(Mock), Some("secret".into()));
    tokio::spawn(async move {
        tonic::transport::Server::builder()
            .add_routes(routes)
            .serve_with_incoming(tokio_stream::wrappers::TcpListenerStream::new(listener))
            .await
            .unwrap();
    });
    let url = format!("http://{addr}");
    let mut node = pb::node_client::NodeClient::connect(url.clone()).await.unwrap();
    let info = node.get_network_info(pb::Empty {}).await.unwrap().into_inner();
    assert_eq!((info.network.as_str(), info.height), ("dswnm", 4));
    let draw = node.get_draw(pb::Empty {}).await.unwrap().into_inner();
    assert_eq!(draw.active_tables, 227);
    let missing = node.get_block(pb::BlockRequest { selector: Some(pb::block_request::Selector::Height(9)) }).await;
    assert_eq!(missing.unwrap_err().code(), tonic::Code::NotFound);
    let bad = node.send_transaction(pb::RawRequest { raw: vec![1, 2, 3] }).await;
    assert_eq!(bad.unwrap_err().code(), tonic::Code::InvalidArgument);

    // Swanomaly Work Protocol: the stream opens with a template for the requested miner.
    let miner = Address::from_ed25519_public_key(&[5; 32]);
    let req = pb::TemplateRequest { miner: miner.encode(Network::Devnet).unwrap() };
    let mut work = node.subscribe_work(req).await.unwrap().into_inner();
    let first = tokio::time::timeout(Duration::from_secs(5), work.message()).await.unwrap().unwrap().unwrap();
    assert_eq!((first.height, first.table_id, first.hash_bits), (5, 1011, 3 * 65_536));
    let template: swanomaly_primitives::block::Template = borsh::from_slice(&first.template).unwrap();
    assert_eq!(template.miner, miner);
    assert_eq!(first.template_hash, template.hash().unwrap().to_vec());
    let bad = node.subscribe_work(pb::TemplateRequest { miner: "not-an-address".into() }).await;
    assert_eq!(bad.unwrap_err().code(), tonic::Code::InvalidArgument);

    let mut admin = pb::admin_client::AdminClient::connect(url).await.unwrap();
    assert_eq!(admin.pending_reorg(pb::Empty {}).await.unwrap_err().code(), tonic::Code::Unauthenticated);
    let mut req = tonic::Request::new(pb::Empty {});
    req.metadata_mut().insert("authorization", "Bearer secret".parse().unwrap());
    let pending = admin.pending_reorg(req).await.unwrap().into_inner();
    assert_eq!((pending.pending, pending.depth), (true, 800));
}

/// Posts `body` to the JSON-RPC server over a raw socket and returns the HTTP status code (0 if none was read).
async fn post_status(addr: std::net::SocketAddr, body: &[u8]) -> u16 {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
    let head = format!(
        "POST / HTTP/1.1\r\nHost: x\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    // The server may answer 413 and close before the whole body is sent: a write error is not a failure.
    let _ = stream.write_all(head.as_bytes()).await;
    let _ = stream.write_all(body).await;
    let mut response = Vec::new();
    let mut buf = [0u8; 4096];
    while !response.windows(4).any(|w| w == b"\r\n\r\n") {
        match stream.read(&mut buf).await {
            Ok(0) | Err(_) => break,
            Ok(n) => response.extend_from_slice(&buf[..n]),
        }
    }
    String::from_utf8_lossy(&response).split_whitespace().nth(1).and_then(|s| s.parse().ok()).unwrap_or(0)
}

/// Hardening item 9: the body limit is exact, and a legitimate maximum block (2,000,000 bytes, hex-encoded, in a
/// `submit_block` request) fits under it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn body_limit_is_exact_and_fits_a_maximum_block() {
    use crate::server::{RpcConfig, router};
    let config = RpcConfig::new("127.0.0.1:0".parse().unwrap());
    let listener = tokio::net::TcpListener::bind(config.listen).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let app = router(std::sync::Arc::new(Mock), &config);
    tokio::spawn(async move {
        axum::serve(listener, app.into_make_service_with_connect_info::<std::net::SocketAddr>()).await.unwrap();
    });

    // A JSON body of exactly `max_body` bytes (padded inside an unused field), then one byte more.
    let frame = br#"{"jsonrpc":"2.0","id":1,"method":"get_network_info","params":{},"pad":""}"#;
    let exact = |len: usize| {
        let mut body = frame[..frame.len() - 2].to_vec();
        body.extend(std::iter::repeat_n(b'a', len - frame.len()));
        body.extend_from_slice(b"\"}");
        assert_eq!(body.len(), len);
        body
    };
    assert_eq!(post_status(addr, &exact(config.max_body)).await, 200, "exactly the limit is accepted");
    assert_eq!(post_status(addr, &exact(config.max_body + 1)).await, 413, "one byte over is refused");

    // The largest block, as the request a miner would send.
    let hex_block = "00".repeat(swanomaly_primitives::params::MAX_BLOCK_SIZE);
    let request = format!(r#"{{"jsonrpc":"2.0","id":1,"method":"submit_block","params":{{"raw":"{hex_block}"}}}}"#);
    assert!(request.len() < config.max_body, "{} bytes against a limit of {}", request.len(), config.max_body);
    assert_eq!(
        post_status(addr, request.as_bytes()).await,
        200,
        "a maximum-size block request is not refused for size"
    );
}
