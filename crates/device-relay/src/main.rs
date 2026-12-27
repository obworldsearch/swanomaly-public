//! `swanomaly-device-relay`: the device relay (§17.4, §18.1, ADR 0042), and a pairing check that plays a
//! rig and a phone against a running relay.

mod rig_sim;

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use clap::{Parser, Subcommand};
use swanomaly_crypto::ed25519::KeyPair;
use swanomaly_device_relay::client::RelayClient;
use swanomaly_device_relay::pairing::{
    Action, Envelope, Initiator, NoiseKey, PairingCode, Peer, Responder, RigMessage, RigStatus, Session,
};
use swanomaly_device_relay::server::{Relay, router};
use swanomaly_device_relay::store::{Platform, Store, Watch};
use swanomaly_device_relay::watch::{LogPusher, Pusher, follow};

/// Command line.
#[derive(Parser)]
#[command(name = "swanomaly-device-relay", version, about = "End-to-end encrypted relay between rigs and phones")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Run the relay.
    Serve {
        /// Listen address.
        #[arg(long)]
        listen: SocketAddr,
        /// Valkey URL (redis://host:port); in-memory mailboxes when absent (one instance only).
        #[arg(long)]
        valkey: Option<String>,
        /// Public API to follow for watched-address notifications.
        #[arg(long)]
        api: Option<String>,
        /// Append notifications as JSON lines to this file (until APNs and FCM are wired).
        #[arg(long)]
        push_log: Option<std::path::PathBuf>,
        /// Reverse proxies (address or network, repeatable or comma-separated) whose `X-Forwarded-For` is believed, so the connection
        /// limits count the client and not the proxy. Empty (the default): the socket peer is the client and the header is ignored.
        #[arg(long = "trusted-proxy", value_delimiter = ',')]
        trusted_proxies: Vec<String>,
        /// The name clients reach this relay by, `host` or `host:port` as in their `wss://` URL (for example `relay.swanomaly.example`). Devices
        /// sign it into their authentication, so a relay cannot reuse the challenge of another relay.
        #[arg(long)]
        public_host: String,
    },
    /// Pair a simulated rig and phone through a running relay, exchange statistics and a command,
    /// rotate the phone's key, and register a watch for `--watch` (devnet check).
    PairCheck {
        /// Relay URL (ws://host:port).
        #[arg(long)]
        relay: String,
        /// Address the phone watches.
        #[arg(long)]
        watch: Option<String>,
    },
    /// A simulated rig: prints a pairing code, answers phones through the relay, sends statistics
    /// every two seconds and obeys start and stop (devnet check of the mobile app).
    RigSim {
        /// Relay URL the rig connects to (ws://host:port).
        #[arg(long)]
        relay: String,
        /// Relay URL put in the pairing code, as phones reach it (defaults to --relay).
        #[arg(long)]
        advertise: Option<String>,
    },
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();
    match Cli::parse().cmd {
        Cmd::Serve { listen, valkey, api, push_log, trusted_proxies, public_host } => {
            serve(listen, valkey, api, push_log, &trusted_proxies, &public_host).await
        }
        Cmd::PairCheck { relay, watch } => pair_check(&relay, watch).await,
        Cmd::RigSim { relay, advertise } => {
            let advertise = advertise.unwrap_or_else(|| relay.clone());
            rig_sim::run(&relay, &advertise, &relay_key(), now()).await
        }
    }
}

