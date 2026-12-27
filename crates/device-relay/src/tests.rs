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
use crate::{Frame, auth_message, mailbox_of, relay_id};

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
    let (ps, finish) = init.finish(&Envelope::decode(&reply)?, &*phone_peer)?;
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
    assert_eq!(rig_peer.pinned, Some(pk.public), "the rig's third message is covered by the pairing key");
    assert_eq!(phone_peer.pinned, None, "the phone pins nothing until the rig has proved it knows the pairing key");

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
    phone_peer.admit_confirmed(&mut ps).unwrap();
    assert_eq!(phone_peer.pinned, Some(rk.public));
    // Replaying a transport message fails (Noise nonces).
    assert!(ps.open(&env).is_err());
    let cmd = RigMessage::Command { id: 7, action: Action::Start };
    assert_eq!(rs.open(&Envelope::decode(&ps.seal(&cmd).unwrap()).unwrap()).unwrap(), cmd);
}

/// Review 2026-12-19, F3: the rig's reply (message 2 of `XXpsk3`) is not covered by the pairing key, so anyone who can put a message in the
/// phone's mailbox could answer its Hello and have its own key pinned (denial of the real rig, for good). The phone pins a key only after a
/// message of the session has opened, which needs the pairing key.
#[test]
fn a_forged_reply_does_not_pin_the_forgers_key() {
    let code = PairingCode::new("ws://relay", RIG);
    let (pk, forger) = (NoiseKey::generate(0).unwrap(), NoiseKey::generate(0).unwrap());
    let mut phone_peer = Peer::from_code(&code);
    let (init, hello) = Initiator::start(PHONE, &pk, &phone_peer).unwrap();
    // The forger does not know the pairing key.
    let (_, reply) = Responder::answer(RIG, &forger, &Envelope::decode(&hello).unwrap(), &[9; 32]).unwrap();
    let (mut session, _finish) = init.finish(&Envelope::decode(&reply).unwrap(), &phone_peer).unwrap();
    phone_peer.admit_confirmed(&mut session).unwrap();
    assert_eq!(phone_peer.pinned, None, "nothing proved the forger knows the pairing key");
    // What it sends afterwards does not open either.
    let junk = Envelope { from: RIG, kind: Kind::Data, session: session.id, body: vec![7; 40] };
    assert!(session.open(&junk).is_err());
    phone_peer.admit_confirmed(&mut session).unwrap();
    assert_eq!(phone_peer.pinned, None);
}

/// Review 2026-12-19, F4: a pairing code is good for ten minutes and one pairing, so a photographed QR does not let a second phone pair first
/// or later.
#[test]
fn a_pairing_offer_expires_and_is_good_for_one_pairing() {
    use crate::pairing::{PAIRING_WINDOW_SECS, PairingOffer};
    let mut offer = PairingOffer::new("ws://relay", RIG, 1_000);
    let rig_key = NoiseKey::generate(0).unwrap();
    let pair = |offer: &mut PairingOffer, now: u64, phone: &NoiseKey| -> Result<Session, PairingError> {
        let mut phone_peer = Peer::from_code(offer.code());
        let mut rig_peer = Peer { mailbox: PHONE, psk: offer.code().psk, pinned: None, announced: None };
        let (init, hello) = Initiator::start(PHONE, phone, &phone_peer)?;
        let (resp, reply) = offer.answer(now, RIG, &rig_key, &Envelope::decode(&hello)?)?;
        let (_, finish) = init.finish(&Envelope::decode(&reply)?, &phone_peer)?;
        let _ = &mut phone_peer;
        offer.complete(now, resp, &Envelope::decode(&finish)?, &mut rig_peer)
    };
    let (first, second) = (NoiseKey::generate(0).unwrap(), NoiseKey::generate(0).unwrap());
    assert!(pair(&mut offer, 1_000 + PAIRING_WINDOW_SECS - 1, &first).is_ok());
    // A second phone with the same code, inside the window, is refused: the code was used.
    assert_eq!(pair(&mut offer, 1_100, &second).err(), Some(PairingError::CodeExpired));
    // An unused code is refused once the window has closed.
    let mut late = PairingOffer::new("ws://relay", RIG, 1_000);
    assert_eq!(pair(&mut late, 1_000 + PAIRING_WINDOW_SECS, &first).err(), Some(PairingError::CodeExpired));
    // A handshake that fails (wrong key) does not use the code up.
    let mut open = PairingOffer::new("ws://relay", RIG, 1_000);
    let (init, hello) =
        Initiator::start(PHONE, &first, &Peer::from_code(&PairingCode::new("ws://relay", RIG))).unwrap();
    let (resp, reply) = open.answer(1_001, RIG, &rig_key, &Envelope::decode(&hello).unwrap()).unwrap();
    let (_, finish) = init
        .finish(&Envelope::decode(&reply).unwrap(), &Peer::from_code(&PairingCode::new("ws://relay", RIG)))
        .unwrap();
    let mut rig_peer = Peer { mailbox: PHONE, psk: open.code().psk, pinned: None, announced: None };
    assert!(matches!(
        open.complete(1_002, resp, &Envelope::decode(&finish).unwrap(), &mut rig_peer),
        Err(PairingError::Noise(_))
    ));
    assert!(open.is_open(1_003));
}

