//! Silent connections against real servers on the loopback, with deadlines of a few seconds or less.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::Instant;

use super::{Deadlines, Guard};
use crate::server::{RpcConfig, router_pinged};
use crate::tests::Mock;

/// Connections of one kind of mute client in the load tests.
const EACH: usize = 500;

fn deadlines() -> Deadlines {
    Deadlines {
        first_request: Duration::from_secs(2),
        silence: Duration::from_secs(3),
        write_stall: Duration::from_secs(2),
        ping_every: Duration::from_millis(500),
        ping_timeout: Duration::from_secs(10),
    }
}

async fn listen() -> (TcpListener, SocketAddr) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    (listener, addr)
}

async fn rpc_on(guard: &Guard) -> SocketAddr {
    let (listener, addr) = listen().await;
    let router = router_pinged(Arc::new(Mock), &RpcConfig::new(addr), guard.deadlines().ping_every);
    let guard = guard.clone();
    tokio::spawn(async move { guard.serve_http(listener, router).await });
    addr
}

async fn grpc_on(guard: &Guard) -> SocketAddr {
    let (listener, addr) = listen().await;
    let routes = crate::grpc::routes(Arc::new(Mock), None);
    tokio::spawn(crate::grpc::serve_on(guard.clone(), listener, routes));
    addr
}

/// A connection that sends `bytes` and then nothing.
async fn mute(addr: SocketAddr, bytes: &[u8]) -> TcpStream {
    let mut stream = TcpStream::connect(addr).await.unwrap();
    stream.write_all(bytes).await.unwrap();
    stream
}

/// Waits for the server to end the connection, whatever it still sends before.
async fn closed(mut stream: TcpStream) {
    let mut buf = [0u8; 4096];
    let end = async { while matches!(stream.read(&mut buf).await, Ok(n) if n > 0) {} };
    tokio::time::timeout(Duration::from_secs(30), end).await.expect("the server closes a mute connection");
}

