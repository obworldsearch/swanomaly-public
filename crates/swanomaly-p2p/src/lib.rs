//! # swanomaly-p2p
//!
//! Peer-to-peer layer of the node (§6.17, ADR 0014):
//!
//! - transports: QUIC, and TCP with Noise and Yamux;
//! - discovery: Kademlia on `/swanomaly/<chain_id>/kad/1.0.0`, fed by bootnodes and Identify;
//! - gossipsub topics `/swanomaly/<chain_id>/blocks/1`, `/swanomaly/<chain_id>/txs/1` and `/swanomaly/<chain_id>/shares/1`, carrying
//!   Borsh-encoded blocks and signed transactions; messages are validated by the node before
//!   they propagate, and peers that send invalid blocks are banned;
//! - request–response sync on `/swanomaly/<chain_id>/sync/1` (status, blocks by height range);
//! - limits of 50 outbound and 125 inbound connections (Appendix A.8).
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
use libp2p::{
    StreamProtocol, SwarmBuilder, allow_block_list, connection_limits, identify, kad, noise, ping, tcp, yamux,
};
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;

pub use libp2p::gossipsub::MessageId;
pub use libp2p::identity::Keypair;
pub use libp2p::{Multiaddr, PeerId};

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
    /// Genesis and tip.
    Status {
        /// Genesis hash.
        genesis: [u8; 32],
        /// Tip height.
        height: u64,
        /// Tip hash.
        tip: [u8; 32],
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
    /// Inbound connection limit (125).
    pub max_inbound: u32,
    /// Outbound connection limit (50).
    pub max_outbound: u32,
    /// Inbound peers allowed from one public address: a full IPv4 address, or a /64 in IPv6 (default 8).
    /// Loopback and private addresses are not limited, so local devnets are not.
    pub max_inbound_per_address: usize,
    /// IP-to-AS map: outbound groups by autonomous system when it covers the address.
    pub asmap: Option<Arc<asmap::AsMap>>,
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
            max_inbound_per_address: DEFAULT_INBOUND_PER_ADDRESS,
            asmap: None,
        }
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
    use libp2p::{allow_block_list, connection_limits, gossipsub, identify, kad, ping, request_response};

    #[derive(NetworkBehaviour)]
    pub(crate) struct Behaviour {
        pub(crate) limits: connection_limits::Behaviour,
        pub(crate) blocked: allow_block_list::Behaviour<allow_block_list::BlockedPeers>,
        pub(crate) gossip: gossipsub::Behaviour,
        pub(crate) kad: kad::Behaviour<kad::store::MemoryStore>,
        pub(crate) identify: identify::Behaviour,
        pub(crate) ping: ping::Behaviour,
        pub(crate) sync: request_response::cbor::Behaviour<SyncRequest, SyncResponse>,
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

/// Starts the swarm in a background task.
#[allow(clippy::too_many_lines, reason = "one swarm set-up and one select loop, kept together for readability")]
pub fn spawn(config: P2pConfig) -> Result<P2pHandle, P2pError> {
    let chain = config.chain_id;
    let kad_protocol = protocol(format!("/swanomaly/{chain}/kad/1.0.0"))?;
    let sync_protocol = protocol(format!("/swanomaly/{chain}/sync/1"))?;
    let limits = connection_limits::ConnectionLimits::default()
        .with_max_established_incoming(Some(config.max_inbound))
        .with_max_established_outgoing(Some(config.max_outbound))
        .with_max_established_per_peer(Some(2));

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
    for addr in config.listen {
        swarm.listen_on(addr).map_err(setup)?;
    }
    for addr in config.bootnodes {
        if let Some(libp2p::multiaddr::Protocol::P2p(peer)) = addr.iter().last() {
            swarm.behaviour_mut().kad.add_address(&peer, addr.clone());
        }
        swarm.dial(addr).map_err(setup)?;
    }
    for addr in config.seeds {
        if let Err(e) = swarm.dial(addr) {
            tracing::debug!(error = %e, "seed dial failed");
        }
    }
    let asmap = config.asmap;
    let mut inbound = InboundLimiter::new(config.max_inbound_per_address);

    let peer_id = *swarm.local_peer_id();
    let (cmd_tx, mut cmd_rx) = mpsc::channel::<Command>(1_024);
    let (ev_tx, ev_rx) = mpsc::channel::<Event>(1_024);
    tokio::spawn(async move {
        let mut pending: BTreeMap<u64, request_response::ResponseChannel<SyncResponse>> = BTreeMap::new();
        let mut groups: BTreeMap<Vec<u8>, std::collections::BTreeSet<PeerId>> = BTreeMap::new();
        let mut next_id = 0u64;
        let mut bootstrap = tokio::time::interval(Duration::from_secs(300));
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
                            (num_established.get() == 1).then_some(Event::Connected(peer_id))
                        }
                        SwarmEvent::ConnectionClosed { peer_id, num_established: 0, .. } => {
                            for members in groups.values_mut() {
                                members.remove(&peer_id);
                            }
                            inbound.remove(&peer_id);
                            Some(Event::Disconnected(peer_id))
                        }
                        SwarmEvent::Behaviour(BehaviourEvent::Gossip(gossipsub::Event::Message {
                            propagation_source, message_id, message,
                        })) => {
                            if message.topic == blocks.hash() {
                                Some(Event::Block { id: message_id, from: propagation_source, data: message.data })
                            } else if message.topic == shares.hash() {
                                Some(Event::Share { id: message_id, from: propagation_source, data: message.data })
                            } else if message.topic == txs.hash() {
                                Some(Event::Transaction { id: message_id, from: propagation_source, data: message.data })
                            } else {
                                None
                            }
                        }
                        SwarmEvent::Behaviour(BehaviourEvent::Identify(identify::Event::Received { peer_id, info, .. })) => {
                            for addr in info.listen_addrs {
                                swarm.behaviour_mut().kad.add_address(&peer_id, addr);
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
                    if let Some(e) = out && ev_tx.send(e).await.is_err() {
                        break;
                    }
                }
                _ = bootstrap.tick() => {
                    let _ = swarm.behaviour_mut().kad.bootstrap();
                }
            }
        }
    });
    Ok(P2pHandle { commands: cmd_tx, events: ev_rx, peer_id })
}

#[cfg(test)]
mod tests {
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
                        let response = SyncResponse::Status { genesis: [1; 32], height: 7, tip: [2; 32] };
                        a.commands.send(Command::Respond { id, response }).await.unwrap();
                    }
                }
                Some(e) = b.events.recv() => match e {
                    Event::Response { response: SyncResponse::Status { height, .. }, .. } => {
                        assert_eq!(height, 7);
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