async fn serve(
    listen: SocketAddr,
    valkey: Option<String>,
    api: Option<String>,
    push_log: Option<std::path::PathBuf>,
    trusted_proxies: &[String],
    public_host: &str,
) -> anyhow::Result<()> {
    let store = match &valkey {
        Some(url) => Store::valkey(url).await?,
        None => Store::memory(),
    };
    let mut relay = Relay::new(store);
    relay.proxies = swanomaly_rpc::proxy::TrustedProxies::parse(trusted_proxies)?;
    relay.public_host = swanomaly_device_relay::relay_id(&format!("wss://{public_host}"))
        .ok_or_else(|| anyhow::anyhow!("--public-host must be a host or host:port, as in the relay's wss:// URL"))?;
    let relay = Arc::new(relay);
    if let Some(api) = api {
        let out: Box<dyn std::io::Write + Send> = match push_log {
            Some(p) => Box::new(std::fs::OpenOptions::new().create(true).append(true).open(p)?),
            None => Box::new(std::io::stdout()),
        };
        let pusher: Arc<dyn Pusher> = Arc::new(LogPusher::new(out));
        tokio::spawn(follow(api.trim_end_matches('/').to_owned(), Arc::clone(&relay), pusher, Duration::from_secs(1)));
    }
    let listener = tokio::net::TcpListener::bind(listen).await?;
    tracing::info!(%listen, valkey = valkey.is_some(), "device relay listening");
    axum::serve(listener, router(relay).into_make_service_with_connect_info::<SocketAddr>()).await?;
    Ok(())
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn relay_key() -> KeyPair {
    let mut secret = [0u8; 32];
    rand::RngExt::fill(&mut rand::rng(), &mut secret);
    KeyPair::from_secret(&secret)
}

const WAIT: Duration = Duration::from_secs(10);

struct Side {
    client: RelayClient,
    noise: NoiseKey,
    peer: Peer,
}

/// One handshake through the relay: the phone starts, the rig answers with the peer's PSK.
async fn handshake(phone: &mut Side, rig: &mut Side) -> anyhow::Result<(Session, Session)> {
    let (init, hello) = Initiator::start(phone.client.mailbox, &phone.noise, &phone.peer)?;
    phone.client.send(&phone.peer.mailbox, &hello).await?;
    let hello = Envelope::decode(&rig.client.recv_message(WAIT).await?)?;
    let (resp, reply) = Responder::answer(rig.client.mailbox, &rig.noise, &hello, &rig.peer.psk)?;
    rig.client.send(&hello.from, &reply).await?;
    let reply = Envelope::decode(&phone.client.recv_message(WAIT).await?)?;
    let (phone_session, finish) = init.finish(&reply, &phone.peer)?;
    phone.client.send(&phone.peer.mailbox, &finish).await?;
    let finish = Envelope::decode(&rig.client.recv_message(WAIT).await?)?;
    let rig_session = resp.complete(&finish, &mut rig.peer)?;
    Ok((phone_session, rig_session))
}

async fn exchange(
    from: &mut Side,
    session: &mut Session,
    to: &mut Side,
    to_session: &mut Session,
    msg: &RigMessage,
) -> anyhow::Result<RigMessage> {
    let sealed = session.seal(msg)?;
    from.client.send(&session.peer, &sealed).await?;
    let env = Envelope::decode(&to.client.recv_message(WAIT).await?)?;
    Ok(to_session.open(&env)?)
}

async fn pair_check(relay: &str, watch: Option<String>) -> anyhow::Result<()> {
    // The rig shows a code; the phone scans it.
    let rig_client = RelayClient::connect(relay, &relay_key()).await?;
    let code = PairingCode::new(relay, rig_client.mailbox);
    println!("pairing code: swanomaly-pair:v1:{}:<psk hidden>:{relay}", hex::encode(code.mailbox));
    let scanned = PairingCode::parse(&code.to_uri())?;
    let phone_client = RelayClient::connect(relay, &relay_key()).await?;
    let mut rig = Side {
        peer: Peer { mailbox: phone_client.mailbox, psk: code.psk, pinned: None, announced: None },
        client: rig_client,
        noise: NoiseKey::generate(now())?,
    };
    let mut phone = Side { peer: Peer::from_code(&scanned), client: phone_client, noise: NoiseKey::generate(now())? };

    let (mut ps, mut rs) = handshake(&mut phone, &mut rig).await?;
    println!("paired: Noise_XXpsk3 handshake through the relay, keys pinned on both sides");
    let stats = RigMessage::Stats {
        status: RigStatus::Mining,
        attempts_per_second: 1_830,
        temperatures_c: vec![64, 71],
        alerts: vec![],
    };
    let got = exchange(&mut rig, &mut rs, &mut phone, &mut ps, &stats).await?;
    anyhow::ensure!(got == stats, "stats changed in transit");
    phone.peer.admit_confirmed(&mut ps)?;
    anyhow::ensure!(
        phone.peer.pinned == Some(rig.noise.public),
        "the rig's key was not pinned after its first message"
    );
    println!("rig -> phone: {}", serde_json::to_string(&got)?);
    let cmd = RigMessage::Command { id: 1, action: Action::Stop };
    let got = exchange(&mut phone, &mut ps, &mut rig, &mut rs, &cmd).await?;
    anyhow::ensure!(got == cmd, "command changed in transit");
    let result = RigMessage::CommandResult { id: 1, ok: true };
    let got = exchange(&mut rig, &mut rs, &mut phone, &mut ps, &result).await?;
    println!("phone -> rig: stop; rig -> phone: {}", serde_json::to_string(&got)?);

    // Rotation: the phone announces a new static key, then handshakes with it.
    let fresh = NoiseKey::generate(now())?;
    let rotate = RigMessage::Rotate { static_key: hex::encode(fresh.public) };
    let got = exchange(&mut phone, &mut ps, &mut rig, &mut rs, &rotate).await?;
    Session::accept_rotation(&mut rig.peer, &got)?;
    phone.noise = fresh;
    let (_, _) = handshake(&mut phone, &mut rig).await?;
    anyhow::ensure!(rig.peer.pinned == Some(phone.noise.public), "rotation not pinned");
    println!("rotated: the rig now pins the phone's new key");

    // An unannounced key is refused.
    phone.noise = NoiseKey::generate(now())?;
    match handshake(&mut phone, &mut rig).await {
        Err(e) if e.to_string().contains("not the paired one") => println!("refused: an unannounced phone key"),
        other => anyhow::bail!("an unannounced key was not refused: {:?}", other.map(|_| ())),
    }

    if let Some(address) = watch {
        let mut token = [0u8; 16];
        rand::RngExt::fill(&mut rand::rng(), &mut token);
        phone
            .client
            .watch(Watch {
                platform: Platform::Fcm,
                token: format!("devnet-{}", hex::encode(token)),
                addresses: vec![address.clone()],
            })
            .await?;
        match phone.client.recv(WAIT).await? {
            swanomaly_device_relay::client::Incoming::Frame(swanomaly_device_relay::Frame::Ok(_)) => {
                println!("watching {address}");
            }
            other => anyhow::bail!("watch refused: {other:?}"),
        }
    }
    Ok(())
}
