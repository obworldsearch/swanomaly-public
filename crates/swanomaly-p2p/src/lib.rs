//! # swanomaly-p2p
//!
//! Peer-to-peer layer of the node (§6.17, ADR 0014):
//!
//! - transports: QUIC, and TCP with Noise and Yamux;
//! - discovery: Kademlia on `/swanomaly/<chain_id>/kad/1.0.0`, fed by bootnodes and Identify;
//! - gossipsub topics `/swanomaly/<chain_id>/blocks/1`, `/swanomaly/<chain_id>/txs/1` and `/swanomaly/<chain_id>/shares/1`, carrying
//!   Borsh-encoded blocks and signed transactions; messages are validated by the node before
//!   they propagate, and peers that send invalid blocks are banned;
//! - request–response sync on `/swanomaly/<chain_id>/sync/3` ([`SYNC_PROTOCOL_VERSION`]: status with cumulative work, headers, blocks);
//! - limits of 50 outbound and 125 inbound connections (Appendix A.8);
//! - off unless asked for ([`P2pConfig::upnp`], [`P2pConfig::announce_port`]): a node behind a home router asks to be reachable.
//!   Only the peer-to-peer listen ports are mapped; [`P2pHandle::reach`] says where that stands.
//!
//! Shares are never gossiped (§6.17): they go privately to the Committee Gateway.
//!
//! The swarm runs in its own task; the node talks to it through [`P2pHandle`] channels.

#![forbid(unsafe_code)]

pub mod asmap;

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use futures::StreamExt;
use libp2p::gossipsub::{self, IdentTopic, MessageAcceptance, MessageAuthenticity, ValidationMode};
use libp2p::request_response::{self, ProtocolSupport};
use libp2p::swarm::SwarmEvent;
use libp2p::swarm::behaviour::toggle::Toggle;
use libp2p::{
    StreamProtocol, SwarmBuilder, allow_block_list, connection_limits, identify, kad, noise, ping, tcp, upnp, yamux,
};
use serde::{Deserialize, Serialize};
use tokio::sync::{mpsc, oneshot, watch};

pub use libp2p::gossipsub::MessageId;
pub use libp2p::identity::Keypair;
pub use libp2p::{Multiaddr, PeerId};

/// Version of the sync protocol, the last element of its identifier (`/swanomaly/<chain_id>/sync/<version>`). The identifier is negotiated by
/// the transport (multistream-select) before any message is sent, so a node that speaks another version never receives a message it could
/// misread: the request fails as unsupported on both sides. The version changes with every change of [`SyncRequest`] or [`SyncResponse`] (serde
/// ignores unknown fields and refuses missing ones, so a changed message is not safe to send under the old identifier).
///
/// - 1: `Status { genesis, height, tip }` (testnet builds).
/// - 2: `Status` carries `tip_work`.
/// - 3: the messages of version 2; the number changes with the share rule of ADR 0177, so that a build with the previous consensus rules is
///   refused at the handshake. This build speaks version 3 only.
pub const SYNC_PROTOCOL_VERSION: u32 = 3;

/// The identifier of the sync protocol of the network with this chain id: `/swanomaly/<chain_id>/sync/<SYNC_PROTOCOL_VERSION>`.
#[must_use]
pub fn sync_protocol_name(chain_id: u32) -> String {
    format!("/swanomaly/{chain_id}/sync/{SYNC_PROTOCOL_VERSION}")
}

/// Blocks per sync response, and their total size, kept well under the codec limit.
pub const SYNC_MAX_BLOCKS: u32 = 32;
/// Raw bytes per sync response.
pub const SYNC_MAX_BYTES: usize = 4_000_000;
/// Headers per sync response.
pub const SYNC_MAX_HEADERS: u32 = 2_000;
/// Outbound peers allowed per network group (/16 in IPv4, /32 in IPv6), §6.17.
pub const MAX_OUTBOUND_PER_GROUP: usize = 2;

/// Default number of inbound peers accepted from one public address (shared hosting and NAT put several honest
/// miners behind one address, so the cap is not 1).
pub const DEFAULT_INBOUND_PER_ADDRESS: usize = 8;
/// Largest gossip message: a 2 MB block plus framing.
const MAX_TRANSMIT: usize = 2_200_000;

/// Gossip messages queued for one connection; the rest are dropped for that peer. At most about 64 blocks of
/// 2.2 MB (about 140 MB) if a peer stalls, far less in practice: blocks come every 120 s and transactions are small.
const CONNECTION_QUEUE_LEN: usize = 64;
/// Period at which a node dials again the bootnodes it is not connected to, and its DNS seeds when it has no peer at all. Until 2026-12-19 they were
/// dialled once at start and then only through the Kademlia bootstrap (every 300 s): when the producer went away and came back, the followers stayed
/// connected to each other, as stale as one another, and nobody dialled the producer for minutes (chaos exercise C2). A shorter period in the unit tests.
#[cfg(not(test))]
const REDIAL_EVERY: Duration = Duration::from_secs(10);
#[cfg(test)]
const REDIAL_EVERY: Duration = Duration::from_secs(1);

/// Sync requests.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SyncRequest {
    /// The peer's genesis and tip.
    Status,
    /// Best-chain blocks from a height.
    Blocks {
        /// First height.
        from_height: u64,
        /// At most [`SYNC_MAX_BLOCKS`].
        count: u32,
    },
    /// Best-chain headers from a height (headers-first sync).
    Headers {
        /// First height.
        from_height: u64,
        /// At most [`SYNC_MAX_HEADERS`].
        count: u32,
    },
    /// Blocks by hash (parallel body download, compact-block fallback).
    BlocksByHash {
        /// At most [`SYNC_MAX_BLOCKS`] hashes.
        hashes: Vec<[u8; 32]>,
    },
    /// The state snapshots the peer can serve (§6.18 fast sync).
    SnapshotList,
    /// One chunk of a snapshot file.
    SnapshotChunk {
        /// Snapshot height.
        height: u64,
        /// Chunk index, from 0.
        index: u32,
    },
}

/// Bytes per snapshot chunk.
pub const SNAPSHOT_CHUNK: usize = 1_000_000;

/// A snapshot a peer can serve. Everything here is untrusted until the rebuilt state matches
/// the `state_root` of the header the syncing node trusts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnapshotOffer {
    /// Height of the snapshot block.
    pub height: u64,
    /// Its hash.
    pub block_hash: [u8; 32],
    /// Its state root.
    pub state_root: [u8; 32],
    /// File size in bytes.
    pub size: u64,
    /// `H("swanomaly/v1/snapshot-chunk", chunk)` of every [`SNAPSHOT_CHUNK`]-byte chunk.
    pub chunk_hashes: Vec<[u8; 32]>,
}

/// Sync responses.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SyncResponse {
    /// Genesis, tip and the cumulative work of the tip.
    Status {
        /// Genesis hash.
        genesis: [u8; 32],
        /// Tip height.
        height: u64,
        /// Tip hash.
        tip: [u8; 32],
        /// Cumulative work of the tip (the sum of `floor(2^(L / 65,536))` over the blocks of the branch, genesis included), as a 256-bit
        /// big-endian integer. This, not the height, is what fork choice compares (§6.9): a peer is ahead when its work is greater than ours.
        /// Added with version 2 of the sync protocol ([`SYNC_PROTOCOL_VERSION`]).
        tip_work: [u8; 32],
    },
    /// Borsh-encoded blocks in height order.
    Blocks(Vec<Vec<u8>>),
    /// Borsh-encoded headers in height order.
    Headers(Vec<Vec<u8>>),
    /// Snapshots the peer serves.
    Snapshots(Vec<SnapshotOffer>),
    /// A snapshot chunk; empty when the peer does not have it.
    Chunk {
        /// Snapshot height.
        height: u64,
        /// Chunk index.
        index: u32,
        /// The bytes.
        data: Vec<u8>,
    },
}

/// Network settings.
#[derive(Debug, Clone)]
pub struct P2pConfig {
    /// Chain id (namespaces every protocol and topic).
    pub chain_id: u32,
    /// Node identity.
    pub keypair: Keypair,
    /// Listen addresses.
    pub listen: Vec<Multiaddr>,
    /// Bootnodes, with their `/p2p/<peer id>` suffix.
    pub bootnodes: Vec<Multiaddr>,
    /// Addresses resolved from DNS seeds (no peer id; learnt on connection).
    pub seeds: Vec<Multiaddr>,
    /// Inbound connection limit (125). Connections of the peers named in `bootnodes` (with their `/p2p/` id) are accepted
    /// beyond it and are not counted.
    pub max_inbound: u32,
    /// Outbound connection limit (50).
    pub max_outbound: u32,
    /// Connections kept with one peer (2: TCP and QUIC). The node a miner runs for itself keeps 1, so that it takes one inbound
    /// place on each node it reaches, not two.
    pub max_per_peer: u32,
    /// Ask the home router (`UPnP`) to forward the listen ports to this node. Never on unless the operator or the user asked.
    pub upnp: bool,
    /// The user forwards this port on the router by hand: announce the public address the peers see, with this port.
    pub announce_port: Option<u16>,
    /// Inbound peers allowed from one public address: a full IPv4 address, or a /64 in IPv6 (default 8).
    /// Loopback and private addresses are not limited, so local devnets are not.
    pub max_inbound_per_address: usize,
    /// Whether what this node publishes itself (its blocks, the transactions and shares given to its RPC) goes to every peer at
    /// once (true, the default) or only to its mesh peers, the others being told of it and asking. Relayed messages always go the
    /// second way. False spares upload on a node with many peers and delays, or loses, delivery to those outside the mesh.
    pub flood_publish: bool,
    /// IP-to-AS map: outbound groups by autonomous system when it covers the address.
    pub asmap: Option<Arc<asmap::AsMap>>,
    /// Where the addresses this node dialled with success are kept, so that a restart can rejoin when no seed answers. They are
    /// dialled in addition to the boot nodes and seeds, never instead of them. `None` keeps nothing.
    pub peer_file: Option<std::path::PathBuf>,
}

impl P2pConfig {
    /// Appendix A.8 limits.
    #[must_use]
    pub fn new(chain_id: u32, keypair: Keypair) -> P2pConfig {
        P2pConfig {
            chain_id,
            keypair,
            listen: Vec::new(),
            bootnodes: Vec::new(),
            seeds: Vec::new(),
            max_inbound: 125,
            max_outbound: 50,
            max_per_peer: 2,
            upnp: false,
            announce_port: None,
            max_inbound_per_address: DEFAULT_INBOUND_PER_ADDRESS,
            flood_publish: true,
            asmap: None,
            peer_file: None,
        }
    }
}

/// How many peer addresses a peer file holds.
pub const REMEMBERED_PEERS: usize = 32;

/// The addresses of a peer file, one multiaddr per line; a missing file or an unreadable line gives nothing.
fn read_peer_file(path: &std::path::Path) -> Vec<Multiaddr> {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    text.lines().filter_map(|l| l.trim().parse().ok()).take(REMEMBERED_PEERS).collect()
}

/// Puts the address of `peer` at the head of the list (one address per peer, [`REMEMBERED_PEERS`] at most) and writes the file.
fn remember_peer(path: &std::path::Path, known: &mut Vec<Multiaddr>, peer: PeerId, address: &Multiaddr) {
    use libp2p::multiaddr::Protocol;
    let mut full = address.clone();
    if !matches!(full.iter().last(), Some(Protocol::P2p(_))) {
        full.push(Protocol::P2p(peer));
    }
    if known.first() == Some(&full) {
        return;
    }
    known.retain(|a| !matches!(a.iter().last(), Some(Protocol::P2p(p)) if p == peer));
    known.insert(0, full);
    known.truncate(REMEMBERED_PEERS);
    write_peer_file(path, known);
}

