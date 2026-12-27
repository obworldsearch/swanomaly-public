//! Dispatcher tests against a mock backend.

use std::net::{IpAddr, Ipv4Addr};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use swanomaly_primitives::block::{Block, BlockHeader, ShareLeaf};
use swanomaly_primitives::hash::Hash;
use swanomaly_primitives::state::{Account, TableState};
use swanomaly_primitives::transaction::SignedTransaction;
use swanomaly_primitives::{Address, Network};

use crate::server::RateLimiter;
use crate::{
    AccountInfo, Backend, BlockId, DifficultyInfo, DrawInfo, NetworkInfo, RpcError, TemplateInfo, TipEvent, codes,
    handle_body, handle_body_from,
};

pub(crate) struct Mock;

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
    /// Puts the client it was told into the height, so that a test can read it from the reply.
    fn template_for(&self, miner: Address, client: Option<IpAddr>) -> Result<TemplateInfo, RpcError> {
        let mut info = self.template(miner)?;
        if let Some(IpAddr::V4(v4)) = client
            && !v4.is_loopback()
        {
            info.template.height = u64::from(u32::from(v4));
        }
        Ok(info)
    }
    fn submit_block(&self, _: Block) -> Result<(Hash, String), RpcError> {
        Err(RpcError::internal("unused"))
    }
    /// Answers with the client it was told, so that a test can read it from the reply.
    fn submit_share_from(&self, _: ShareLeaf, client: Option<IpAddr>) -> Result<(Hash, String), RpcError> {
        Ok(([0; 32], client.map_or_else(|| "none".into(), |ip| ip.to_string())))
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
fn a_share_is_handed_over_with_the_address_of_its_caller() {
    let miner = Address::from_ed25519_public_key(&[9; 32]);
    let leaf = ShareLeaf {
        template: Mock.template(miner).unwrap().template,
        nonce: [1; 32],
        trace_digest: [2; 32],
        ticket: [3; 32],
    };
    let raw = hex::encode(swanomaly_primitives::hash::encode(&leaf).unwrap());
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": "submit_share", "params": {"raw": raw}});
    let client = IpAddr::V4(Ipv4Addr::new(203, 0, 113, 7));
    let one = handle_body_from(&Mock, body.to_string().as_bytes(), false, Some(client)).unwrap();
    assert_eq!(one["result"]["status"], "203.0.113.7");
    let batch = json!([body]);
    let many = handle_body_from(&Mock, batch.to_string().as_bytes(), false, Some(client)).unwrap();
    assert_eq!(many[0]["result"]["status"], "203.0.113.7");
    assert_eq!(call(&body).unwrap()["result"]["status"], "none");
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

/// A flood of one client over 10 s of synthetic time: 200 at once and then 50 a second, whatever the gap between its calls. Counted in
/// whole milliseconds with the remainder dropped, a client calling more than once a millisecond was served 200 calls and then none.
#[test]
fn the_refill_does_not_depend_on_how_often_a_client_calls() {
    let ip = IpAddr::V4(Ipv4Addr::LOCALHOST);
    for gap_us in [100u64, 500, 999, 1_500, 1_900, 5_000] {
        let limiter = RateLimiter::new(200, 50);
        let t0 = Instant::now();
        let served = (0..=10_000_000 / gap_us)
            .map(|i| i * gap_us)
            .take_while(|at| *at < 10_000_000)
            .filter(|at| limiter.allow(ip, t0 + Duration::from_micros(*at)))
            .count();
        // The last call is just short of 10 s: 499 whole tokens came back after the burst.
        assert_eq!(served, 699, "one call every {gap_us} us");
    }
}

/// Two threads read the clock and then take the lock in the other order: the older time must not put the bucket back.
#[test]
fn a_time_older_than_the_last_one_earns_nothing_twice() {
    let limiter = RateLimiter::new(1, 10);
    let ip = IpAddr::V4(Ipv4Addr::LOCALHOST);
    let t0 = Instant::now();
    let later = t0 + Duration::from_millis(100);
    assert!(limiter.allow(ip, t0));
    assert!(limiter.allow(ip, later), "one token came back");
    assert!(!limiter.allow(ip, t0), "a late caller finds the bucket empty");
    assert!(!limiter.allow(ip, later), "and the same 100 ms is not paid again");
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
    let req = pb::TemplateRequest { miner: miner.encode(Network::Devnet).unwrap(), ..Default::default() };
    let mut work = node.subscribe_work(req).await.unwrap().into_inner();
    let first = tokio::time::timeout(Duration::from_secs(5), work.message()).await.unwrap().unwrap().unwrap();
    assert_eq!((first.height, first.table_id, first.hash_bits), (5, 1011, 3 * 65_536));
    let template: swanomaly_primitives::block::Template = borsh::from_slice(&first.template).unwrap();
    assert_eq!(template.miner, miner);
    assert_eq!(first.template_hash, template.hash().unwrap().to_vec());
    let bad = node.subscribe_work(pb::TemplateRequest { miner: "not-an-address".into(), ..Default::default() }).await;
    assert_eq!(bad.unwrap_err().code(), tonic::Code::InvalidArgument);

    let mut admin = pb::admin_client::AdminClient::connect(url).await.unwrap();
    assert_eq!(admin.pending_reorg(pb::Empty {}).await.unwrap_err().code(), tonic::Code::Unauthenticated);
    let mut req = tonic::Request::new(pb::Empty {});
    req.metadata_mut().insert("authorization", "Bearer secret".parse().unwrap());
    let pending = admin.pending_reorg(req).await.unwrap().into_inner();
    assert_eq!((pending.pending, pending.depth), (true, 800));
}

/// A gRPC node on these routes; the calls of a test come from the loopback address.
async fn grpc_on(
    routes: tonic::service::Routes,
) -> crate::grpc::pb::node_client::NodeClient<tonic::transport::Channel> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        tonic::transport::Server::builder()
            .add_routes(routes)
            .serve_with_incoming(tokio_stream::wrappers::TcpListenerStream::new(listener))
            .await
            .unwrap();
    });
    crate::grpc::pb::node_client::NodeClient::connect(format!("http://{addr}")).await.unwrap()
}