/// Review 2026-12-19, F9: `{:?}` of a pairing code or a peer shows no pre-shared key.
#[test]
fn the_pairing_key_never_shows_in_debug_output() {
    let code = PairingCode::new("ws://relay", RIG);
    let peer = Peer::from_code(&code);
    for shown in [format!("{code:?}"), format!("{peer:?}"), format!("{code:#?}"), format!("{peer:#?}")] {
        assert!(!shown.contains(&hex::encode(code.psk)) && !shown.contains(&format!("{:?}", code.psk)), "{shown}");
    }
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
    start_relay(relay).await
}

async fn start_relay(mut relay: Relay) -> String {
    relay.frame_rate = (1_000, 1_000);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    if relay.public_host.is_empty() {
        relay.public_host = addr.to_string();
    }
    tokio::spawn(async move {
        axum::serve(listener, router(Arc::new(relay)).into_make_service_with_connect_info::<SocketAddr>())
            .await
            .unwrap();
    });
    format!("ws://{addr}")
}

const WAIT: Duration = Duration::from_secs(5);

/// Review 2026-12-19, F5: the device signed only the relay's challenge, so a rogue relay could pass the challenge of an honest relay to a device
/// that connected to it and use the signature there. The signature covers the name of the relay the device means to reach.
#[tokio::test]
async fn a_signature_made_for_another_relay_is_refused() {
    use futures::{SinkExt, StreamExt};
    use tokio_tungstenite::tungstenite::Message;
    let url = start(Store::memory(), RelayLimits::default()).await;
    let k = key(1);
    // A device that thinks it talks to `rogue.example` signs what the honest relay challenged: the honest relay refuses it.
    let (mut ws, _) = tokio_tungstenite::connect_async(format!("{url}/v1/relay")).await.unwrap();
    let Some(Ok(Message::Text(t))) = ws.next().await else { panic!("no challenge") };
    let Frame::Challenge(c) = serde_json::from_str(&t).unwrap() else { panic!("not a challenge") };
    let challenge: [u8; 32] = hex::decode(c).unwrap().try_into().unwrap();
    let auth = Frame::Auth {
        key: hex::encode(k.public_key()),
        sig: hex::encode(k.sign(&auth_message("rogue.example", &challenge))),
    };
    ws.send(Message::Text(serde_json::to_string(&auth).unwrap().into())).await.unwrap();
    assert!(
        !matches!(ws.next().await, Some(Ok(Message::Text(t))) if t.contains("ready")),
        "a signature for another relay opened a mailbox"
    );
    // The same device signing for this relay is let in.
    assert!(RelayClient::connect(&url, &k).await.is_ok());
}

#[test]
fn a_relay_is_named_by_its_host_and_non_default_port() {
    assert_eq!(relay_id("wss://Relay.Swanomaly.Example").as_deref(), Some("relay.swanomaly.example"));
    assert_eq!(relay_id("wss://relay.example:443/v1/relay").as_deref(), Some("relay.example"));
    assert_eq!(relay_id("ws://127.0.0.1:8080").as_deref(), Some("127.0.0.1:8080"));
    assert_eq!(relay_id("ws://relay.example:80").as_deref(), Some("relay.example"));
    assert_eq!(relay_id("wss://relay.example:8443").as_deref(), Some("relay.example:8443"));
    for bad in ["http://relay.example", "wss://", "wss://user@relay.example", "relay.example"] {
        assert_eq!(relay_id(bad), None, "{bad}");
    }
    // Known answer, also checked by the phone's TypeScript (packages/pairing).
    assert_ne!(auth_message("a", &[7; 32]), auth_message("b", &[7; 32]));
    assert_eq!(
        hex::encode(auth_message("relay.example", &[7; 32])),
        "b1541f5ce3eeeaa73cf1ea071cff26a7587d33b2fa9d4b653a958585283e9c0f"
    );
}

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
    store.unpop(&id, a, &RelayLimits::default()).await.unwrap();
    assert_eq!(store.pop(&id, &limits).await.unwrap().as_deref(), Some(&b"a"[..]));
    assert_eq!(store.pop(&id, &limits).await.unwrap().as_deref(), Some(&b"b"[..]));
    assert_eq!(store.pop(&id, &limits).await.unwrap(), None);
}

