#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use swanomaly_crypto::ed25519::KeyPair;

use crate::client::{Incoming, RelayClient};
use crate::pairing::{
    Action, Envelope, Initiator, Kind, NoiseKey, PairingCode, PairingError, Peer, Responder, RigMessage, RigStatus,
    Session,
};
use crate::server::{Relay, router};
use crate::store::{Platform, RelayLimits, Store, Watch};
use crate::watch::notifications_for;
use crate::{Frame, mailbox_of};

const RIG: [u8; 16] = [1; 16];
const PHONE: [u8; 16] = [2; 16];

fn handshake(
    phone_key: &NoiseKey,
    phone_peer: &mut Peer,
    rig_key: &NoiseKey,
    rig_peer: &mut Peer,
    rig_psk: &[u8; 32],
) -> Result<(Session, Session), PairingError> {
    let (init, hello) = Initiator::start(PHONE, phone_key, phone_peer)?;
    let (resp, reply) = Responder::answer(RIG, rig_key, &Envelope::decode(&hello)?, rig_psk)?;
    let (ps, finish) = init.finish(&Envelope::decode(&reply)?, phone_peer)?;
    let rs = resp.complete(&Envelope::decode(&finish)?, rig_peer)?;
    Ok((ps, rs))
}

#[test]
fn pairing_code_round_trips_and_rejects_junk() {
    let code = PairingCode::new("wss://relay.swanomaly.example", RIG);
    assert_eq!(PairingCode::parse(&code.to_uri()).unwrap(), code);
    assert_ne!(PairingCode::new("ws://x", RIG).psk, code.psk, "fresh psk per code");
    for bad in ["", "swanomaly-pair:v1:00", "swanomaly-pair:v2:x:y:ws://a", &code.to_uri().replace("wss://", "http://")]
    {
        assert_eq!(PairingCode::parse(bad), Err(PairingError::BadCode), "{bad}");
    }
}

#[test]
fn handshake_pins_keys_and_carries_messages_both_ways() {
    let code = PairingCode::new("ws://relay", RIG);
    let (pk, rk) = (NoiseKey::generate(0).unwrap(), NoiseKey::generate(0).unwrap());
    let mut phone_peer = Peer::from_code(&code);
    let mut rig_peer = Peer { mailbox: PHONE, psk: code.psk, pinned: None, announced: None };
    let (mut ps, mut rs) = handshake(&pk, &mut phone_peer, &rk, &mut rig_peer, &code.psk).unwrap();
    assert_eq!(phone_peer.pinned, Some(rk.public));
    assert_eq!(rig_peer.pinned, Some(pk.public));

    let stats = RigMessage::Stats {
        status: RigStatus::Throttled,
        attempts_per_second: 900,
        temperatures_c: vec![88],
        alerts: vec!["GPU 0 hot".into()],
    };
    let env = Envelope::decode(&rs.seal(&stats).unwrap()).unwrap();
    assert_eq!(env.kind, Kind::Data);
    assert!(!String::from_utf8_lossy(&env.body).contains("GPU"), "ciphertext only");
    assert_eq!(ps.open(&env).unwrap(), stats);
    // Replaying a transport message fails (Noise nonces).
    assert!(ps.open(&env).is_err());
    let cmd = RigMessage::Command { id: 7, action: Action::Start };
    assert_eq!(rs.open(&Envelope::decode(&ps.seal(&cmd).unwrap()).unwrap()).unwrap(), cmd);
}

#[test]
fn wrong_psk_fails_and_unannounced_keys_are_refused() {
    let code = PairingCode::new("ws://relay", RIG);
    let (pk, rk) = (NoiseKey::generate(0).unwrap(), NoiseKey::generate(0).unwrap());
    let mut phone_peer = Peer::from_code(&code);
    let mut rig_peer = Peer { mailbox: PHONE, psk: code.psk, pinned: None, announced: None };
    let other = PairingCode::new("ws://relay", RIG).psk;
    assert!(matches!(
        handshake(&pk, &mut phone_peer.clone(), &rk, &mut rig_peer.clone(), &other),
        Err(PairingError::Noise(_))
    ));

    let (mut ps, mut rs) = handshake(&pk, &mut phone_peer, &rk, &mut rig_peer, &code.psk).unwrap();
    // A new phone key without a Rotate is refused…
    let stranger = NoiseKey::generate(0).unwrap();
    assert_eq!(
        handshake(&stranger, &mut phone_peer, &rk, &mut rig_peer, &code.psk).err(),
        Some(PairingError::UnknownPeerKey)
    );
    // …and accepted once announced in an authenticated session.
    let fresh = NoiseKey::generate(0).unwrap();
    let rotate = RigMessage::Rotate { static_key: hex::encode(fresh.public) };
    let got = rs.open(&Envelope::decode(&ps.seal(&rotate).unwrap()).unwrap()).unwrap();
    assert!(Session::accept_rotation(&mut rig_peer, &got).unwrap());
    handshake(&fresh, &mut phone_peer, &rk, &mut rig_peer, &code.psk).unwrap();
    assert_eq!((rig_peer.pinned, rig_peer.announced), (Some(fresh.public), None));
    // The old key is gone for good.
    assert_eq!(
        handshake(&pk, &mut phone_peer, &rk, &mut rig_peer, &code.psk).err(),
        Some(PairingError::UnknownPeerKey)
    );
}