/// A gRPC node behind a proxy list whose buckets hold `burst` calls and never refill, so what a test sees depends on the calls it makes and
/// not on how long the machine takes to make them.
async fn grpc_behind(
    proxies: &[&str],
    burst: u32,
) -> crate::grpc::pb::node_client::NodeClient<tonic::transport::Channel> {
    let proxies = crate::proxy::TrustedProxies::parse(proxies).unwrap();
    let limiter = RateLimiter::new(burst, 0);
    grpc_on(crate::grpc::routes_limited(std::sync::Arc::new(Mock), None, proxies, limiter)).await
}

/// One `get_network_info` call claiming to come from `client`; true when it was not rate limited.
async fn grpc_call_as(
    node: &mut crate::grpc::pb::node_client::NodeClient<tonic::transport::Channel>,
    client: &str,
) -> bool {
    let mut req = tonic::Request::new(crate::grpc::pb::Empty {});
    req.metadata_mut().insert("x-forwarded-for", client.parse().unwrap());
    match node.get_network_info(req).await {
        Ok(_) => true,
        Err(e) => {
            assert_eq!(e.code(), tonic::Code::ResourceExhausted, "{e}");
            false
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn grpc_behind_a_trusted_proxy_limits_each_client_separately() {
    let mut node = grpc_behind(&["127.0.0.1"], 3).await;
    let mut served = Vec::new();
    for _ in 0..5 {
        served.push(grpc_call_as(&mut node, "203.0.113.1").await);
    }
    assert_eq!(served, [true, true, true, false, false], "the burst is spent by one client");
    assert!(grpc_call_as(&mut node, "203.0.113.2").await, "another client behind the proxy is not limited");
    assert!(
        !grpc_call_as(&mut node, "198.51.100.7, 203.0.113.1").await,
        "what the client wrote left of the proxy's entry is not its key"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn grpc_ignores_the_header_of_a_peer_that_is_not_a_trusted_proxy() {
    // The default (nobody trusted) and a list that does not hold the caller behave the same: one bucket per socket peer.
    for list in [&[][..], &["10.0.0.0/8"][..]] {
        let mut node = grpc_behind(list, 3).await;
        let mut served = Vec::new();
        for i in 0..8 {
            served.push(grpc_call_as(&mut node, &format!("203.0.113.{i}")).await);
        }
        assert_eq!(
            served,
            [true, true, true, false, false, false, false, false],
            "a spoofed address bought a fresh bucket ({list:?})"
        );
    }
}

/// A node shares its template builds by client: both gRPC calls that build one must tell it the client behind the proxy.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn grpc_tells_the_backend_which_client_asks_for_a_template() {
    let mut node = grpc_behind(&["127.0.0.1"], 3).await;
    let miner = Address::from_ed25519_public_key(&[1; 32]).encode(Network::Devnet).unwrap();
    let client = Ipv4Addr::new(203, 0, 113, 9);
    let request = || {
        let mut req =
            tonic::Request::new(crate::grpc::pb::TemplateRequest { miner: miner.clone(), ..Default::default() });
        req.metadata_mut().insert("x-forwarded-for", client.to_string().parse().unwrap());
        req
    };
    let expected = u64::from(u32::from(client));
    assert_eq!(node.get_template(request()).await.unwrap().into_inner().height, expected);
    let mut work = node.subscribe_work(request()).await.unwrap().into_inner();
    assert_eq!(work.message().await.unwrap().unwrap().height, expected);
}

/// The routes a node serves, on the real clock: a burst of 200 and then 50 a second. Both bounds hold on a machine of any speed.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn grpc_serves_the_burst_and_no_more_than_the_refill() {
    let mut node = grpc_on(crate::grpc::routes(std::sync::Arc::new(Mock), None)).await;
    let start = Instant::now();
    let mut served = 0u128;
    for _ in 0..600 {
        served += u128::from(grpc_call_as(&mut node, "203.0.113.1").await);
    }
    let most = 200 + start.elapsed().as_millis() * 50 / 1_000;
    assert!((200..=most.min(600)).contains(&served), "served {served}, at most {most}");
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

/// Opens a WebSocket by hand (no client library in the dependencies), returns the stream after the 101 answer.
async fn ws_open(addr: std::net::SocketAddr) -> tokio::net::TcpStream {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
    let head = "GET /ws HTTP/1.1\r\nHost: x\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n";
    stream.write_all(head.as_bytes()).await.unwrap();
    let mut response = Vec::new();
    let mut buf = [0u8; 1024];
    while !response.windows(4).any(|w| w == b"\r\n\r\n") {
        let n = stream.read(&mut buf).await.unwrap();
        assert_ne!(n, 0, "the server closed during the handshake");
        response.extend_from_slice(&buf[..n]);
    }
    assert!(
        String::from_utf8_lossy(&response).contains(" 101 "),
        "upgrade refused: {}",
        String::from_utf8_lossy(&response)
    );
    stream
}

/// One masked text frame (a client must mask; the key is zero so the payload is sent as it is).
fn ws_text_frame(payload: &[u8]) -> Vec<u8> {
    let mut frame = vec![0x81u8];
    if payload.len() < 126 {
        frame.push(0x80 | u8::try_from(payload.len()).unwrap());
    } else if payload.len() <= 65_535 {
        frame.push(0x80 | 0x7e);
        frame.extend_from_slice(&u16::try_from(payload.len()).unwrap().to_be_bytes());
    } else {
        frame.push(0x80 | 0x7f);
        frame.extend_from_slice(&(payload.len() as u64).to_be_bytes());
    }
    frame.extend_from_slice(&[0, 0, 0, 0]);
    frame.extend_from_slice(payload);
    frame
}

/// The WebSocket took messages of up to 64 MiB (the library default) while an HTTP body stops at `max_body`: a 64 MiB JSON array decodes to
/// gigabytes of values (H5 of the 2026-12-19 node review). A message above `max_body` now closes the connection; one below is served.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_websocket_message_above_the_body_limit_closes_the_connection() {
    use crate::server::{RpcConfig, router};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let config = RpcConfig::new("127.0.0.1:0".parse().unwrap());
    let listener = tokio::net::TcpListener::bind(config.listen).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let app = router(std::sync::Arc::new(Mock), &config);
    tokio::spawn(async move {
        axum::serve(listener, app.into_make_service_with_connect_info::<std::net::SocketAddr>()).await.unwrap();
    });

    // A small request is answered with a text frame.
    let mut ok = ws_open(addr).await;
    ok.write_all(&ws_text_frame(br#"{"jsonrpc":"2.0","id":1,"method":"get_network_info","params":{}}"#)).await.unwrap();
    let mut first = [0u8; 1];
    ok.read_exact(&mut first).await.unwrap();
    assert_eq!(first[0], 0x81, "a small message is served");

    // A JSON string of 6 MB (valid JSON, so the old code answered it with one small error frame).
    let mut big = vec![b'"'];
    big.extend(std::iter::repeat_n(b'a', config.max_body + 1_000_000));
    big.push(b'"');
    let mut bad = ws_open(addr).await;
    let _ = bad.write_all(&ws_text_frame(&big)).await;
    let mut first = [0u8; 1];
    let read = tokio::time::timeout(std::time::Duration::from_secs(10), bad.read(&mut first))
        .await
        .expect("the server did not react");
    let answered = matches!(read, Ok(1) if first[0] == 0x81);
    assert!(!answered, "a message above the limit must not be served");
}

/// Review 2026-12-19, H4 (c): a batch cost one rate token whatever its length, so one request of 5 MB held up to 25,000 calls (some of them a
/// template build under the node lock). A batch is refused above `MAX_BATCH` calls.
#[test]
fn a_batch_is_limited_in_length() {
    let one = json!({"jsonrpc":"2.0","id":1,"method":"get_network_info","params":{}});
    let batch = |n: usize| Value::Array(vec![one.clone(); n]);
    let ok = call(&batch(crate::MAX_BATCH)).unwrap();
    assert_eq!(ok.as_array().map(Vec::len), Some(crate::MAX_BATCH), "a batch at the limit is served");
    let refused = call(&batch(crate::MAX_BATCH + 1)).unwrap();
    assert_eq!(refused["error"]["code"], json!(crate::codes::INVALID_REQUEST), "one call more is refused: {refused}");
}