/// Review 2026-12-19, F7: the cap holds when many clients push at once, and each message has its own age (a push does not renew the old ones).
async fn mailbox_cap_and_age(store: Store) {
    let store = std::sync::Arc::new(store);
    let limits =
        RelayLimits { mailbox_messages: 10, message_ttl: Duration::from_millis(1_500), ..RelayLimits::default() };
    let id = [11u8; 16];
    while store.pop(&id, &limits).await.unwrap().is_some() {}
    let mut tasks = Vec::new();
    for n in 0..60u8 {
        let (store, limits) = (std::sync::Arc::clone(&store), limits);
        tasks.push(tokio::spawn(async move { store.push(&id, vec![n], &limits).await }));
    }
    let mut taken = 0;
    for t in tasks {
        if t.await.unwrap().is_ok() {
            taken += 1;
        }
    }
    assert_eq!(taken, 10, "the cap is exact even when 60 clients push at once");
    while store.pop(&id, &limits).await.unwrap().is_some() {}
    // An old message does not live on because a newer one was pushed after it.
    store.push(&id, b"old".to_vec(), &limits).await.unwrap();
    tokio::time::sleep(Duration::from_millis(900)).await;
    store.push(&id, b"middle".to_vec(), &limits).await.unwrap();
    tokio::time::sleep(Duration::from_millis(900)).await;
    store.push(&id, b"new".to_vec(), &limits).await.unwrap();
    assert_eq!(store.pop(&id, &limits).await.unwrap().as_deref(), Some(&b"middle"[..]), "\"old\" is past its 1.5 s");
    assert_eq!(store.pop(&id, &limits).await.unwrap().as_deref(), Some(&b"new"[..]));
    assert_eq!(store.pop(&id, &limits).await.unwrap(), None);
}