#[test]
fn keys_rotate_after_thirty_days_and_messages_are_closed() {
    let k = NoiseKey::generate(1_000).unwrap();
    assert!(!k.needs_rotation(1_000 + 30 * 86_400 - 1));
    assert!(k.needs_rotation(1_000 + 30 * 86_400));
    assert!(
        serde_json::from_str::<RigMessage>(
            r#"{"type":"stats","status":"mining","attempts_per_second":1,"temperatures_c":[],"alerts":[],"balance":5}"#
        )
        .is_err()
    );
    assert!(serde_json::from_str::<RigMessage>(r#"{"type":"seed","words":"x"}"#).is_err());
}

fn key(i: u8) -> KeyPair {
    KeyPair::from_secret(&[i; 32])
}

async fn start(store: Store, limits: RelayLimits) -> String {
    let mut relay = Relay::new(store);
    relay.limits = limits;
    relay.frame_rate = (1_000, 1_000);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, router(Arc::new(relay)).into_make_service_with_connect_info::<SocketAddr>())
            .await
            .unwrap();
    });
    format!("ws://{addr}")
}

const WAIT: Duration = Duration::from_secs(5);

#[tokio::test]
async fn relay_delivers_queued_and_live_messages_and_enforces_limits() {
    let limits = RelayLimits { mailbox_messages: 3, message_bytes: 64, ..RelayLimits::default() };
    let url = start(Store::memory(), limits).await;
    let mut a = RelayClient::connect(&url, &key(1)).await.unwrap();
    assert_eq!(a.mailbox, mailbox_of(&key(1).public_key()));
    let b_box = mailbox_of(&key(2).public_key());
    // Queued while b is offline.
    a.send(&b_box, b"one").await.unwrap();
    a.send(&b_box, b"two").await.unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    let mut b = RelayClient::connect(&url, &key(2)).await.unwrap();
    assert_eq!(b.recv_message(WAIT).await.unwrap(), b"one");
    assert_eq!(b.recv_message(WAIT).await.unwrap(), b"two");
    // Live, and back.
    b.send(&a.mailbox, b"pong").await.unwrap();
    assert_eq!(a.recv_message(WAIT).await.unwrap(), b"pong");
    // Size and mailbox limits.
    a.send(&b_box, &[0u8; 65]).await.unwrap();
    assert_eq!(a.recv(WAIT).await.unwrap(), Incoming::Frame(Frame::Error("message size".into())));
    let c_box = mailbox_of(&key(3).public_key());
    for _ in 0..3 {
        a.send(&c_box, b"x").await.unwrap();
    }
    a.send(&c_box, b"x").await.unwrap();
    assert_eq!(a.recv(WAIT).await.unwrap(), Incoming::Frame(Frame::Error("mailbox full".into())));
}

#[tokio::test]
async fn relay_refuses_a_bad_signature() {
    use futures::{SinkExt, StreamExt};
    use tokio_tungstenite::tungstenite::Message;
    let url = start(Store::memory(), RelayLimits::default()).await;
    let (mut ws, _) = tokio_tungstenite::connect_async(format!("{url}/v1/relay")).await.unwrap();
    let Some(Ok(Message::Text(t))) = ws.next().await else { panic!("no challenge") };
    let Frame::Challenge(c) = serde_json::from_str(&t).unwrap() else { panic!("not a challenge") };
    // Signs the challenge itself instead of the tagged auth message.
    let sig = key(1).sign(&hex::decode(c).unwrap());
    let auth = Frame::Auth { key: hex::encode(key(1).public_key()), sig: hex::encode(sig) };
    ws.send(Message::Text(serde_json::to_string(&auth).unwrap().into())).await.unwrap();
    let Some(Ok(Message::Text(t))) = ws.next().await else { panic!("no answer") };
    assert_eq!(serde_json::from_str::<Frame>(&t).unwrap(), Frame::Error("bad signature".into()));
}