fn write_peer_file(path: &std::path::Path, known: &[Multiaddr]) {
    let text: String = known.iter().map(|a| a.to_string() + "\n").collect();
    let tmp = path.with_extension("tmp");
    if let Err(e) = std::fs::write(&tmp, text).and_then(|()| std::fs::rename(&tmp, path)) {
        tracing::debug!(error = %e, "peer file not written");
    }
}

/// Whether an address that a peer announces about itself may be kept for later: TCP or QUIC on a public IP address (on loopback too
/// with `loopback`, for the tests, which have nothing else).
fn may_keep(address: &Multiaddr, loopback: bool) -> bool {
    use libp2p::multiaddr::Protocol;
    let mut parts = address.iter();
    let public = match parts.next() {
        Some(Protocol::Ip4(ip)) => {
            let shared = ip.octets()[0] == 100 && (64..128).contains(&ip.octets()[1]);
            let local = ip.is_private()
                || ip.is_link_local()
                || ip.is_unspecified()
                || ip.is_broadcast()
                || ip.is_multicast()
                || shared;
            if ip.is_loopback() { loopback } else { !local }
        }
        Some(Protocol::Ip6(ip)) => {
            let local = ip.is_unspecified() || ip.is_multicast() || ip.is_unicast_link_local() || ip.is_unique_local();
            if ip.is_loopback() { loopback } else { !local }
        }
        _ => false,
    };
    public && matches!(parts.next(), Some(Protocol::Tcp(_) | Protocol::Udp(_)))
}

/// The IP address a multiaddr starts with.
fn ip_of(address: &Multiaddr) -> Option<std::net::IpAddr> {
    match address.iter().next() {
        Some(libp2p::multiaddr::Protocol::Ip4(ip)) => Some(ip.into()),
        Some(libp2p::multiaddr::Protocol::Ip6(ip)) => Some(ip.into()),
        _ => None,
    }
}

/// The address to keep for a peer, out of those it announces: one that may be kept and names the very host its connection comes from,
/// so that a peer cannot make this node keep somebody else's address.
fn address_to_keep<'a>(announced: &'a [Multiaddr], seen: &Multiaddr, loopback: bool) -> Option<&'a Multiaddr> {
    announced.iter().find(|a| may_keep(a, loopback) && a.iter().next() == seen.iter().next())
}

/// Keeps an address that `peer` announces behind every address this node has reached itself, and only while there is room, so that a
/// restart, or a node left alone, can also try the peers that only ever dialled it. One per peer and one per host (several identities on one
/// machine take one place; loopback aside); a reached address is never pushed out, and pushes these out first.
fn note_peer(path: &std::path::Path, known: &mut Vec<Multiaddr>, peer: PeerId, address: &Multiaddr) {
    use libp2p::multiaddr::Protocol;
    let host = |a: &Multiaddr| {
        a.iter()
            .next()
            .filter(|p| {
                !matches!(p, Protocol::Ip4(ip) if ip.is_loopback())
                    && !matches!(p, Protocol::Ip6(ip) if ip.is_loopback())
            })
            .map(|p| p.to_string())
    };
    let new_host = host(address);
    let kept = known.iter().any(|a| {
        matches!(a.iter().last(), Some(Protocol::P2p(p)) if p == peer) || (new_host.is_some() && host(a) == new_host)
    });
    if kept || known.len() >= REMEMBERED_PEERS {
        return;
    }
    let mut full = address.clone();
    if !matches!(full.iter().last(), Some(Protocol::P2p(_))) {
        full.push(Protocol::P2p(peer));
    }
    known.push(full);
    write_peer_file(path, known);
}

/// Longest share taken from the network: a share is a fixed-size record of about 300 bytes (ADR 0139), far below this.
pub const MAX_SHARE_BYTES: usize = 1_024;

/// What became of an event offered to the node.
#[derive(Debug, PartialEq, Eq)]
enum Delivery {
    Sent,
    /// The node's queue is full: the event is dropped (with the id of a request whose answer will never come).
    Dropped(Option<u64>),
    /// The node is gone.
    Closed,
}

/// Hands an event to the node without ever waiting for room. The node answers us through a queue of its own, and a node that waits to send us a
/// command while we wait to send it an event, with both queues full, would stop for ever (review 2026-12-19, M4): a full queue drops the event,
/// which the sync and the gossip already survive (a request times out, a message is not relayed).
/// Shares never take more than half of the queue: the rest stays for blocks, transactions, sync and peers.
fn deliver(tx: &mpsc::Sender<Event>, event: Event) -> Delivery {
    if matches!(event, Event::Share { .. }) && tx.capacity() <= tx.max_capacity() / 2 {
        tracing::debug!("the node's event queue is filling: a share is left aside");
        return Delivery::Dropped(None);
    }
    let id = if let Event::Request { id, .. } = &event { Some(*id) } else { None };
    match tx.try_send(event) {
        Ok(()) => Delivery::Sent,
        Err(mpsc::error::TrySendError::Full(_)) => {
            tracing::warn!("the node's event queue is full: an event is dropped");
            Delivery::Dropped(id)
        }
        Err(mpsc::error::TrySendError::Closed(_)) => Delivery::Closed,
    }
}

/// Instructions from the node.
#[derive(Debug)]
pub enum Command {
    /// Gossip a block.
    PublishBlock(Vec<u8>),
    /// Gossip a transaction.
    PublishTransaction(Vec<u8>),
    /// Gossip a share (a template, a nonce and the trace digest it replays to, ADR 0139).
    PublishShare(Vec<u8>),
    /// Verdict on a received gossip message: accepted messages propagate, rejected ones do not
    /// and lower the sender's score.
    Validate {
        /// Message.
        id: MessageId,
        /// Peer it came from.
        from: PeerId,
        /// Verdict.
        accept: bool,
    },
    /// Send a sync request.
    Request {
        /// Peer.
        peer: PeerId,
        /// Request.
        request: SyncRequest,
    },
    /// Answer an inbound request.
    Respond {
        /// Id from [`Event::Request`].
        id: u64,
        /// Response.
        response: SyncResponse,
    },
    /// Neither propagate nor penalise a gossip message (a compact block that cannot be rebuilt yet).
    Ignore {
        /// Message.
        id: MessageId,
        /// Peer it came from.
        from: PeerId,
    },
    /// Ban a peer (invalid evidence, §6.10) and disconnect it.
    Ban(PeerId),
    /// Dial an address.
    Dial(Multiaddr),
    /// Stop listening, so that the router removes the forwarding, then answer and end. Sent when a node that asked to be
    /// reachable stops.
    CloseRouter(oneshot::Sender<()>),
}

/// Notifications to the node.
#[derive(Debug)]
pub enum Event {
    /// Listening on an address.
    Listening(Multiaddr),
    /// First connection to a peer.
    Connected(PeerId),
    /// Last connection to a peer closed.
    Disconnected(PeerId),
    /// A gossiped block awaiting validation.
    Block {
        /// Message id.
        id: MessageId,
        /// Sender.
        from: PeerId,
        /// Borsh bytes.
        data: Vec<u8>,
    },
    /// A gossiped share awaiting validation.
    Share {
        /// Message id.
        id: MessageId,
        /// Sender.
        from: PeerId,
        /// The address its connection comes from, when it is an IP address.
        source: Option<std::net::IpAddr>,
        /// Borsh bytes.
        data: Vec<u8>,
    },
    /// A gossiped transaction awaiting validation.
    Transaction {
        /// Message id.
        id: MessageId,
        /// Sender.
        from: PeerId,
        /// Borsh bytes.
        data: Vec<u8>,
    },
    /// An inbound sync request; answer with [`Command::Respond`].
    Request {
        /// Request id.
        id: u64,
        /// Peer.
        peer: PeerId,
        /// Request.
        request: SyncRequest,
    },
    /// A sync response.
    Response {
        /// Peer.
        peer: PeerId,
        /// Response.
        response: SyncResponse,
    },
    /// A sync request failed.
    RequestFailed {
        /// Peer.
        peer: PeerId,
    },
}

/// Where a node that asked to be reachable ([`P2pConfig::upnp`], [`P2pConfig::announce_port`]) stands.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Reach {
    /// Not asked for.
    #[default]
    Off,
    /// Looking for the router, or waiting for peers to say which public address they see.
    Searching,
    /// No router that accepts `UPnP` requests answered.
    NoRouter,
    /// The router itself has no public address (the provider shares one between subscribers): nobody can reach this node.
    SharedAddress,
    /// The router forwards the port (or the public address is announced); no node from outside has connected yet.
    Opened,
    /// A node on a public address has connected to this one: it is reachable.
    Confirmed,
    /// The router stopped forwarding the port, or refused it.
    Closed,
}

impl Reach {
    /// The word of the status lines.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Reach::Off => "off",
            Reach::Searching => "searching",
            Reach::NoRouter => "no_router",
            Reach::SharedAddress => "shared_address",
            Reach::Opened => "opened",
            Reach::Confirmed => "confirmed",
            Reach::Closed => "closed",
        }
    }
}

/// How long the router is given to remove the forwarding when the node stops.
const ROUTER_CLOSE_WAIT: Duration = Duration::from_secs(3);

/// The IPv4 address of a multiaddr, when it is one anybody on the internet can reach.
#[must_use]
pub fn public_ip4(address: &Multiaddr) -> Option<std::net::Ipv4Addr> {
    address.iter().find_map(|p| match p {
        libp2p::multiaddr::Protocol::Ip4(ip) => {
            let shared = ip.octets()[0] == 100 && (64..128).contains(&ip.octets()[1]);
            let local = ip.is_private() || ip.is_loopback() || ip.is_link_local() || ip.is_unspecified();
            (!(local || shared || ip.is_broadcast() || ip.is_multicast())).then_some(ip)
        }
        _ => None,
    })
}

/// Peers that must see the same public address before it is announced: one peer alone could name any address.
const ANNOUNCE_WITNESSES: usize = 2;

/// The public addresses the peers say they see this node at, for a port forwarded by hand.
#[derive(Debug, Default)]
struct Witnesses {
    seen: BTreeMap<std::net::Ipv4Addr, std::collections::BTreeSet<PeerId>>,
}

impl Witnesses {
    /// Notes that `peer` sees this node at `ip`; true once, when enough distinct peers agree.
    fn note(&mut self, ip: std::net::Ipv4Addr, peer: PeerId) -> bool {
        // A handful of addresses is plenty for one home connection: later claims are ignored.
        if self.seen.len() >= 8 && !self.seen.contains_key(&ip) {
            return false;
        }
        let peers = self.seen.entry(ip).or_default();
        peers.len() < ANNOUNCE_WITNESSES && peers.insert(peer) && peers.len() == ANNOUNCE_WITNESSES
    }
}

/// Network failures at start-up.
#[derive(Debug, thiserror::Error)]
pub enum P2pError {
    /// Swarm construction failed.
    #[error("p2p setup: {0}")]
    Setup(String),
}

fn setup(e: impl std::fmt::Display) -> P2pError {
    P2pError::Setup(e.to_string())
}

mod behaviour {
    // The derive matches on the uninhabited events of the connection-limit and block-list
    // behaviours, which rustc reports as unreachable code inside the generated impl.
    #![allow(unreachable_code)]

    use super::{SyncRequest, SyncResponse};
    use libp2p::swarm::NetworkBehaviour;
    use libp2p::swarm::behaviour::toggle::Toggle;
    use libp2p::{allow_block_list, connection_limits, gossipsub, identify, kad, ping, request_response, upnp};

    #[derive(NetworkBehaviour)]
    pub(crate) struct Behaviour {
        pub(crate) limits: connection_limits::Behaviour,
        pub(crate) blocked: allow_block_list::Behaviour<allow_block_list::BlockedPeers>,
        pub(crate) gossip: gossipsub::Behaviour,
        pub(crate) kad: kad::Behaviour<kad::store::MemoryStore>,
        pub(crate) identify: identify::Behaviour,
        pub(crate) ping: ping::Behaviour,
        pub(crate) sync: request_response::cbor::Behaviour<SyncRequest, SyncResponse>,
        pub(crate) upnp: Toggle<upnp::tokio::Behaviour>,
    }
}