#[tokio::test]
async fn memory_store() {
    watches_and_notifications(Store::memory()).await;
    mailbox_order_and_unpop(Store::memory()).await;
    mailbox_cap_and_age(Store::memory()).await;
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
    mailbox_cap_and_age(Store::valkey(&url).await.unwrap()).await;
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

/// Opens a relay socket that claims to come from `client` through a proxy; the status of a refusal, or 101 when it opened.
async fn open_as(
    url: &str,
    client: &str,
) -> (u16, Option<tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>>) {
    use tokio_tungstenite::tungstenite::client::IntoClientRequest;
    let mut req = format!("{url}/v1/relay").into_client_request().unwrap();
    req.headers_mut().insert("x-forwarded-for", client.parse().unwrap());
    match tokio_tungstenite::connect_async(req).await {
        Ok((ws, _)) => (101, Some(ws)),
        Err(tokio_tungstenite::tungstenite::Error::Http(r)) => (r.status().as_u16(), None),
        Err(e) => panic!("{e}"),
    }
}

#[tokio::test]
async fn behind_a_trusted_proxy_the_connection_limit_counts_each_client() {
    let mut relay = Relay::new(Store::memory());
    relay.proxies = swanomaly_rpc::proxy::TrustedProxies::parse(&["127.0.0.1"]).unwrap();
    relay.sessions = swanomaly_rpc::connections::ConnectionCap::new(1_000, 1_000);
    // Ten connections and no refill: the count does not depend on how fast they are made.
    relay.connections = swanomaly_rpc::server::RateLimiter::new(10, 0);
    let url = start_relay(relay).await;
    let mut kept = Vec::new();
    let mut codes = Vec::new();
    for _ in 0..12 {
        let (code, ws) = open_as(&url, "203.0.113.1").await;
        codes.push(code);
        kept.extend(ws);
    }
    assert_eq!(codes.iter().filter(|c| **c == 101).count(), 10, "{codes:?}");
    // Another client behind the same proxy still gets in.
    assert_eq!(open_as(&url, "203.0.113.2").await.0, 101);
}

#[tokio::test]
async fn an_untrusted_peer_cannot_spoof_the_connection_limit() {
    // Default relay but for the refill: no trusted proxy, so the header means nothing.
    let mut relay = Relay::new(Store::memory());
    relay.connections = swanomaly_rpc::server::RateLimiter::new(10, 0);
    let url = start_relay(relay).await;
    let mut kept = Vec::new();
    let mut codes = Vec::new();
    for i in 0..12 {
        let (code, ws) = open_as(&url, &format!("203.0.113.{i}")).await;
        codes.push(code);
        kept.extend(ws);
    }
    assert_eq!(codes.iter().filter(|c| **c == 101).count(), 10, "{codes:?}");
}

#[tokio::test]
async fn open_sessions_are_capped_per_client_and_a_closed_one_gives_its_slot_back() {
    let mut relay = Relay::new(Store::memory());
    relay.sessions = swanomaly_rpc::connections::ConnectionCap::new(10, 2);
    let url = start_relay(relay).await;
    let (a, first) = open_as(&url, "x").await;
    let (b, _second) = open_as(&url, "x").await;
    let (c, _) = open_as(&url, "x").await;
    assert_eq!((a, b, c), (101, 101, 503));
    drop(first);
    for _ in 0..50 {
        if open_as(&url, "x").await.0 == 101 {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("the slot of a closed session is never freed");
}

/// Review 2026-12-19, F2: the relay took a message for any 16-byte id, with no cap on the number of mailboxes, so one self-made identity could fill
/// the memory of the relay with 10^5 mailboxes of one message each. The memory store caps the mailboxes it holds; a full relay says so.
#[tokio::test]
async fn the_memory_store_caps_the_number_of_mailboxes() {
    let store = Store::memory();
    let limits = RelayLimits { mailboxes: 3, ..RelayLimits::default() };
    for i in 0..3u8 {
        store.push(&[i; 16], b"x".to_vec(), &limits).await.unwrap();
    }
    assert!(
        matches!(store.push(&[9; 16], b"x".to_vec(), &limits).await, Err(crate::store::StoreError::Busy)),
        "a fourth mailbox is refused"
    );
    store.push(&[0; 16], b"y".to_vec(), &limits).await.unwrap();
    assert_eq!(store.pop(&[1; 16], &limits).await.unwrap().as_deref(), Some(&b"x"[..]));
    store.push(&[9; 16], b"x".to_vec(), &limits).await.unwrap();
}

/// F2: a session names the mailboxes it writes to; a phone writes to its few rigs, not to thousands of ids.
#[tokio::test]
async fn a_session_may_write_to_a_limited_number_of_mailboxes() {
    let limits = RelayLimits { recipients_per_session: 2, ..RelayLimits::default() };
    let url = start(Store::memory(), limits).await;
    let mut a = RelayClient::connect(&url, &key(1)).await.unwrap();
    for i in 2..=3u8 {
        a.send(&mailbox_of(&key(i).public_key()), b"x").await.unwrap();
    }
    // A third mailbox is refused, a message to one of the first two is not.
    a.send(&mailbox_of(&key(4).public_key()), b"x").await.unwrap();
    assert_eq!(a.recv(WAIT).await.unwrap(), Incoming::Frame(Frame::Error("too many recipients".into())));
    a.send(&mailbox_of(&key(2).public_key()), b"again").await.unwrap();
    assert!(a.recv(Duration::from_millis(500)).await.is_err(), "a known recipient still gets its messages");
}

/// F2: a session that sends nothing and receives nothing used to stay for ever, one of the 5,000 of the relay.
#[tokio::test]
async fn a_silent_session_is_closed_and_gives_its_slot_back() {
    let mut relay = Relay::new(Store::memory());
    relay.sessions = swanomaly_rpc::connections::ConnectionCap::new(10, 1);
    relay.idle_timeout = Duration::from_millis(600);
    let url = start_relay(relay).await;
    let _silent = RelayClient::connect(&url, &key(1)).await.unwrap();
    assert!(RelayClient::connect(&url, &key(2)).await.is_err(), "the only slot of this address is taken");
    for _ in 0..40 {
        tokio::time::sleep(Duration::from_millis(200)).await;
        if RelayClient::connect(&url, &key(3)).await.is_ok() {
            return;
        }
    }
    panic!("a silent session was never closed");
}