async fn watches_and_notifications(store: Store) {
    let limits = RelayLimits::default();
    let (p1, p2) = ([1u8; 16], [2u8; 16]);
    let w1 = Watch {
        platform: Platform::Apns,
        token: "tok-1".into(),
        addresses: vec!["dswnm1aaa".into(), "dswnm1bbb".into()],
    };
    let w2 = Watch { platform: Platform::Fcm, token: "tok-2".into(), addresses: vec!["dswnm1bbb".into()] };
    store.set_watch(&p1, Some(w1.clone()), &limits).await.unwrap();
    store.set_watch(&p2, Some(w2.clone()), &limits).await.unwrap();
    let recipients: BTreeSet<String> = ["dswnm1aaa".to_owned(), "dswnm1bbb".to_owned(), "dswnm1ccc".to_owned()].into();
    let ns = notifications_for(&store, &limits, 42, &recipients).await.unwrap();
    assert_eq!(
        ns.iter().map(|n| n.token.as_str()).collect::<BTreeSet<_>>(),
        ["tok-1", "tok-2"].into(),
        "one per phone and block"
    );
    for n in &ns {
        assert_eq!(n.body, "A watched address received a payment in block 42.");
        assert!(!n.body.contains("dswnm") && !n.body.contains("SWNM"));
    }
    // Replacing a watch drops the old addresses; removing it drops everything.
    store.set_watch(&p1, Some(Watch { addresses: vec!["dswnm1ccc".into()], ..w1 }), &limits).await.unwrap();
    assert_eq!(store.watchers_of("dswnm1aaa", &limits).await.unwrap(), Vec::<Watch>::new());
    store.set_watch(&p2, None, &limits).await.unwrap();
    assert_eq!(store.watchers_of("dswnm1bbb", &limits).await.unwrap(), Vec::<Watch>::new());
    assert_eq!(store.watchers_of("dswnm1ccc", &limits).await.unwrap().len(), 1);
    store.set_watch(&p1, None, &limits).await.unwrap();
}

async fn mailbox_order_and_unpop(store: Store) {
    let limits = RelayLimits { mailbox_messages: 2, ..RelayLimits::default() };
    let id = [9u8; 16];
    while store.pop(&id, &limits).await.unwrap().is_some() {}
    store.push(&id, b"a".to_vec(), &limits).await.unwrap();
    store.push(&id, b"b".to_vec(), &limits).await.unwrap();
    assert!(matches!(store.push(&id, b"c".to_vec(), &limits).await, Err(crate::store::StoreError::Full)));
    let a = store.pop(&id, &limits).await.unwrap().unwrap();
    store.unpop(&id, a).await.unwrap();
    assert_eq!(store.pop(&id, &limits).await.unwrap().as_deref(), Some(&b"a"[..]));
    assert_eq!(store.pop(&id, &limits).await.unwrap().as_deref(), Some(&b"b"[..]));
    assert_eq!(store.pop(&id, &limits).await.unwrap(), None);
}

#[tokio::test]
async fn memory_store() {
    watches_and_notifications(Store::memory()).await;
    mailbox_order_and_unpop(Store::memory()).await;
}

/// Against a real Valkey when `SWANOMALY_TEST_VALKEY` names one (`just test-valkey` starts it).
#[tokio::test]
async fn valkey_store() {
    let Ok(url) = std::env::var("SWANOMALY_TEST_VALKEY") else {
        eprintln!("skipped: SWANOMALY_TEST_VALKEY is not set");
        return;
    };
    watches_and_notifications(Store::valkey(&url).await.unwrap()).await;
    mailbox_order_and_unpop(Store::valkey(&url).await.unwrap()).await;
    let relay = start(Store::valkey(&url).await.unwrap(), RelayLimits::default()).await;
    let mut a = RelayClient::connect(&relay, &key(5)).await.unwrap();
    let mut b = RelayClient::connect(&relay, &key(6)).await.unwrap();
    a.send(&b.mailbox, b"through valkey").await.unwrap();
    assert_eq!(b.recv_message(WAIT).await.unwrap(), b"through valkey");
}