use behaviour::{Behaviour, BehaviourEvent};

/// Channels to the running swarm.
#[derive(Debug)]
pub struct P2pHandle {
    /// Commands to the swarm.
    pub commands: mpsc::Sender<Command>,
    /// Events from the swarm.
    pub events: mpsc::Receiver<Event>,
    /// This node's peer id.
    pub peer_id: PeerId,
    /// Where the request to be reachable stands.
    pub reach: watch::Receiver<Reach>,
}

/// Key of the remote address of an inbound connection for the per-address cap: the IPv4 address, or the /64 of an
/// IPv6 address (one subscriber usually holds a whole /64). Loopback, private and link-local addresses have none.
#[must_use]
pub fn inbound_address_key(address: &Multiaddr) -> Option<Vec<u8>> {
    address.iter().find_map(|p| match p {
        libp2p::multiaddr::Protocol::Ip4(ip) if !(ip.is_loopback() || ip.is_private() || ip.is_link_local()) => {
            Some(ip.octets().to_vec())
        }
        libp2p::multiaddr::Protocol::Ip6(ip)
            if !(ip.is_loopback() || ip.is_unicast_link_local() || ip.is_unique_local()) =>
        {
            Some(ip.octets()[..8].to_vec())
        }
        _ => None,
    })
}

/// Counts inbound peers per remote address and refuses the one over the cap.
#[derive(Debug, Default)]
pub struct InboundLimiter {
    cap: usize,
    by_address: BTreeMap<Vec<u8>, std::collections::BTreeSet<PeerId>>,
}

impl InboundLimiter {
    /// A limiter allowing `cap` distinct peers per address.
    #[must_use]
    pub fn new(cap: usize) -> InboundLimiter {
        InboundLimiter { cap, by_address: BTreeMap::new() }
    }

    /// Records `peer` at `key`; false when the address already holds `cap` other peers.
    pub fn admit(&mut self, key: Vec<u8>, peer: PeerId) -> bool {
        let members = self.by_address.entry(key).or_default();
        if members.len() >= self.cap && !members.contains(&peer) {
            return false;
        }
        members.insert(peer);
        true
    }

    /// Forgets `peer` everywhere.
    pub fn remove(&mut self, peer: &PeerId) {
        self.by_address.retain(|_, members| {
            members.remove(peer);
            !members.is_empty()
        });
    }
}

/// Network group of a public address: its /16 in IPv4 or /32 in IPv6. Loopback, private and
/// link-local addresses have no group, so local devnets are not limited.
#[must_use]
pub fn network_group(address: &Multiaddr) -> Option<Vec<u8>> {
    network_group_with(address, None)
}

/// Network group with an AS map: the autonomous system when the map covers the address,
/// otherwise the /16 or /32 (§6.17).
#[must_use]
pub fn network_group_with(address: &Multiaddr, asmap: Option<&asmap::AsMap>) -> Option<Vec<u8>> {
    let by_as =
        |ip: std::net::IpAddr| asmap.and_then(|m| m.lookup(ip)).map(|asn| [&b"a"[..], &asn.to_be_bytes()].concat());
    address.iter().find_map(|p| match p {
        libp2p::multiaddr::Protocol::Ip4(ip) if !(ip.is_loopback() || ip.is_private() || ip.is_link_local()) => {
            Some(by_as(ip.into()).unwrap_or_else(|| vec![4, ip.octets()[0], ip.octets()[1]]))
        }
        libp2p::multiaddr::Protocol::Ip6(ip)
            if !(ip.is_loopback() || ip.is_unicast_link_local() || ip.is_unique_local()) =>
        {
            let o = ip.octets();
            Some(by_as(ip.into()).unwrap_or_else(|| vec![6, o[0], o[1], o[2], o[3]]))
        }
        _ => None,
    })
}

fn protocol(name: String) -> Result<StreamProtocol, P2pError> {
    StreamProtocol::try_from_owned(name).map_err(setup)
}

/// The port is forwarded or the address announced; a node already confirmed from outside stays so.
fn opened(reach: &watch::Sender<Reach>) {
    reach.send_if_modified(|r| {
        let next = if *r == Reach::Confirmed { Reach::Confirmed } else { Reach::Opened };
        std::mem::replace(r, next) != next
    });
}