/// The server has let go of every connection: its socket, its task and its buffers.
async fn emptied(guard: &Guard) {
    let end = Instant::now() + Duration::from_secs(30);
    while guard.open() > 0 {
        assert!(Instant::now() < end, "{} connections still held", guard.open());
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

const POST: &str = "POST / HTTP/1.1\r\nhost: x\r\ncontent-type: application/json\r\ncontent-length: 58\r\n\r\n";
const CALL: &str = r#"{"jsonrpc":"2.0","id":1,"method":"get_network_info"}      "#;

/// The head of the answer of one call on an open connection.
async fn call(stream: &mut TcpStream) -> String {
    stream.write_all(POST.as_bytes()).await.unwrap();
    stream.write_all(CALL.as_bytes()).await.unwrap();
    let mut buf = vec![0u8; 8192];
    let n = tokio::time::timeout(Duration::from_secs(10), stream.read(&mut buf)).await.unwrap().unwrap();
    String::from_utf8_lossy(&buf[..n]).into_owned()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn mute_clients_of_the_json_rpc_are_closed_under_load_and_an_honest_one_is_served() {
    assert_eq!(CALL.len(), 58);
    let guard = Guard::new(deadlines());
    let addr = rpc_on(&guard).await;
    let mut held = Vec::new();
    for _ in 0..EACH {
        held.push(mute(addr, b"").await);
        held.push(mute(addr, b"POST / HTTP/1.1\r\nhost: x\r\n").await);
        // Headers complete, body never sent.
        held.push(mute(addr, POST.as_bytes()).await);
    }
    // A request served, then nothing.
    let mut once = TcpStream::connect(addr).await.unwrap();
    assert!(call(&mut once).await.starts_with("HTTP/1.1 200"));
    held.push(once);
    let mut honest = TcpStream::connect(addr).await.unwrap();
    for _ in 0..8 {
        assert!(call(&mut honest).await.starts_with("HTTP/1.1 200"), "a busy connection stays");
        tokio::time::sleep(Duration::from_millis(600)).await;
    }
    for stream in held {
        closed(stream).await;
    }
    assert!(guard.open() <= 1, "only the honest connection may remain: {}", guard.open());
    closed(honest).await;
    emptied(&guard).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn headers_sent_drop_by_drop_do_not_push_the_first_deadline() {
    let guard = Guard::new(deadlines());
    let addr = rpc_on(&guard).await;
    let (mut read, mut write) = TcpStream::connect(addr).await.unwrap().into_split();
    let start = Instant::now();
    tokio::spawn(async move {
        for byte in POST.as_bytes() {
            if write.write_all(&[*byte]).await.is_err() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    });
    let mut buf = [0u8; 64];
    let end = tokio::time::timeout(Duration::from_secs(10), read.read(&mut buf)).await.expect("closed");
    assert!(!matches!(end, Ok(n) if n > 0));
    assert!(start.elapsed() < Duration::from_secs(8));
    emptied(&guard).await;
}

/// A client frame of no payload (masked with zeros).
fn frame(opcode: u8) -> [u8; 6] {
    [0x80 | opcode, 0x80, 0, 0, 0, 0]
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_websocket_that_answers_the_pings_stays_and_a_mute_one_is_closed() {
    let guard = Guard::new(deadlines());
    let addr = rpc_on(&guard).await;
    let upgrade = "GET /ws HTTP/1.1\r\nhost: x\r\nconnection: upgrade\r\nupgrade: websocket\r\n\
                   sec-websocket-version: 13\r\nsec-websocket-key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n";
    let mut deaf = mute(addr, upgrade.as_bytes()).await;
    let mut live = mute(addr, upgrade.as_bytes()).await;
    let mut buf = [0u8; 1024];
    let until = Instant::now() + Duration::from_secs(7);
    while Instant::now() < until {
        let n = tokio::time::timeout(Duration::from_secs(2), live.read(&mut buf)).await.expect("pinged").unwrap();
        assert!(n > 0, "a live subscriber is not closed");
        live.write_all(&frame(0xA)).await.unwrap();
    }
    assert_eq!(guard.open(), 1, "the mute one is gone, the live one stays");
    let n = deaf.read(&mut buf).await.unwrap();
    assert!(n > 0);
    closed(deaf).await;
    closed(live).await;
    emptied(&guard).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn mute_clients_of_grpc_are_closed_under_load_and_an_idle_live_client_keeps_its_connection() {
    use crate::grpc::pb;
    let guard = Guard::new(deadlines());
    let addr = grpc_on(&guard).await;
    let mut held = Vec::new();
    for _ in 0..EACH {
        held.push(mute(addr, b"").await);
        held.push(mute(addr, b"PRI * HTTP/2.0\r\n").await);
        // The preface and an empty SETTINGS frame: a handshake and no call.
        held.push(mute(addr, b"PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n\0\0\0\x04\0\0\0\0\0").await);
    }
    let mut node = pb::node_client::NodeClient::connect(format!("http://{addr}")).await.unwrap();
    node.get_network_info(pb::Empty {}).await.unwrap();
    for stream in held {
        closed(stream).await;
    }
    // Longer than the silence deadline without a call: the answers to the server's pings keep the connection.
    for _ in 0..10 {
        tokio::time::sleep(Duration::from_millis(500)).await;
        assert_eq!(guard.open(), 1, "the idle client keeps its one connection");
    }
    node.get_network_info(pb::Empty {}).await.unwrap();
    drop(node);
    emptied(&guard).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_client_that_reads_nothing_of_a_large_answer_is_closed() {
    let guard = Guard::new(Deadlines { silence: Duration::from_secs(60), ..deadlines() });
    let (listener, addr) = listen().await;
    let large = axum::Router::new().route("/", axum::routing::get(|| async { vec![0u8; 64 << 20] }));
    let server = guard.clone();
    tokio::spawn(async move { server.serve_http(listener, large).await });
    let stream = mute(addr, b"GET / HTTP/1.1\r\nhost: x\r\n\r\n").await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(guard.open(), 1);
    emptied(&guard).await;
    drop(stream);
}