/// Deterministic handshake shared with @swanomaly/pairing (packages/pairing/test): fixed static and
/// ephemeral keys, the pre-shared key and the prologue of this crate; the TypeScript Noise must
/// produce the same bytes.
fn noise_vectors() -> Vec<String> {
    use crate::pairing::{NOISE_PARAMS, PROLOGUE};
    let b = || snow::Builder::new(NOISE_PARAMS.parse().unwrap());
    let psk = [5u8; 32];
    let mut init = b()
        .local_private_key(&[1; 32])
        .unwrap()
        .fixed_ephemeral_key_for_testing_only(&[2; 32])
        .psk(3, &psk)
        .unwrap()
        .prologue(PROLOGUE)
        .unwrap()
        .build_initiator()
        .unwrap();
    let mut resp = b()
        .local_private_key(&[3; 32])
        .unwrap()
        .fixed_ephemeral_key_for_testing_only(&[4; 32])
        .psk(3, &psk)
        .unwrap()
        .prologue(PROLOGUE)
        .unwrap()
        .build_responder()
        .unwrap();
    let (mut buf, mut out) = (vec![0u8; 1024], vec![0u8; 1024]);
    let mut v = Vec::new();
    let n = init.write_message(&[], &mut buf).unwrap();
    v.push(hex::encode(&buf[..n]));
    resp.read_message(&buf[..n], &mut out).unwrap();
    let n = resp.write_message(&[], &mut buf).unwrap();
    v.push(hex::encode(&buf[..n]));
    init.read_message(&buf[..n], &mut out).unwrap();
    let n = init.write_message(&[], &mut buf).unwrap();
    v.push(hex::encode(&buf[..n]));
    resp.read_message(&buf[..n], &mut out).unwrap();
    let mut it = init.into_transport_mode().unwrap();
    let mut rt = resp.into_transport_mode().unwrap();
    let cmd = br#"{"type":"command","id":1,"action":"stop"}"#;
    let n = it.write_message(cmd, &mut buf).unwrap();
    v.push(hex::encode(&buf[..n]));
    let m = rt.read_message(&buf[..n], &mut out).unwrap();
    assert_eq!(&out[..m], cmd);
    let res = br#"{"type":"command_result","id":1,"ok":true}"#;
    let n = rt.write_message(res, &mut buf).unwrap();
    v.push(hex::encode(&buf[..n]));
    v
}

/// Hello, Reply, Finish, phone-to-rig "stop" command, rig-to-phone result.
const NOISE_VECTORS: [&str; 5] = [
    "ce8d3ad1ccb633ec7b70c17814a5c76ecd029685050d344745ba05870e587d598e2ea898c394769b29fced6484389ed5",
    "ac01b2209e86354fb853237b5de0f4fab13c7fcbf433a61c019369617fecf10b2b89b9737fdb563c7d80745ca7c719fc7dc007bd309c67881703d6d83a9ff00b79428c2cb773a7d51b2fba20b7e91d73e9cdf398c1376b8f04500ba415cdbb63",
    "c3e7bbfe5dbab21d5475510589347b18fa969a12c2260be2309d8b5473c548c847b9af42dbb5dd283d3d4d93c4bac6cbc70ed924ee2bd7747447f6f6520d7dd0",
    "47f94ec8b47a373d08ba5db40ca4ca02f7f14a528943a3c7bcfe25b476f79380345d8bb5d310a64ad174412f964314a5611d0e30c285b60fb4",
    "0928006484479b8c528c876570717f8b9c21d99fa53537ac3b56d00f87eeaf9bd88a0aaca3d08616618dabca77ac52360b11e0ddadc9becc8a93",
];

#[test]
fn noise_vectors_are_stable() {
    assert_eq!(noise_vectors(), NOISE_VECTORS.map(String::from).to_vec());
}

/// Envelope bytes and a mailbox id, shared with @swanomaly/pairing.
#[test]
fn relay_vectors() {
    let env = Envelope { from: [1; 16], kind: Kind::Finish, session: 0x0102_0304_0506_0708, body: vec![9, 9] };
    assert_eq!(hex::encode(env.encode()), format!("{}02080706050403020102000000{}", "01".repeat(16), "0909"));
    assert_eq!(hex::encode(mailbox_of(&key(7).public_key())), "ad330686c2851d1eba9863b122164a95");
}