/// Starts the swarm in a background task.
#[allow(clippy::too_many_lines, reason = "one swarm set-up and one select loop, kept together for readability")]
pub fn spawn(config: P2pConfig) -> Result<P2pHandle, P2pError> {
    let chain = config.chain_id;
    let flood_publish = config.flood_publish;
    let kad_protocol = protocol(format!("/swanomaly/{chain}/kad/1.0.0"))?;
    let sync_protocol = protocol(sync_protocol_name(chain))?;
    let upnp_on = config.upnp;
    let limits = connection_limits::ConnectionLimits::default()
        .with_max_established_incoming(Some(config.max_inbound))
        .with_max_established_outgoing(Some(config.max_outbound))
        .with_max_established_per_peer(Some(config.max_per_peer));

    let mut swarm = SwarmBuilder::with_existing_identity(config.keypair)
        .with_tokio()
        .with_tcp(tcp::Config::default(), noise::Config::new, yamux::Config::default)
        .map_err(setup)?
        .with_quic()
        .with_dns()
        .map_err(setup)?
        .with_behaviour(|key| -> Result<Behaviour, Box<dyn std::error::Error + Send + Sync>> {
            let peer_id = key.public().to_peer_id();
            let gossip_config = gossipsub::ConfigBuilder::default()
                .validation_mode(ValidationMode::Strict)
                .validate_messages()
                .max_transmit_size(MAX_TRANSMIT)
                .heartbeat_interval(Duration::from_secs(1))
                .flood_publish(flood_publish)
                // A peer that stops reading must cost a bounded amount of memory: the library default of 5,000 queued
                // messages per connection let a stalled peer hold about everything sent to it (hardening item 6).
                .connection_handler_queue_len(CONNECTION_QUEUE_LEN)
                .message_id_fn(|m: &gossipsub::Message| {
                    MessageId::from(blake3::hash(&m.data).as_bytes()[..20].to_vec())
                })
                .build()?;
            let gossip = gossipsub::Behaviour::new(MessageAuthenticity::Signed(key.clone()), gossip_config)?;
            let mut kad = kad::Behaviour::with_config(
                peer_id,
                kad::store::MemoryStore::new(peer_id),
                kad::Config::new(kad_protocol.clone()),
            );
            kad.set_mode(Some(kad::Mode::Server));
            Ok(Behaviour {
                limits: connection_limits::Behaviour::new(limits),
                blocked: allow_block_list::Behaviour::default(),
                gossip,
                kad,
                identify: identify::Behaviour::new(identify::Config::new("/swanomaly/1.0.0".into(), key.public())),
                ping: ping::Behaviour::default(),
                sync: request_response::cbor::Behaviour::new(
                    [(sync_protocol.clone(), ProtocolSupport::Full)],
                    request_response::Config::default().with_request_timeout(Duration::from_secs(30)),
                ),
                // Absent unless asked for: no request ever reaches a router without it.
                upnp: Toggle::from(upnp_on.then(upnp::tokio::Behaviour::default)),
            })
        })
        .map_err(setup)?
        .with_swarm_config(|c| c.with_idle_connection_timeout(Duration::from_secs(120)))
        .build();

    let blocks = IdentTopic::new(format!("/swanomaly/{chain}/blocks/1"));
    let txs = IdentTopic::new(format!("/swanomaly/{chain}/txs/1"));
    let shares = IdentTopic::new(format!("/swanomaly/{chain}/shares/1"));
    swarm.behaviour_mut().gossip.subscribe(&blocks).map_err(setup)?;
    swarm.behaviour_mut().gossip.subscribe(&txs).map_err(setup)?;
    swarm.behaviour_mut().gossip.subscribe(&shares).map_err(setup)?;
    let mut listeners = Vec::new();
    for addr in config.listen {
        listeners.push(swarm.listen_on(addr).map_err(setup)?);
    }
    let announce_port = config.announce_port;
    let wants_reach = upnp_on || announce_port.is_some();
    let (reach_tx, reach) = watch::channel(if wants_reach { Reach::Searching } else { Reach::Off });
    // Kept for the redial below (the loops that follow take the lists).
    let redial_bootnodes: Vec<(PeerId, Multiaddr)> = config
        .bootnodes
        .iter()
        .filter_map(|a| match a.iter().last() {
            Some(libp2p::multiaddr::Protocol::P2p(peer)) => Some((peer, a.clone())),
            _ => None,
        })
        .collect();
    let peer_file = config.peer_file;
    let mut known = peer_file.as_deref().map_or_else(Vec::new, read_peer_file);
    // The kept addresses are dialled like seeds: at start, and again while there is no peer.
    let seeds: Vec<Multiaddr> = config.seeds.iter().chain(&known).cloned().collect();
    let redial_seeds = seeds.clone();
    // The DNS seeds stand behind the configured boot nodes: with boot nodes they are not dialled at start, only by the redial below,
    // once no peer is connected. A node whose boot nodes are all down still joins the network.
    let seeds = if config.bootnodes.is_empty() { seeds } else { known.clone() };
    for addr in config.bootnodes {
        if let Some(libp2p::multiaddr::Protocol::P2p(peer)) = addr.iter().last() {
            swarm.behaviour_mut().kad.add_address(&peer, addr.clone());
            // A configured boot node is never refused for lack of room, in either direction: entry nodes that list each
            // other find each other again after a restart, however many home nodes hold their slots. Not for a node that keeps one
            // connection per peer (a miner's own node): the bypass also lifts that limit, and it would take two places on an
            // entry node.
            if config.max_per_peer > 1 {
                swarm.behaviour_mut().limits.bypass_peer_id(&peer);
            }
        }
        swarm.dial(addr).map_err(setup)?;
    }
    for addr in seeds {
        if let Err(e) = swarm.dial(addr) {
            tracing::debug!(error = %e, "seed dial failed");
        }
    }
    let asmap = config.asmap;
    let mut inbound = InboundLimiter::new(config.max_inbound_per_address);

    let peer_id = *swarm.local_peer_id();
    let mut witnesses = Witnesses::default();
    let (cmd_tx, mut cmd_rx) = mpsc::channel::<Command>(1_024);
    let (ev_tx, ev_rx) = mpsc::channel::<Event>(1_024);
    tokio::spawn(async move {
        let mut pending: BTreeMap<u64, request_response::ResponseChannel<SyncResponse>> = BTreeMap::new();
        let mut groups: BTreeMap<Vec<u8>, std::collections::BTreeSet<PeerId>> = BTreeMap::new();
        let mut next_id = 0u64;
        // Where each connected peer is reached from.
        let mut remote: BTreeMap<PeerId, Multiaddr> = BTreeMap::new();
        let mut bootstrap = tokio::time::interval(Duration::from_secs(300));
        let mut redial = tokio::time::interval_at(tokio::time::Instant::now() + REDIAL_EVERY, REDIAL_EVERY);
        loop {
            tokio::select! {
                cmd = cmd_rx.recv() => {
                    let Some(cmd) = cmd else { break };
                    let b = swarm.behaviour_mut();
                    match cmd {
                        Command::PublishBlock(data) => {
                            if let Err(e) = b.gossip.publish(blocks.clone(), data) {
                                tracing::debug!(error = %e, "block not published");
                            }
                        }
                        Command::PublishTransaction(data) => {
                            if let Err(e) = b.gossip.publish(txs.clone(), data) {
                                tracing::debug!(error = %e, "transaction not published");
                            }
                        }
                        Command::PublishShare(data) => {
                            if let Err(e) = b.gossip.publish(shares.clone(), data) {
                                tracing::debug!(error = %e, "share not published");
                            }
                        }
                        Command::Validate { id, from, accept } => {
                            let verdict = if accept { MessageAcceptance::Accept } else { MessageAcceptance::Reject };
                            let _ = b.gossip.report_message_validation_result(&id, &from, verdict);
                        }
                        Command::Ignore { id, from } => {
                            let _ = b.gossip.report_message_validation_result(&id, &from, MessageAcceptance::Ignore);
                        }
                        Command::Request { peer, request } => {
                            b.sync.send_request(&peer, request);
                        }
                        Command::Respond { id, response } => {
                            if let Some(channel) = pending.remove(&id) {
                                let _ = b.sync.send_response(channel, response);
                            }
                        }
                        Command::Ban(peer) => {
                            b.blocked.block_peer(peer);
                            tracing::warn!(%peer, "peer banned");
                        }
                        Command::Dial(addr) => {
                            if let Err(e) = swarm.dial(addr) {
                                tracing::debug!(error = %e, "dial failed");
                            }
                        }
                        Command::CloseRouter(done) => {
                            for id in listeners.drain(..) {
                                swarm.remove_listener(id);
                            }
                            // The swarm is polled on so that the removal request leaves.
                            let _ = tokio::time::timeout(ROUTER_CLOSE_WAIT, async {
                                loop {
                                    swarm.select_next_some().await;
                                }
                            })
                            .await;
                            let _ = done.send(());
                            break;
                        }
                    }
                }
                event = swarm.select_next_some() => {
                    let out = match event {
                        SwarmEvent::NewListenAddr { address, .. } => Some(Event::Listening(address)),
                        SwarmEvent::ConnectionEstablished { peer_id, num_established, endpoint, .. } => {
                            // Outbound peers spread across network groups (§6.17, eclipse resistance).
                            let group = match &endpoint {
                                libp2p::core::ConnectedPoint::Dialer { address, .. } => {
                                    // Seeds are dialled without a peer id: Kademlia learns them here.
                                    swarm.behaviour_mut().kad.add_address(&peer_id, address.clone());
                                    network_group_with(address, asmap.as_deref())
                                }
                                libp2p::core::ConnectedPoint::Listener { send_back_addr, .. } => {
                                    if let Some(key) = inbound_address_key(send_back_addr)
                                        && !redial_bootnodes.iter().any(|(p, _)| *p == peer_id)
                                        && !inbound.admit(key, peer_id)
                                    {
                                        tracing::debug!(%peer_id, "too many inbound peers from this address");
                                        let _ = swarm.disconnect_peer_id(peer_id);
                                        continue;
                                    }
                                    None
                                }
                            };
                            if let Some(g) = group {
                                let members = groups.entry(g).or_default();
                                if members.len() >= MAX_OUTBOUND_PER_GROUP && !members.contains(&peer_id) {
                                    tracing::debug!(%peer_id, "outbound network group full");
                                    let _ = swarm.disconnect_peer_id(peer_id);
                                    continue;
                                }
                                members.insert(peer_id);
                            }
                            if wants_reach
                                && let libp2p::core::ConnectedPoint::Listener { send_back_addr, .. } = &endpoint
                                && public_ip4(send_back_addr).is_some()
                            {
                                reach_tx.send_if_modified(|r| std::mem::replace(r, Reach::Confirmed) != Reach::Confirmed);
                            }
                            remote.insert(peer_id, endpoint.get_remote_address().clone());
                            // Only an address this node dialled itself: an inbound one carries a passing port.
                            if let (Some(path), libp2p::core::ConnectedPoint::Dialer { address, .. }) = (&peer_file, &endpoint) {
                                remember_peer(path, &mut known, peer_id, address);
                            }
                            (num_established.get() == 1).then_some(Event::Connected(peer_id))
                        }
                        SwarmEvent::ConnectionClosed { peer_id, num_established: 0, .. } => {
                            for members in groups.values_mut() {
                                members.remove(&peer_id);
                            }
                            inbound.remove(&peer_id);
                            remote.remove(&peer_id);
                            Some(Event::Disconnected(peer_id))
                        }
                        SwarmEvent::Behaviour(BehaviourEvent::Gossip(gossipsub::Event::Message {
                            propagation_source, message_id, message,
                        })) => {
                            if message.topic == blocks.hash() {
                                Some(Event::Block { id: message_id, from: propagation_source, data: message.data })
                            } else if message.topic == shares.hash() {
                                if message.data.len() > MAX_SHARE_BYTES {
                                    let _ = swarm.behaviour_mut().gossip.report_message_validation_result(
                                        &message_id,
                                        &propagation_source,
                                        MessageAcceptance::Reject,
                                    );
                                    continue;
                                }
                                let source = remote.get(&propagation_source).and_then(ip_of);
                                Some(Event::Share { id: message_id, from: propagation_source, source, data: message.data })
                            } else if message.topic == txs.hash() {
                                Some(Event::Transaction { id: message_id, from: propagation_source, data: message.data })
                            } else {
                                None
                            }
                        }
                        SwarmEvent::Behaviour(BehaviourEvent::Identify(identify::Event::Received { peer_id, info, .. })) => {
                            if let Some(path) = &peer_file
                                && let Some(seen) = remote.get(&peer_id)
                                && let Some(address) = address_to_keep(&info.listen_addrs, seen, cfg!(test))
                            {
                                note_peer(path, &mut known, peer_id, address);
                            }
                            for addr in info.listen_addrs {
                                swarm.behaviour_mut().kad.add_address(&peer_id, addr);
                            }
                            // A port forwarded by hand: nothing tells this node its public address but its peers.
                            if let Some(port) = announce_port
                                && let Some(ip) = public_ip4(&info.observed_addr)
                                && witnesses.note(ip, peer_id)
                            {
                                for text in [format!("/ip4/{ip}/tcp/{port}"), format!("/ip4/{ip}/udp/{port}/quic-v1")] {
                                    if let Ok(address) = text.parse() {
                                        swarm.add_external_address(address);
                                    }
                                }
                                tracing::info!(%ip, port, "announcing the public address the peers see");
                                opened(&reach_tx);
                            }
                            None
                        }
                        SwarmEvent::Behaviour(BehaviourEvent::Upnp(event)) => {
                            match event {
                                upnp::Event::NewExternalAddr { external_addr, .. } => {
                                    tracing::info!(address = %external_addr, "the router forwards the peer-to-peer port");
                                    opened(&reach_tx);
                                }
                                upnp::Event::ExpiredExternalAddr { external_addr, .. } => {
                                    tracing::warn!(address = %external_addr, "the router no longer forwards the port");
                                    reach_tx.send_modify(|r| *r = Reach::Closed);
                                }
                                upnp::Event::GatewayNotFound => {
                                    tracing::warn!("no router accepts UPnP requests: this node stays unreachable");
                                    reach_tx.send_modify(|r| *r = Reach::NoRouter);
                                }
                                upnp::Event::NonRoutableGateway => {
                                    tracing::warn!("the router has no public address: this node stays unreachable");
                                    reach_tx.send_modify(|r| *r = Reach::SharedAddress);
                                }
                            }
                            None
                        }
                        SwarmEvent::Behaviour(BehaviourEvent::Sync(request_response::Event::Message { peer, message, .. })) => {
                            match message {
                                request_response::Message::Request { request, channel, .. } => {
                                    next_id += 1;
                                    pending.insert(next_id, channel);
                                    Some(Event::Request { id: next_id, peer, request })
                                }
                                request_response::Message::Response { response, .. } => Some(Event::Response { peer, response }),
                            }
                        }
                        SwarmEvent::Behaviour(BehaviourEvent::Sync(request_response::Event::OutboundFailure { peer, .. })) => {
                            Some(Event::RequestFailed { peer })
                        }
                        _ => None,
                    };
                    if let Some(e) = out {
                        match deliver(&ev_tx, e) {
                            Delivery::Closed => break,
                            Delivery::Dropped(Some(id)) => {
                                pending.remove(&id);
                            }
                            Delivery::Sent | Delivery::Dropped(None) => {}
                        }
                    }
                }
                _ = bootstrap.tick() => {
                    let _ = swarm.behaviour_mut().kad.bootstrap();
                }
                _ = redial.tick() => {
                    // Every bootnode we are not connected to is tried again, whoever else is connected (a dial to a peer already being dialled is
                    // refused, which is harmless). The DNS seeds carry no peer id: they are tried only when no peer is connected at all.
                    for (peer, addr) in &redial_bootnodes {
                        if !swarm.is_connected(peer)
                            && let Err(e) = swarm.dial(addr.clone())
                        {
                            tracing::debug!(error = %e, "bootnode redial failed");
                        }
                    }
                    if swarm.connected_peers().next().is_none() {
                        // The seeds and every address kept, also those met since the node started.
                        for addr in redial_seeds.iter().chain(known.iter().filter(|a| !redial_seeds.contains(a))) {
                            if let Err(e) = swarm.dial(addr.clone()) {
                                tracing::debug!(error = %e, "seed redial failed");
                            }
                        }
                    }
                }
            }
        }
    });
    Ok(P2pHandle { commands: cmd_tx, events: ev_rx, peer_id, reach })
}

#[cfg(test)]
mod tests {
    /// Review 2026-12-19, M4: with both queues full, the p2p task waited for room to hand an event to a node that was itself waiting for room to
    /// hand it a command. An event for a full queue is dropped, never waited for.
    #[tokio::test]
    async fn a_full_event_queue_never_makes_the_network_task_wait() {
        let (tx, rx) = tokio::sync::mpsc::channel::<super::Event>(1);
        assert_eq!(
            super::deliver(&tx, super::Event::RequestFailed { peer: super::PeerId::random() }),
            super::Delivery::Sent
        );
        let outcome = tokio::time::timeout(std::time::Duration::from_millis(200), async {
            super::deliver(&tx, super::Event::RequestFailed { peer: super::PeerId::random() })
        })
        .await;
        assert_eq!(outcome.expect("must not wait"), super::Delivery::Dropped(None));
        drop(rx);
        assert_eq!(
            super::deliver(&tx, super::Event::RequestFailed { peer: super::PeerId::random() }),
            super::Delivery::Closed
        );
    }

    /// Shares stop being handed over once the node's queue is half full; blocks still are.
    #[tokio::test]
    async fn shares_leave_room_in_the_event_queue_for_blocks() {
        let (tx, mut rx) = tokio::sync::mpsc::channel::<super::Event>(8);
        let id = || super::MessageId::from(vec![1u8]);
        let share = || super::Event::Share { id: id(), from: super::PeerId::random(), source: None, data: Vec::new() };
        let block = || super::Event::Block { id: id(), from: super::PeerId::random(), data: Vec::new() };
        for _ in 0..4 {
            assert_eq!(super::deliver(&tx, share()), super::Delivery::Sent);
        }
        for _ in 0..20 {
            assert_eq!(super::deliver(&tx, share()), super::Delivery::Dropped(None));
        }
        for _ in 0..4 {
            assert_eq!(super::deliver(&tx, block()), super::Delivery::Sent);
        }
        assert_eq!(super::deliver(&tx, block()), super::Delivery::Dropped(None));
        rx.close();
    }

    use super::*;
    use tokio::time::{Instant, timeout};

    fn peer() -> PeerId {
        PeerId::from(Keypair::generate_ed25519().public())
    }

    #[test]
    fn inbound_cap_is_per_address_and_frees_a_slot_on_disconnect() {
        let mut limiter = InboundLimiter::new(2);
        let (a, b, c, d) = (peer(), peer(), peer(), peer());
        let one = vec![203, 0, 113, 7];
        assert!(limiter.admit(one.clone(), a));
        assert!(limiter.admit(one.clone(), a), "the same peer again is not a new slot");
        assert!(limiter.admit(one.clone(), b));
        assert!(!limiter.admit(one.clone(), c), "a third distinct peer from one address is refused");
        assert!(limiter.admit(vec![203, 0, 113, 8], c), "another address is not affected");
        limiter.remove(&a);
        assert!(limiter.admit(one, d), "a freed slot can be used again");
    }

