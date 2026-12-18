//! A simulated rig for devnet checks (ADR 0044): shows a pairing code, answers phones' handshakes
//! through the relay, sends statistics every two seconds, and obeys start and stop.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use swanomaly_device_relay::MailboxId;
use swanomaly_device_relay::client::RelayClient;
use swanomaly_device_relay::pairing::{
    Action, Envelope, Kind, NoiseKey, PairingCode, Peer, Responder, RigMessage, RigStatus, Session,
};

const STATS_EVERY: Duration = Duration::from_secs(2);

/// Runs until the relay closes.
pub async fn run(
    relay: &str,
    advertise: &str,
    key: &swanomaly_crypto::ed25519::KeyPair,
    now: u64,
) -> anyhow::Result<()> {
    let mut client = RelayClient::connect(relay, key).await?;
    let noise = NoiseKey::generate(now)?;
    let code = PairingCode::new(advertise, client.mailbox);
    println!("pairing code: {}", code.to_uri());
    let mut peers: BTreeMap<MailboxId, Peer> = BTreeMap::new();
    let mut pending: BTreeMap<(MailboxId, u64), Responder> = BTreeMap::new();
    let mut sessions: BTreeMap<MailboxId, Session> = BTreeMap::new();
    let mut status = RigStatus::Mining;
    let mut tick = 0u64;
    let mut last = Instant::now();
    loop {
        match client.recv_message(Duration::from_millis(500)).await {
            Ok(bytes) => {
                let Ok(env) = Envelope::decode(&bytes) else { continue };
                if let Err(e) =
                    handle(&mut client, &noise, &code, &env, &mut peers, &mut pending, &mut sessions, &mut status).await
                {
                    println!("refused a message from {}: {e}", hex::encode(env.from));
                }
            }
            Err(e) if e.downcast_ref::<tokio::time::error::Elapsed>().is_some() => {}
            Err(e) => return Err(e),
        }
        if last.elapsed() >= STATS_EVERY {
            last = Instant::now();
            tick += 1;
            let mining = status == RigStatus::Mining;
            let report = RigMessage::Stats {
                status,
                attempts_per_second: if mining { 1_800 + tick % 60 } else { 0 },
                temperatures_c: if mining { vec![64, 71] } else { vec![41, 40] },
                alerts: Vec::new(),
            };
            for s in sessions.values_mut() {
                let sealed = s.seal(&report)?;
                client.send(&s.peer, &sealed).await?;
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn handle(
    client: &mut RelayClient,
    noise: &NoiseKey,
    code: &PairingCode,
    env: &Envelope,
    peers: &mut BTreeMap<MailboxId, Peer>,
    pending: &mut BTreeMap<(MailboxId, u64), Responder>,
    sessions: &mut BTreeMap<MailboxId, Session>,
    status: &mut RigStatus,
) -> anyhow::Result<()> {
    match env.kind {
        Kind::Hello => {
            // A paired phone uses its pairing's key; a new phone, the code on screen.
            let psk = peers.get(&env.from).map_or(code.psk, |p| p.psk);
            let (resp, reply) = Responder::answer(client.mailbox, noise, env, &psk)?;
            client.send(&env.from, &reply).await?;
            pending.insert((env.from, env.session), resp);
        }
        Kind::Finish => {
            let resp = pending.remove(&(env.from, env.session)).ok_or_else(|| anyhow::anyhow!("no handshake"))?;
            let peer = peers.entry(env.from).or_insert(Peer {
                mailbox: env.from,
                psk: code.psk,
                pinned: None,
                announced: None,
            });
            let session = resp.complete(env, peer)?;
            println!("paired with phone {}", hex::encode(env.from));
            sessions.insert(env.from, session);
        }
        Kind::Data => {
            let session = sessions.get_mut(&env.from).ok_or_else(|| anyhow::anyhow!("no session"))?;
            let msg = session.open(env)?;
            match msg {
                RigMessage::Command { id, action } => {
                    *status = match action {
                        Action::Start => RigStatus::Mining,
                        Action::Stop => RigStatus::Stopped,
                    };
                    println!("command {id}: {action:?}");
                    let sealed = session.seal(&RigMessage::CommandResult { id, ok: true })?;
                    client.send(&env.from, &sealed).await?;
                }
                RigMessage::Rotate { .. } => {
                    if let Some(peer) = peers.get_mut(&env.from) {
                        Session::accept_rotation(peer, &msg)?;
                        println!("phone {} announced a new key", hex::encode(env.from));
                    }
                }
                _ => {}
            }
        }
        Kind::Reply => {}
    }
    Ok(())
}