    #[test]
    fn inbound_key_groups_ipv6_by_64_and_ignores_local_addresses() {
        let key = |s: &str| inbound_address_key(&s.parse::<Multiaddr>().unwrap());
        assert_eq!(key("/ip4/203.0.113.7/tcp/1"), Some(vec![203, 0, 113, 7]));
        assert_eq!(key("/ip6/2001:db8:1:2:aaaa::1/tcp/1"), key("/ip6/2001:db8:1:2:bbbb::9/tcp/2"));
        assert_ne!(key("/ip6/2001:db8:1:2::1/tcp/1"), key("/ip6/2001:db8:1:3::1/tcp/1"));
        assert_eq!(key("/ip4/127.0.0.1/tcp/1"), None);
        assert_eq!(key("/ip4/192.168.1.5/tcp/1"), None);
    }

    async fn listening(h: &mut P2pHandle) -> Multiaddr {
        loop {
            if let Some(Event::Listening(a)) = h.events.recv().await {
                return a;
            }
        }
    }

    /// A node with two inbound places: a peer that keeps TCP and QUIC takes both, one that keeps a single connection leaves
    /// room for another.
    #[tokio::test]
    async fn one_connection_per_peer_takes_one_inbound_place() {
        for (per_peer, second_gets_in) in [(2, false), (1, true)] {
            let mut cfg = P2pConfig::new(3, Keypair::generate_ed25519());
            cfg.listen = vec!["/ip4/127.0.0.1/tcp/0".parse().unwrap(), "/ip4/127.0.0.1/udp/0/quic-v1".parse().unwrap()];
            cfg.max_inbound = 2;
            let mut server = spawn(cfg).unwrap();
            let mut addrs = Vec::new();
            for _ in 0..2 {
                addrs.push(listening(&mut server).await.with(libp2p::multiaddr::Protocol::P2p(server.peer_id)));
            }
            let client = || {
                let mut c = P2pConfig::new(3, Keypair::generate_ed25519());
                c.bootnodes.clone_from(&addrs);
                c.max_per_peer = per_peer;
                spawn(c).unwrap()
            };
            let connected = async |server: &mut P2pHandle, id: PeerId| {
                timeout(Duration::from_secs(5), async {
                    loop {
                        if let Some(Event::Connected(p)) = server.events.recv().await
                            && p == id
                        {
                            return;
                        }
                    }
                })
                .await
                .is_ok()
            };
            let first = client();
            assert!(connected(&mut server, first.peer_id).await, "the first peer connects");
            // The second address of the first peer has been tried by now.
            tokio::time::sleep(Duration::from_secs(2)).await;
            let second = client();
            assert_eq!(connected(&mut server, second.peer_id).await, second_gets_in, "max_per_peer {per_peer}");
        }
    }

    /// What a node that only dials gives the others: it relays between the peers it reached, which are not connected to each other.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_node_that_only_dials_relays_between_the_peers_it_reached() {
        let server = || {
            let mut cfg = P2pConfig::new(3, Keypair::generate_ed25519());
            cfg.listen = vec!["/ip4/127.0.0.1/tcp/0".parse().unwrap()];
            spawn(cfg).unwrap()
        };
        let (mut a, mut b) = (server(), server());
        let at_a = listening(&mut a).await.with(libp2p::multiaddr::Protocol::P2p(a.peer_id));
        let at_b = listening(&mut b).await.with(libp2p::multiaddr::Protocol::P2p(b.peer_id));
        // Whatever the node in the middle tells them about each other, they stay apart.
        a.commands.send(Command::Ban(b.peer_id)).await.unwrap();
        b.commands.send(Command::Ban(a.peer_id)).await.unwrap();

        let mut cfg = P2pConfig::new(3, Keypair::generate_ed25519());
        cfg.bootnodes = vec![at_a, at_b];
        cfg.max_per_peer = 1;
        let mut c = spawn(cfg).unwrap();
        let (mid, from_a) = (c.peer_id, a.peer_id);
        // The node in the middle passes on every block it accepts.
        let relay = tokio::spawn(async move {
            while let Some(event) = c.events.recv().await {
                if let Event::Block { id, from, .. } = event {
                    c.commands.send(Command::Validate { id, from, accept: true }).await.unwrap();
                }
            }
        });

        let mut ticks = tokio::time::interval(Duration::from_millis(500));
        let mut sent = 0u64;
        let got = timeout(Duration::from_secs(30), async {
            loop {
                tokio::select! {
                    _ = ticks.tick() => {
                        sent += 1;
                        a.commands.send(Command::PublishBlock(sent.to_le_bytes().to_vec())).await.unwrap();
                    }
                    Some(event) = a.events.recv() => {
                        assert!(!matches!(event, Event::Connected(p) if p == b.peer_id), "a and b stay apart");
                    }
                    Some(event) = b.events.recv() => {
                        if let Event::Block { from, .. } = event {
                            return from;
                        }
                    }
                }
            }
        })
        .await
        .expect("a block reaches b through the node that only dials");
        assert_eq!(got, mid);
        assert_ne!(got, from_a);
        relay.abort();
    }

    #[test]
    fn only_an_address_anybody_can_reach_counts_as_public() {
        let public = |text: &str| super::public_ip4(&text.parse().unwrap()).is_some();
        assert!(public("/ip4/203.0.113.7/tcp/18600"));
        for no in [
            "10.0.0.1",
            "192.168.1.5",
            "172.16.0.9",
            "169.254.1.1",
            "100.64.0.1",
            "100.127.255.254",
            "127.0.0.1",
            "0.0.0.0",
        ] {
            assert!(!public(&format!("/ip4/{no}/tcp/18600")), "{no}");
        }
        assert!(public("/ip4/100.128.0.1/tcp/1") && public("/ip4/100.63.255.255/tcp/1"));
    }

    /// A public address is announced only once two distinct peers have seen it, and only once.
    #[test]
    fn one_peer_alone_cannot_name_the_address_a_node_announces() {
        let mut witnesses = super::Witnesses::default();
        let ip = std::net::Ipv4Addr::new(203, 0, 113, 7);
        let (one, two, three) = (PeerId::random(), PeerId::random(), PeerId::random());
        assert!(!witnesses.note(ip, one));
        assert!(!witnesses.note(ip, one));
        assert!(witnesses.note(ip, two));
        assert!(!witnesses.note(ip, three));
        for last in 0..20 {
            witnesses.note(std::net::Ipv4Addr::new(198, 51, 100, last), one);
        }
        assert!(witnesses.seen.len() <= 8);
    }

    /// Publishes `n` blocks of `size` bytes at `interval` from `a`; `b` validates them. Returns the delay from
    /// publication to arrival at `b` of each block (None when it never arrived within 20 s of the last one).
    #[allow(clippy::too_many_arguments, clippy::many_single_char_names)]
    async fn block_latencies(
        a: &mut P2pHandle,
        b: &mut P2pHandle,
        mut c: Option<&mut P2pHandle>,
        first: u64,
        n: u64,
        size: usize,
        interval: Duration,
        a_saw_disconnect_of: Option<PeerId>,
    ) -> (Vec<Option<Duration>>, bool) {
        let mut sent: BTreeMap<u64, Instant> = BTreeMap::new();
        let mut got: BTreeMap<u64, Duration> = BTreeMap::new();
        let mut disconnected = false;
        let start = Instant::now();
        let end = start + interval * u32::try_from(n).unwrap() + Duration::from_secs(20);
        let mut next = 0u64;
        while Instant::now() < end && (got.len() as u64) < n {
            if next < n && start.elapsed() >= interval * u32::try_from(next).unwrap() {
                let mut data = vec![7u8; size];
                data[..8].copy_from_slice(&(first + next).to_be_bytes());
                sent.insert(first + next, Instant::now());
                a.commands.send(Command::PublishBlock(data)).await.unwrap();
                next += 1;
            }
            tokio::select! {
                Some(e) = a.events.recv() => {
                    if let (Event::Disconnected(p), Some(c_id)) = (&e, a_saw_disconnect_of)
                        && *p == c_id
                    {
                        disconnected = true;
                    }
                }
                Some(e) = b.events.recv() => {
                    if let Event::Block { id, from, data } = e {
                        let k = u64::from_be_bytes(data[..8].try_into().unwrap());
                        if let Some(s) = sent.get(&k) { got.entry(k).or_insert_with(|| s.elapsed()); }
                        b.commands.send(Command::Validate { id, from, accept: true }).await.unwrap();
                    }
                }
                Some(e) = async { match c.as_deref_mut() { Some(c) => c.events.recv().await, None => std::future::pending().await } } => {
                    if let Event::Block { id, from, .. } | Event::Transaction { id, from, .. } = e {
                        c.as_deref().unwrap().commands.send(Command::Ignore { id, from }).await.unwrap();
                    }
                }
                () = tokio::time::sleep(Duration::from_millis(20)) => {}
            }
        }
        ((0..n).map(|i| got.get(&(first + i)).copied()).collect(), disconnected)
    }

    fn rss_mb() -> u64 {
        std::fs::read_to_string("/proc/self/status")
            .ok()
            .and_then(|s| {
                s.lines()
                    .find(|l| l.starts_with("VmRSS"))
                    .and_then(|l| l.split_whitespace().nth(1)?.parse::<u64>().ok())
            })
            .map_or(0, |kb| kb / 1024)
    }

    /// Waits up to `within` for `node` to report a connection with `peer`, keeping the other nodes' events drained.
    async fn connects(node: &mut P2pHandle, others: &mut [&mut P2pHandle], peer: PeerId, within: Duration) -> bool {
        let deadline = Instant::now() + within;
        while Instant::now() < deadline {
            for other in others.iter_mut() {
                while other.events.try_recv().is_ok() {}
            }
            if let Ok(Some(Event::Connected(p))) =
                tokio::time::timeout(Duration::from_millis(100), node.events.recv()).await
                && p == peer
            {
                return true;
            }
        }
        false
    }

    /// An entry node whose slots are all taken still accepts a peer it lists as boot node, and refuses the others.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn a_listed_boot_node_is_accepted_when_every_inbound_slot_is_taken() {
        let listed = Keypair::generate_ed25519();
        let listed_id = listed.public().to_peer_id();
        let mut full_cfg = P2pConfig::new(3, Keypair::generate_ed25519());
        full_cfg.listen = vec!["/ip4/127.0.0.1/tcp/0".parse().unwrap()];
        full_cfg.max_inbound = 1;
        // Nothing answers at this address: only the other side can bring the two together.
        full_cfg.bootnodes = vec![format!("/ip4/127.0.0.1/tcp/9/p2p/{listed_id}").parse().unwrap()];
        let mut full = spawn(full_cfg).unwrap();
        let addr = listening(&mut full).await.with(libp2p::multiaddr::Protocol::P2p(full.peer_id));
        let full_id = full.peer_id;

        let dialler = |keypair| {
            let mut cfg = P2pConfig::new(3, keypair);
            cfg.bootnodes = vec![addr.clone()];
            spawn(cfg).unwrap()
        };
        let mut home = dialler(Keypair::generate_ed25519());
        let home_id = home.peer_id;
        assert!(connects(&mut full, &mut [&mut home], home_id, Duration::from_secs(20)).await, "the one slot");
        let mut stranger = dialler(Keypair::generate_ed25519());
        let stranger_id = stranger.peer_id;
        assert!(
            !connects(&mut full, &mut [&mut home, &mut stranger], stranger_id, Duration::from_secs(4)).await,
            "no slot for a peer that is not listed"
        );
        let mut server = dialler(listed);
        assert!(
            connects(&mut full, &mut [&mut home, &mut stranger, &mut server], listed_id, Duration::from_secs(20)).await,
            "the listed boot node is let in"
        );
        assert!(
            connects(&mut server, &mut [&mut full, &mut home, &mut stranger], full_id, Duration::from_secs(5)).await
        );
    }

    /// With `flood_publish` off a publisher sends to its mesh only; on a network this small every peer is in the mesh.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn publishing_to_the_mesh_only_still_reaches_the_peers_of_a_small_network() {
        assert!(P2pConfig::new(3, Keypair::generate_ed25519()).flood_publish, "every peer at once is the default");
        let mut a_cfg = P2pConfig::new(3, Keypair::generate_ed25519());
        a_cfg.listen = vec!["/ip4/127.0.0.1/tcp/0".parse().unwrap()];
        a_cfg.flood_publish = false;
        let mut a = spawn(a_cfg).unwrap();
        let addr = listening(&mut a).await.with(libp2p::multiaddr::Protocol::P2p(a.peer_id));
        let mut b_cfg = P2pConfig::new(3, Keypair::generate_ed25519());
        b_cfg.bootnodes = vec![addr];
        let mut b = spawn(b_cfg).unwrap();
        // Connect, subscribe and form the mesh (one heartbeat a second), then publish until it arrives.
        let deadline = Instant::now() + Duration::from_secs(30);
        let mut n = 0u32;
        loop {
            assert!(Instant::now() < deadline, "nothing arrived");
            tokio::select! {
                Some(_) = a.events.recv() => {}
                Some(event) = b.events.recv() => {
                    if matches!(event, Event::Block { .. }) {
                        break;
                    }
                }
                () = tokio::time::sleep(Duration::from_millis(500)) => {
                    n += 1;
                    a.commands.send(Command::PublishBlock(n.to_be_bytes().to_vec())).await.unwrap();
                }
            }
        }
    }

    /// Measurement for hardening item 6: one peer that stops reading (its swarm task blocks on a full event channel
    /// and stops polling sockets) must not slow the delivery of blocks to another peer, and the sender must not
    /// keep it connected without a bound. Run with `--release -- --ignored --nocapture`.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    #[ignore = "measurement"]
    #[allow(clippy::many_single_char_names)]
    async fn slow_peer_measurement() {
        let mut a_cfg = P2pConfig::new(3, Keypair::generate_ed25519());
        a_cfg.listen = vec!["/ip4/127.0.0.1/tcp/0".parse().unwrap()];
        let mut a = spawn(a_cfg).unwrap();
        let addr = listening(&mut a).await.with(libp2p::multiaddr::Protocol::P2p(a.peer_id));
        let mut b_cfg = P2pConfig::new(3, Keypair::generate_ed25519());
        b_cfg.bootnodes = vec![addr.clone()];
        let mut b = spawn(b_cfg).unwrap();
        let mut c_cfg = P2pConfig::new(3, Keypair::generate_ed25519());
        c_cfg.bootnodes = vec![addr];
        let mut c = spawn(c_cfg).unwrap();
        let c_id = c.peer_id;
        // Let the three connect and subscribe.
        let warm = Instant::now() + Duration::from_secs(5);
        while Instant::now() < warm {
            tokio::select! {
                Some(_) = a.events.recv() => {}
                Some(_) = b.events.recv() => {}
                Some(_) = c.events.recv() => {}
                () = tokio::time::sleep(Duration::from_millis(50)) => {}
            }
        }
        let size = 1_000_000;
        let interval = Duration::from_millis(500);
        let (base, _) = block_latencies(&mut a, &mut b, Some(&mut c), 0, 10, size, interval, None).await;
        println!("SLOWPEER baseline_ms={:?}", base.iter().map(|d| d.map(|d| d.as_millis())).collect::<Vec<_>>());
        // C stops reading: 1,500 small transactions fill its 1,024-event channel and its task blocks.
        for i in 0..1_500u32 {
            a.commands.send(Command::PublishTransaction(i.to_be_bytes().repeat(25))).await.unwrap();
            if i % 100 == 0 {
                while let Ok(e) = a.events.try_recv() {
                    drop(e);
                }
                while let Ok(Event::Block { id, from, .. } | Event::Transaction { id, from, .. }) = b.events.try_recv()
                {
                    b.commands.send(Command::Ignore { id, from }).await.unwrap();
                }
            }
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
        println!("SLOWPEER c_events_queued={} rss_mb_before={}", c.events.len(), rss_mb());
        let (stalled, gone) = block_latencies(&mut a, &mut b, None, 100, 10, size, interval, Some(c_id)).await;
        println!(
            "SLOWPEER stalled_ms={:?} c_disconnected={gone}",
            stalled.iter().map(|d| d.map(|d| d.as_millis())).collect::<Vec<_>>()
        );
        // Keep sending a block a second for 60 s and see whether A ever drops C.
        let (long, gone) =
            block_latencies(&mut a, &mut b, None, 200, 200, size, Duration::from_millis(300), Some(c_id)).await;
        let ok = long.iter().filter(|d| d.is_some()).count();
        let worst = long.iter().flatten().map(std::time::Duration::as_millis).max();
        println!("SLOWPEER c_events_queued_after={} rss_mb_after={}", c.events.len(), rss_mb());
        println!("SLOWPEER 60s: delivered={ok}/200 worst_ms={worst:?} c_disconnected={gone}");
    }

    /// Measurement for hardening item 7: blocks of the maximum size (2,000,000 bytes) over a four-node full mesh.
    /// Each node's application must see each block once (so it verifies it once), not once per peer.
    /// Run with `--release -- --ignored --nocapture`.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    #[ignore = "measurement"]
    async fn max_size_block_relay_measurement() {
        let mut nodes: Vec<P2pHandle> = Vec::new();
        let mut addrs: Vec<Multiaddr> = Vec::new();
        for i in 0..4 {
            let mut cfg = P2pConfig::new(3, Keypair::generate_ed25519());
            cfg.listen = vec!["/ip4/127.0.0.1/tcp/0".parse().unwrap()];
            cfg.bootnodes = addrs.clone();
            let mut h = spawn(cfg).unwrap();
            let addr = listening(&mut h).await.with(libp2p::multiaddr::Protocol::P2p(h.peer_id));
            addrs.push(addr);
            nodes.push(h);
            assert_eq!(nodes.len(), i + 1);
        }
        // Connect, subscribe, form the mesh.
        let warm = Instant::now() + Duration::from_secs(8);
        while Instant::now() < warm {
            for h in &mut nodes {
                while h.events.try_recv().is_ok() {}
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let blocks = 5u64;
        let mut seen = [0u64; 4];
        let mut first_seen: BTreeMap<(usize, u64), Duration> = BTreeMap::new();
        let mut sent_at: BTreeMap<u64, Instant> = BTreeMap::new();
        for k in 0..blocks {
            let mut data = vec![9u8; 2_000_000];
            data[..8].copy_from_slice(&k.to_be_bytes());
            sent_at.insert(k, Instant::now());
            nodes[0].commands.send(Command::PublishBlock(data)).await.unwrap();
            let until = Instant::now() + Duration::from_secs(4);
            while Instant::now() < until {
                for (i, h) in nodes.iter_mut().enumerate() {
                    while let Ok(e) = h.events.try_recv() {
                        if let Event::Block { id, from, data } = e {
                            let key = u64::from_be_bytes(data[..8].try_into().unwrap());
                            seen[i] += 1;
                            first_seen.entry((i, key)).or_insert_with(|| sent_at[&key].elapsed());
                            h.commands.send(Command::Validate { id, from, accept: true }).await.unwrap();
                        }
                    }
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        }
        let ms: Vec<Vec<u128>> = (1..4)
            .map(|i| (0..blocks).filter_map(|k| first_seen.get(&(i, k)).map(Duration::as_millis)).collect())
            .collect();
        println!(
            "BIGBLOCK blocks_sent={blocks} application_events_per_node={seen:?} first_arrival_ms_nodes_1_to_3={ms:?}"
        );
        // One byte over the transmit limit must be refused at the sender.
        nodes[0].commands.send(Command::PublishBlock(vec![1u8; MAX_TRANSMIT + 1])).await.unwrap();
        tokio::time::sleep(Duration::from_secs(2)).await;
        let mut over = 0;
        for h in nodes.iter_mut().skip(1) {
            while let Ok(e) = h.events.try_recv() {
                if matches!(e, Event::Block { .. }) {
                    over += 1;
                }
            }
        }
        println!("BIGBLOCK over_limit_blocks_received={over}");
    }

    /// With a boot node that answers, the seeds are left alone; with a boot node that does not, they are dialled.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn seeds_are_dialled_only_while_the_bootnodes_do_not_answer() {
        let mut up = Vec::new();
        for _ in 0..2 {
            let mut cfg = P2pConfig::new(3, Keypair::generate_ed25519());
            cfg.listen = vec!["/ip4/127.0.0.1/tcp/0".parse().unwrap()];
            let mut h = spawn(cfg).unwrap();
            let addr = listening(&mut h).await;
            up.push((h, addr));
        }
        let (boot_id, boot_addr) = (up[0].0.peer_id, up[0].1.clone());
        let (seed_id, seed_addr) = (up[1].0.peer_id, up[1].1.clone());

        let mut cfg = P2pConfig::new(3, Keypair::generate_ed25519());
        cfg.bootnodes = vec![format!("{boot_addr}/p2p/{boot_id}").parse().unwrap()];
        cfg.seeds = vec![seed_addr.clone()];
        let mut b = spawn(cfg).unwrap();
        let mut connected = Vec::new();
        // Four seconds: several redials (one a second in the tests).
        while let Ok(Some(event)) = timeout(Duration::from_secs(4), b.events.recv()).await {
            if let Event::Connected(p) = event {
                connected.push(p);
            }
        }
        assert_eq!(connected, [boot_id]);

        let mut cfg = P2pConfig::new(3, Keypair::generate_ed25519());
        // Nothing listens on port 1.
        cfg.bootnodes = vec![format!("/ip4/127.0.0.1/tcp/1/p2p/{}", PeerId::random()).parse().unwrap()];
        cfg.seeds = vec![seed_addr];
        let mut c = spawn(cfg).unwrap();
        loop {
            if let Event::Connected(p) = timeout(Duration::from_secs(30), c.events.recv()).await.unwrap().unwrap()
                && p == seed_id
            {
                break;
            }
        }
    }

    /// A node that reached a peer through a seed finds it again after a restart with no seed and no boot node.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_restarted_node_rejoins_the_peers_it_kept() {
        let file = std::env::temp_dir().join(format!("swanomaly-peers-{}", std::process::id()));
        let _ = std::fs::remove_file(&file);
        let mut a_cfg = P2pConfig::new(3, Keypair::generate_ed25519());
        a_cfg.listen = vec!["/ip4/127.0.0.1/tcp/0".parse().unwrap()];
        let mut a = spawn(a_cfg).unwrap();
        let a_id = a.peer_id;
        let a_addr = listening(&mut a).await;
        for seeds in [vec![a_addr], Vec::new()] {
            let mut cfg = P2pConfig::new(3, Keypair::generate_ed25519());
            cfg.seeds = seeds;
            cfg.peer_file = Some(file.clone());
            let mut b = spawn(cfg).unwrap();
            loop {
                if let Event::Connected(p) = timeout(Duration::from_secs(30), b.events.recv()).await.unwrap().unwrap()
                    && p == a_id
                {
                    break;
                }
            }
        }
        assert!(std::fs::read_to_string(&file).unwrap().contains(&a_id.to_string()));
        let _ = std::fs::remove_file(&file);
    }

    /// A listening node with a fixed identity, the address to reach it and a peer file of its own.
    async fn kept(key: &Keypair, port: u16, file: Option<std::path::PathBuf>) -> (P2pHandle, Multiaddr) {
        let listen: Multiaddr = format!("/ip4/127.0.0.1/tcp/{port}").parse().unwrap();
        for _ in 0..50 {
            let mut cfg = P2pConfig::new(3, key.clone());
            cfg.listen = vec![listen.clone()];
            cfg.peer_file.clone_from(&file);
            if let Ok(mut h) = spawn(cfg) {
                let address = listening(&mut h).await;
                return (h, address);
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        panic!("the port cannot be listened on");
    }

    async fn connected_to(h: &mut P2pHandle, peer: PeerId, why: &str) {
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            assert!(Instant::now() < deadline, "{why}");
            if let Ok(Some(Event::Connected(p))) = timeout(Duration::from_millis(500), h.events.recv()).await
                && p == peer
            {
                return;
            }
        }
    }

    fn free_port() -> u16 {
        std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
    }

    /// Waits until the peer file names `peer`, or for a few seconds (the assertion comes after the restart).
    async fn named_in(file: &std::path::Path, peer: PeerId) {
        for _ in 0..50 {
            if std::fs::read_to_string(file).is_ok_and(|t| t.contains(&peer.to_string())) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    #[test]
    fn only_public_addresses_are_kept_from_what_a_peer_announces() {
        let may = |s: &str, loopback| may_keep(&s.parse::<Multiaddr>().unwrap(), loopback);
        assert!(may("/ip4/203.0.113.7/tcp/18600", false));
        assert!(may("/ip4/203.0.113.7/udp/18600/quic-v1", false));
        assert!(may("/ip6/2001:db8::1/tcp/18600", false));
        for local in ["10.0.0.1", "192.168.1.5", "172.16.0.9", "169.254.1.1", "100.64.0.1", "0.0.0.0", "127.0.0.1"] {
            assert!(!may(&format!("/ip4/{local}/tcp/18600"), false), "{local}");
        }
        assert!(
            !may("/ip6/fe80::1/tcp/1", false) && !may("/ip6/fd00::1/tcp/1", false) && !may("/ip6/::1/tcp/1", false)
        );
        assert!(!may("/dns4/example.invalid/tcp/1", false));
        assert!(may("/ip4/127.0.0.1/tcp/1", true));
    }

    #[test]
    fn only_the_host_the_connection_comes_from_is_kept() {
        let at = |s: &str| s.parse::<Multiaddr>().unwrap();
        let announced = [at("/ip4/203.0.113.9/tcp/1"), at("/ip4/10.0.0.2/tcp/1"), at("/ip4/203.0.113.7/tcp/1")];
        assert_eq!(address_to_keep(&announced, &at("/ip4/203.0.113.7/tcp/50000"), false), Some(&announced[2]));
        assert_eq!(address_to_keep(&announced, &at("/ip4/198.51.100.1/tcp/50000"), false), None);
        assert_eq!(
            address_to_keep(&announced, &at("/ip4/10.0.0.2/tcp/50000"), false),
            None,
            "a local address is never kept"
        );
    }

    #[test]
    fn an_announced_address_never_pushes_out_a_reached_one() {
        let file = std::env::temp_dir().join(format!("swanomaly-noted-{}", std::process::id()));
        let at = |host: u8| format!("/ip4/203.0.113.{host}/tcp/1").parse::<Multiaddr>().unwrap();
        let mut known = Vec::new();
        remember_peer(&file, &mut known, peer(), &at(1));
        let announced = peer();
        note_peer(&file, &mut known, announced, &at(2));
        note_peer(&file, &mut known, announced, &at(3));
        note_peer(&file, &mut known, peer(), &at(2));
        assert_eq!(known.len(), 2, "one per peer and one per host");
        for host in 0..2 * REMEMBERED_PEERS {
            note_peer(&file, &mut known, peer(), &at(10 + u8::try_from(host).unwrap()));
        }
        assert_eq!(known.len(), REMEMBERED_PEERS);
        assert!(known[0].to_string().starts_with("/ip4/203.0.113.1/"), "the reached address stays first");
        // A newly reached peer takes the head; what falls off the end is an announced one.
        remember_peer(&file, &mut known, peer(), &at(200));
        assert_eq!(known.len(), REMEMBERED_PEERS);
        assert!(known[1].to_string().starts_with("/ip4/203.0.113.1/"));
        assert_eq!(read_peer_file(&file), known);
        let _ = std::fs::remove_file(&file);
    }

    /// A node that was only ever dialled by a peer finds it again after a restart with no seed and no boot node.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_restarted_node_reaches_a_peer_that_had_only_dialled_it() {
        let file = std::env::temp_dir().join(format!("swanomaly-inbound-{}", std::process::id()));
        let _ = std::fs::remove_file(&file);
        let (a_key, a_port) = (Keypair::generate_ed25519(), free_port());
        let (a, a_addr) = kept(&a_key, a_port, Some(file.clone())).await;
        let b_key = Keypair::generate_ed25519();
        let b_id = b_key.public().to_peer_id();
        let (mut b, _) = kept(&b_key, free_port(), None).await;
        b.commands.send(Command::Dial(a_addr)).await.unwrap();
        connected_to(&mut b, a.peer_id, "B did not reach A").await;
        named_in(&file, b_id).await;
        drop(a);
        tokio::time::sleep(Duration::from_secs(1)).await;
        // B has no boot node and no seed: only A can bring the two together again.
        let (mut a2, _) = kept(&a_key, a_port, Some(file.clone())).await;
        connected_to(&mut a2, b_id, "the restarted node did not reach the peer that had dialled it").await;
        let _ = std::fs::remove_file(&file);
    }

    /// A node left without a peer dials those it met since it started, not only those it knew at start.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_node_left_alone_dials_the_peers_it_met_since_it_started() {
        let file = std::env::temp_dir().join(format!("swanomaly-met-{}", std::process::id()));
        let _ = std::fs::remove_file(&file);
        let (mut a, a_addr) = kept(&Keypair::generate_ed25519(), free_port(), Some(file.clone())).await;
        let (b_key, b_port) = (Keypair::generate_ed25519(), free_port());
        let b_id = b_key.public().to_peer_id();
        let (mut b, _) = kept(&b_key, b_port, None).await;
        b.commands.send(Command::Dial(a_addr)).await.unwrap();
        connected_to(&mut b, a.peer_id, "B did not reach A").await;
        connected_to(&mut a, b_id, "A did not see B").await;
        named_in(&file, b_id).await;
        drop(b);
        loop {
            if let Event::Disconnected(p) = timeout(Duration::from_secs(30), a.events.recv()).await.unwrap().unwrap()
                && p == b_id
            {
                break;
            }
        }
        // Away for a few seconds, then back on the same address with the same identity and nobody to dial.
        tokio::time::sleep(Duration::from_secs(3)).await;
        let _b2 = kept(&b_key, b_port, None).await;
        connected_to(&mut a, b_id, "A did not dial the peer it had met").await;
        let _ = std::fs::remove_file(&file);
    }

    /// A node that lost one of its bootnodes dials it again on its own, even when other peers are still connected, without waiting for the Kademlia
    /// bootstrap (chaos exercise C2, 2026-12-19: a follower stayed behind for more than a minute after the producer came back, because the other follower,
    /// as stale as itself, kept it "connected").
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_node_that_lost_a_bootnode_dials_it_again_while_other_peers_stay() {
        let port = {
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            l.local_addr().unwrap().port()
        };
        let a_key = Keypair::generate_ed25519();
        let a_id = a_key.public().to_peer_id();
        let a_addr: Multiaddr = format!("/ip4/127.0.0.1/tcp/{port}").parse().unwrap();
        let mut a_cfg = P2pConfig::new(3, a_key.clone());
        a_cfg.listen = vec![a_addr.clone()];
        let mut a = spawn(a_cfg).unwrap();
        let _ = listening(&mut a).await;

        // Another node that stays up for the whole test: B keeps this peer while A is away.
        let mut c_cfg = P2pConfig::new(3, Keypair::generate_ed25519());
        c_cfg.listen = vec!["/ip4/127.0.0.1/tcp/0".parse().unwrap()];
        let mut c = spawn(c_cfg).unwrap();
        let c_id = c.peer_id;
        let c_addr = listening(&mut c).await.with(libp2p::multiaddr::Protocol::P2p(c_id));

        let mut b_cfg = P2pConfig::new(3, Keypair::generate_ed25519());
        b_cfg.bootnodes = vec![a_addr.clone().with(libp2p::multiaddr::Protocol::P2p(a_id)), c_addr];
        let mut b = spawn(b_cfg).unwrap();
        let (mut saw_a, mut saw_c) = (false, false);
        while !(saw_a && saw_c) {
            match timeout(Duration::from_secs(30), b.events.recv()).await.unwrap().unwrap() {
                Event::Connected(p) if p == a_id => saw_a = true,
                Event::Connected(p) if p == c_id => saw_c = true,
                _ => {}
            }
        }

        // The producer stops: its handle is dropped, its swarm ends, and B sees the peer leave.
        drop(a);
        loop {
            match timeout(Duration::from_secs(30), b.events.recv()).await.unwrap().unwrap() {
                Event::Disconnected(p) if p == a_id => break,
                _ => {}
            }
        }

        // It stays away for three seconds (so that nothing but a redial of B can bring the two together again), then comes back on the same
        // address with the same identity.
        tokio::time::sleep(Duration::from_secs(3)).await;
        let mut a2 = None;
        for _ in 0..50 {
            let mut cfg = P2pConfig::new(3, a_key.clone());
            cfg.listen = vec![a_addr.clone()];
            if let Ok(h) = spawn(cfg) {
                a2 = Some(h);
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        let mut a2 = a2.expect("the old address can be listened on again");
        let _ = listening(&mut a2).await;

        // B must be connected again within a few seconds (the test period is one second; the Kademlia bootstrap is 300 s).
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            assert!(Instant::now() < deadline, "B did not dial its bootnode again within 15 s");
            if let Ok(Some(Event::Connected(p))) = timeout(Duration::from_millis(500), b.events.recv()).await
                && p == a_id
            {
                break;
            }
        }
    }

    /// Two nodes connect over TCP, gossip a block and answer a sync request.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn gossip_and_sync_between_two_nodes() {
        let mut a_cfg = P2pConfig::new(3, Keypair::generate_ed25519());
        a_cfg.listen = vec!["/ip4/127.0.0.1/tcp/0".parse().unwrap()];
        let mut a = spawn(a_cfg).unwrap();
        let addr = listening(&mut a).await.with(libp2p::multiaddr::Protocol::P2p(a.peer_id));

        let mut b_cfg = P2pConfig::new(3, Keypair::generate_ed25519());
        b_cfg.bootnodes = vec![addr];
        let mut b = spawn(b_cfg).unwrap();

        let deadline = Instant::now() + Duration::from_secs(30);
        // B asks A for its status as soon as they are connected.
        let a_id = a.peer_id;
        loop {
            match timeout(Duration::from_secs(30), b.events.recv()).await.unwrap().unwrap() {
                Event::Connected(p) if p == a_id => break,
                _ => {}
            }
        }
        b.commands.send(Command::Request { peer: a_id, request: SyncRequest::Status }).await.unwrap();

        let mut answered = false;
        let mut got_block = false;
        let mut published_at = Instant::now();
        while !(answered && got_block) {
            assert!(Instant::now() < deadline, "timed out (answered {answered}, block {got_block})");
            if !got_block && published_at.elapsed() > Duration::from_millis(500) {
                a.commands.send(Command::PublishBlock(b"block bytes".to_vec())).await.unwrap();
                published_at = Instant::now();
            }
            tokio::select! {
                Some(e) = a.events.recv() => {
                    if let Event::Request { id, request: SyncRequest::Status, .. } = e {
                        let response = SyncResponse::Status { genesis: [1; 32], height: 7, tip: [2; 32], tip_work: [3; 32] };
                        a.commands.send(Command::Respond { id, response }).await.unwrap();
                    }
                }
                Some(e) = b.events.recv() => match e {
                    Event::Response { response: SyncResponse::Status { height, tip_work, .. }, .. } => {
                        assert_eq!(height, 7);
                        assert_eq!(tip_work, [3; 32], "the cumulative work crosses the wire");
                        answered = true;
                    }
                    Event::Block { id, from, data } => {
                        assert_eq!(data, b"block bytes");
                        b.commands.send(Command::Validate { id, from, accept: true }).await.unwrap();
                        got_block = true;
                    }
                    _ => {}
                },
                () = tokio::time::sleep(Duration::from_millis(100)) => {}
            }
        }
    }

    /// A message on the share topic longer than a share can be is not handed to the node; an ordinary one still is.
    #[tokio::test]
    async fn an_oversized_share_is_not_handed_to_the_node() {
        let mut a_cfg = P2pConfig::new(3, Keypair::generate_ed25519());
        a_cfg.listen = vec!["/ip4/127.0.0.1/tcp/0".parse().unwrap()];
        let mut a = spawn(a_cfg).unwrap();
        let addr = listening(&mut a).await.with(libp2p::multiaddr::Protocol::P2p(a.peer_id));
        let mut b_cfg = P2pConfig::new(3, Keypair::generate_ed25519());
        b_cfg.bootnodes = vec![addr];
        let mut b = spawn(b_cfg).unwrap();

        let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
        let mut n = 0u8;
        loop {
            assert!(tokio::time::Instant::now() < deadline, "no share arrived");
            n = n.wrapping_add(1);
            a.commands.send(Command::PublishShare(vec![n; MAX_SHARE_BYTES + 1])).await.unwrap();
            a.commands.send(Command::PublishShare(vec![n; 300])).await.unwrap();
            let until = tokio::time::Instant::now() + Duration::from_millis(500);
            let mut arrived = false;
            while let Ok(Some(e)) = tokio::time::timeout_at(until, b.events.recv()).await {
                if let Event::Share { data, source, .. } = e {
                    assert_eq!(data.len(), 300);
                    assert!(source.is_some(), "the address of the peer that relayed it");
                    arrived = true;
                }
            }
            if arrived {
                break;
            }
        }
    }
}

/// The wire format of the status message and the negotiation of the sync protocol version.
#[cfg(test)]
mod wire_tests {
    use super::*;
    use tokio::time::{Instant, timeout};

    /// The status message of version 1 of the sync protocol, as the testnet builds send it.
    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
    enum StatusV1 {
        Status { genesis: [u8; 32], height: u64, tip: [u8; 32] },
    }

    /// The request of version 1 (only the status request matters here: the variant name is what is encoded).
    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
    enum RequestV1 {
        Status,
    }

    fn status() -> SyncResponse {
        SyncResponse::Status { genesis: [0x11; 32], height: 300, tip: [0x22; 32], tip_work: [0x33; 32] }
    }

    fn cbor<T: Serialize>(value: &T) -> Vec<u8> {
        cbor4ii::serde::to_vec(Vec::new(), value).unwrap()
    }

    #[test]
    fn the_sync_protocol_identifier_carries_the_version() {
        assert_eq!(SYNC_PROTOCOL_VERSION, 3);
        assert_eq!(sync_protocol_name(3), "/swanomaly/3/sync/3");
        assert_eq!(sync_protocol_name(1), "/swanomaly/1/sync/3");
        assert!(StreamProtocol::try_from_owned(sync_protocol_name(u32::MAX)).is_ok());
    }

    #[test]
    fn status_round_trips_with_its_work() {
        let mut work = [0u8; 32];
        work[0] = 0x01; // the most significant byte: the work is a 256-bit big-endian integer
        work[31] = 0xfe;
        let sent = SyncResponse::Status { genesis: [1; 32], height: u64::MAX, tip: [2; 32], tip_work: work };
        let back: SyncResponse = cbor4ii::serde::from_slice(&cbor(&sent)).unwrap();
        assert_eq!(back, sent);
        assert_eq!(back, SyncResponse::Status { genesis: [1; 32], height: u64::MAX, tip: [2; 32], tip_work: work });
    }

    /// The bytes of a status message, fixed: a change of this vector is a change of the wire format and needs a new protocol version.
    #[test]
    fn status_golden_vector() {
        let bytes = cbor(&status());
        // An array of 32 unsigned integers: header 0x98 0x20, then one item per byte (a value under 24 is one byte, above it 0x18 and the value).
        let field = |item: &str| format!("9820{}", item.repeat(32));
        // A map of one entry (the variant), whose value is a map of four entries: genesis, height, tip, tip_work.
        let expected = format!(
            "a166537461747573a4{}{}{}{}{}{}{}{}",
            "67".to_string() + "67656e65736973",
            field("11"),
            "66".to_string() + "686569676874",
            "19012c",
            "63".to_string() + "746970",
            field("1822"),
            "68".to_string() + "7469705f776f726b",
            field("1833"),
        );
        assert_eq!(hex_of(&bytes), expected);
    }

    fn hex_of(bytes: &[u8]) -> String {
        use std::fmt::Write;
        bytes.iter().fold(String::new(), |mut out, b| {
            let _ = write!(out, "{b:02x}");
            out
        })
    }

    /// Why the identifier has to change: serde ignores unknown fields, so a version 1 node would read the new message as a status without
    /// work, and a version 2 node refuses the old one as incomplete. Neither reads the other's message wrongly, but only the identifier
    /// keeps the two from trying.
    #[test]
    fn the_two_formats_do_not_read_each_other_as_the_same_message() {
        let old = StatusV1::Status { genesis: [1; 32], height: 5, tip: [2; 32] };
        assert!(
            cbor4ii::serde::from_slice::<SyncResponse>(&cbor(&old)).is_err(),
            "a version 2 node refuses a status without work"
        );
        let new = status();
        let read_by_old: StatusV1 = cbor4ii::serde::from_slice(&cbor(&new)).unwrap();
        assert_eq!(read_by_old, StatusV1::Status { genesis: [0x11; 32], height: 300, tip: [0x22; 32] });
    }

    async fn listening(h: &mut P2pHandle) -> Multiaddr {
        loop {
            if let Some(Event::Listening(a)) = h.events.recv().await {
                return a;
            }
        }
    }

    /// A node of the old format (`/swanomaly/<chain_id>/sync/1`, the old status) and a node of the new format connect, and neither sync request
    /// reaches the other node as a message: the transport finds no common protocol and the request fails as unsupported. Nothing is mis-parsed.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn an_old_format_node_and_a_new_format_node_refuse_each_other() {
        use libp2p::futures::StreamExt;
        use libp2p::request_response::{self, OutboundFailure, ProtocolSupport};
        use libp2p::swarm::SwarmEvent;

        let mut new = spawn({
            let mut c = P2pConfig::new(3, Keypair::generate_ed25519());
            c.listen = vec!["/ip4/127.0.0.1/tcp/0".parse().unwrap()];
            c
        })
        .unwrap();
        let addr = listening(&mut new).await;
        let new_id = new.peer_id;

        let mut old = libp2p::SwarmBuilder::with_new_identity()
            .with_tokio()
            .with_tcp(tcp::Config::default(), noise::Config::new, yamux::Config::default)
            .unwrap()
            .with_behaviour(|_| {
                request_response::cbor::Behaviour::<RequestV1, StatusV1>::new(
                    [(StreamProtocol::new("/swanomaly/3/sync/1"), ProtocolSupport::Full)],
                    request_response::Config::default().with_request_timeout(Duration::from_secs(10)),
                )
            })
            .unwrap()
            .with_swarm_config(|c| c.with_idle_connection_timeout(Duration::from_secs(30)))
            .build();
        old.dial(addr.with(libp2p::multiaddr::Protocol::P2p(new_id))).unwrap();

        let deadline = Instant::now() + Duration::from_secs(30);
        let (mut sent, mut refused) = (false, false);
        // The new node also asks the old one for its status when they connect.
        let mut new_asked_old = false;
        let mut new_failed = false;
        while !(refused && new_failed) {
            assert!(Instant::now() < deadline, "timed out (refused {refused}, new node saw a failure {new_failed})");
            tokio::select! {
                event = old.select_next_some() => match event {
                    SwarmEvent::ConnectionEstablished { peer_id, .. } if !sent => {
                        old.behaviour_mut().send_request(&peer_id, RequestV1::Status);
                        sent = true;
                    }
                    SwarmEvent::Behaviour(request_response::Event::OutboundFailure { error, .. }) => {
                        assert!(matches!(error, OutboundFailure::UnsupportedProtocols), "refused cleanly, got {error:?}");
                        refused = true;
                    }
                    SwarmEvent::Behaviour(request_response::Event::Message { message, .. }) => {
                        panic!("the old node received a message from the new one: {message:?}");
                    }
                    _ => {}
                },
                Some(event) = new.events.recv() => match event {
                    Event::Connected(_) if !new_asked_old => {
                        // A node sends a status request to every peer it meets; the old peer cannot answer it.
                        let old_id = *old.local_peer_id();
                        new.commands.send(Command::Request { peer: old_id, request: SyncRequest::Status }).await.unwrap();
                        new_asked_old = true;
                    }
                    Event::RequestFailed { .. } => new_failed = true,
                    Event::Request { request, .. } => panic!("the new node received a request from the old one: {request:?}"),
                    Event::Response { response, .. } => panic!("the new node received a response from the old one: {response:?}"),
                    _ => {}
                },
                () = tokio::time::sleep(Duration::from_millis(100)) => {}
            }
        }
        let _ = timeout(Duration::from_millis(1), new.events.recv()).await;
    }
}

#[cfg(test)]
mod group_tests {
    use super::*;

    #[test]
    fn network_groups() {
        let g = |s: &str| network_group(&s.parse().unwrap());
        assert_eq!(g("/ip4/203.0.113.7/tcp/1"), g("/ip4/203.0.200.9/udp/1/quic-v1"), "same /16");
        assert_ne!(g("/ip4/203.0.113.7/tcp/1"), g("/ip4/203.1.113.7/tcp/1"));
        assert_eq!(g("/ip4/127.0.0.1/tcp/1"), None, "loopback is not limited");
        assert_eq!(g("/ip4/10.1.2.3/tcp/1"), None, "private ranges are not limited");
        assert_eq!(g("/ip6/2001:db8:1:2::1/tcp/1"), g("/ip6/2001:db8:ffff::1/tcp/1"), "same /32");
        assert_eq!(g("/dns4/seed.example/tcp/1"), None, "groups apply once resolved");
    }

    #[test]
    fn autonomous_systems_group_across_subnets() {
        let map = asmap::AsMap::parse("203.0.0.0/16 64500\n198.51.0.0/16 64500\n2001:db8::/32 64501\n").unwrap();
        let g = |s: &str| network_group_with(&s.parse().unwrap(), Some(&map));
        // Two /16s announced by one AS share one group: at most two outbound peers in total.
        assert_eq!(g("/ip4/203.0.113.7/tcp/1"), g("/ip4/198.51.100.9/tcp/1"));
        assert_eq!(g("/ip4/203.0.113.7/tcp/1"), Some(vec![b'a', 0, 0, 0xfb, 0xf4]));
        assert_ne!(g("/ip4/203.0.113.7/tcp/1"), g("/ip6/2001:db8::1/tcp/1"));
        // Addresses the map does not cover fall back to their /16.
        assert_eq!(g("/ip4/192.0.2.1/tcp/1"), network_group(&"/ip4/192.0.2.1/tcp/1".parse().unwrap()));
        assert_eq!(g("/ip4/10.0.0.1/tcp/1"), None, "private ranges stay unlimited");
    }
}
