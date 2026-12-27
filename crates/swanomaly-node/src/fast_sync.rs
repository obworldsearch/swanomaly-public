//! Fast sync from a state snapshot (§6.18, §19.7, ADR 0020).
//!
//! A new node starts from a trusted checkpoint `height:hash` (from the operator, an explorer or
//! a node they run). It downloads the headers from genesis to that height and checks that they
//! link and that the last one has the checkpoint hash, so every header up to it is
//! authenticated. It then downloads the snapshot of that height in 1 MB chunks from every peer
//! that offers it, checks each chunk against the offer, rebuilds the state and accepts it only
//! if its root is the checkpoint header's `state_root`. The database then holds the headers,
//! that state and the tip at the checkpoint, like a node pruned below it, and normal sync
//! validates every block after it.
//!
//! Header checks cannot cover the work behind blocks before the checkpoint: Swanomaly headers are
//! proven by the winning attempt each block carries; replaying them all is what a full sync does. The checkpoint is the trust anchor, as in
//! other snapshot-based syncs.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::Path;
use std::str::FromStr;
use std::time::{Duration, Instant};

use borsh::BorshDeserialize;

use swanomaly_p2p::{
    Command, Event, P2pHandle, PeerId, SNAPSHOT_CHUNK, SYNC_MAX_HEADERS, SnapshotOffer, SyncRequest, SyncResponse,
};
use swanomaly_primitives::block::BlockHeader;
use swanomaly_primitives::hash::Hash;

use crate::snapshot::{Snapshot, chunk_hash};

/// Chunk requests in flight per peer.
const PER_PEER: usize = 4;
/// Time before an unanswered request goes to another peer.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
/// Time to collect snapshot offers before choosing one.
const OFFER_WINDOW: Duration = Duration::from_secs(5);

/// A trusted block: `height:hash` with the hash in hex.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Checkpoint {
    /// Height.
    pub height: u64,
    /// Block hash.
    pub hash: Hash,
}

impl FromStr for Checkpoint {
    type Err = String;

    fn from_str(s: &str) -> Result<Checkpoint, String> {
        let (height, hash) = s.split_once(':').ok_or("expected <height>:<block hash in hex>")?;
        let height = height.parse().map_err(|_| "bad height")?;
        let hash = hex::decode(hash).ok().and_then(|b| b.try_into().ok()).ok_or("bad block hash")?;
        if height == 0 {
            return Err("the checkpoint must be above genesis".into());
        }
        Ok(Checkpoint { height, hash })
    }
}

/// Why fast sync stops.
#[derive(Debug, thiserror::Error)]
pub enum FastSyncError {
    /// The headers lead to another block at the checkpoint height.
    #[error("the header chain reaches {0} at the checkpoint height, not the checkpoint")]
    CheckpointMismatch(String),
    /// The downloaded snapshot does not rebuild the checkpoint's state.
    #[error("no snapshot offered at the checkpoint rebuilds its state root")]
    BadSnapshot,
    /// The P2P task stopped.
    #[error("the network stopped")]
    NetworkStopped,
    /// Database failure.
    #[error("database: {0}")]
    Db(#[from] crate::db::DbError),
}

/// Checks a batch of headers that must continue `prev` (hash, height) on this chain.
fn link_headers(raw: &[Vec<u8>], mut prev: (Hash, u64), chain_id: u32, until: u64) -> Option<Vec<(Hash, BlockHeader)>> {
    let mut out = Vec::with_capacity(raw.len());
    for bytes in raw {
        if prev.1 >= until {
            break;
        }
        let header = BlockHeader::try_from_slice(bytes).ok()?;
        let hash = header.hash().ok()?;
        if header.height != prev.1 + 1 || header.prev_hash != prev.0 || header.chain_id != chain_id {
            return None;
        }
        prev = (hash, header.height);
        out.push((hash, header));
    }
    Some(out)
}

enum Phase {
    Headers,
    Offers { since: Instant },
    Chunks { offer: SnapshotOffer },
}

/// The largest snapshot a peer may offer (2 GiB): a state far above what the chain holds is not downloaded.
const MAX_SNAPSHOT_BYTES: u64 = 2 * 1024 * 1024 * 1024;
/// Different peers whose header chain disagrees with the checkpoint before the checkpoint itself is taken for wrong.
const MISMATCH_PEERS: usize = 3;

/// Whether an offer is consistent: a bounded size and exactly the chunks of that size (review 2026-12-19, M1).
fn offer_is_sane(o: &SnapshotOffer) -> bool {
    o.size > 0 && o.size <= MAX_SNAPSHOT_BYTES && o.chunk_hashes.len() as u64 == o.size.div_ceil(SNAPSHOT_CHUNK as u64)
}

/// Offers grouped by content (size and chunk hashes), with how many peers sent each.
type Votes = BTreeMap<(u64, Vec<[u8; 32]>), (usize, SnapshotOffer)>;

struct Boot {
    genesis: Hash,
    checkpoint: Checkpoint,
    peers: BTreeSet<PeerId>,
    headers: Vec<(Hash, BlockHeader)>,
    header_request: Option<(PeerId, Instant)>,
    bad_header_peers: BTreeSet<PeerId>,
    offers: BTreeMap<PeerId, SnapshotOffer>,
    rejected_offers: Vec<SnapshotOffer>,
    phase: Phase,
    chunks: Vec<Option<Vec<u8>>>,
    queue: VecDeque<u32>,
    in_flight: BTreeMap<u32, (PeerId, Instant)>,
    bad_chunk_peers: BTreeSet<PeerId>,
    /// Peers whose header chain ended at the checkpoint height with another hash.
    mismatch_peers: BTreeSet<PeerId>,
}

impl Boot {
    fn new(genesis: Hash, checkpoint: Checkpoint) -> Boot {
        Boot {
            genesis,
            checkpoint,
            peers: BTreeSet::new(),
            headers: Vec::new(),
            header_request: None,
            bad_header_peers: BTreeSet::new(),
            offers: BTreeMap::new(),
            rejected_offers: Vec::new(),
            phase: Phase::Headers,
            chunks: Vec::new(),
            queue: VecDeque::new(),
            in_flight: BTreeMap::new(),
            bad_chunk_peers: BTreeSet::new(),
            mismatch_peers: BTreeSet::new(),
        }
    }

    /// A peer's headers reached the checkpoint height with a hash that is not the checkpoint: its chain is dropped with everything it sent, the
    /// peer is not asked again, and the headers start over with the others. Only when `MISMATCH_PEERS` different peers disagree is the checkpoint
    /// taken for wrong (review 2026-12-19, M1: one peer used to end the node, with headers that carry no proof of work).
    fn on_wrong_checkpoint(&mut self, peer: PeerId, hash: Hash) -> Result<(), FastSyncError> {
        self.mismatch_peers.insert(peer);
        self.bad_header_peers.insert(peer);
        self.headers.clear();
        self.header_request = None;
        if self.mismatch_peers.len() >= MISMATCH_PEERS {
            return Err(FastSyncError::CheckpointMismatch(hex::encode(hash)));
        }
        tracing::warn!(%peer, "a peer's headers do not reach the checkpoint; asking the others");
        Ok(())
    }

    fn tip(&self) -> (Hash, u64) {
        self.headers.last().map_or((self.genesis, 0), |(h, hd)| (*h, hd.height))
    }

    fn checkpoint_header(&self) -> Option<&BlockHeader> {
        self.headers.last().map(|(_, h)| h).filter(|h| h.height == self.checkpoint.height)
    }

    async fn send(commands: &tokio::sync::mpsc::Sender<Command>, peer: PeerId, request: SyncRequest) {
        let _ = commands.send(Command::Request { peer, request }).await;
    }

    async fn request_headers(&mut self, commands: &tokio::sync::mpsc::Sender<Command>) {
        if self.header_request.is_some() || !matches!(self.phase, Phase::Headers) {
            return;
        }
        let Some(peer) = self.peers.iter().find(|p| !self.bad_header_peers.contains(p)).copied() else { return };
        let from_height = self.tip().1 + 1;
        let left = u32::try_from(self.checkpoint.height - self.tip().1).unwrap_or(u32::MAX);
        Self::send(commands, peer, SyncRequest::Headers { from_height, count: left.min(SYNC_MAX_HEADERS) }).await;
        self.header_request = Some((peer, Instant::now()));
    }

    async fn ask_offers(&mut self, commands: &tokio::sync::mpsc::Sender<Command>) {
        self.offers.clear();
        self.phase = Phase::Offers { since: Instant::now() };
        for peer in &self.peers {
            Self::send(commands, *peer, SyncRequest::SnapshotList).await;
        }
        tracing::info!(
            height = self.checkpoint.height,
            peers = self.peers.len(),
            "headers verified; asking for snapshots"
        );
    }

    /// The offer most peers agree on, excluding offers that already failed.
    fn choose_offer(&self) -> Option<SnapshotOffer> {
        let mut votes: Votes = BTreeMap::new();
        for o in self.offers.values().filter(|o| !self.rejected_offers.contains(o)) {
            votes.entry((o.size, o.chunk_hashes.clone())).or_insert((0, o.clone())).0 += 1;
        }
        votes.into_values().max_by_key(|(n, _)| *n).map(|(_, o)| o)
    }

    async fn request_chunks(&mut self, commands: &tokio::sync::mpsc::Sender<Command>) {
        let Phase::Chunks { offer } = &self.phase else { return };
        let height = offer.height;
        let servers: Vec<PeerId> = self
            .offers
            .iter()
            .filter(|(p, o)| *o == offer && self.peers.contains(p) && !self.bad_chunk_peers.contains(p))
            .map(|(p, _)| *p)
            .collect();
        for peer in servers {
            while self.in_flight.values().filter(|(p, _)| *p == peer).count() < PER_PEER {
                let Some(index) = self.queue.pop_front() else { return };
                self.in_flight.insert(index, (peer, Instant::now()));
                Self::send(commands, peer, SyncRequest::SnapshotChunk { height, index }).await;
            }
        }
    }

    fn requeue(&mut self, which: impl Fn(&PeerId, &Instant) -> bool) {
        let gone: Vec<u32> = self.in_flight.iter().filter(|(_, (p, t))| which(p, t)).map(|(i, _)| *i).collect();
        for i in gone {
            self.in_flight.remove(&i);
            self.queue.push_back(i);
        }
        if self.header_request.as_ref().is_some_and(|(p, t)| which(p, t)) {
            self.header_request = None;
        }
    }

    fn start_chunks(&mut self, offer: SnapshotOffer) {
        tracing::info!(
            height = offer.height,
            bytes = offer.size,
            chunks = offer.chunk_hashes.len(),
            "downloading snapshot"
        );
        self.chunks = vec![None; offer.chunk_hashes.len()];
        self.queue = (0..u32::try_from(offer.chunk_hashes.len()).unwrap_or(0)).collect();
        self.in_flight.clear();
        self.phase = Phase::Chunks { offer };
    }

    /// The assembled snapshot, if it rebuilds the checkpoint's state.
    fn finish(&self) -> Option<Snapshot> {
        let bytes: Vec<u8> = self.chunks.iter().flatten().flatten().copied().collect();
        let snapshot = Snapshot::try_from_slice(&bytes).ok()?;
        let header = self.checkpoint_header()?;
        (snapshot.height == self.checkpoint.height
            && snapshot.block_hash == self.checkpoint.hash
            && snapshot.state_root == header.state_root
            && snapshot.verify().is_ok())
        .then_some(snapshot)
    }
}

/// Answers inbound requests while the node has no chain to serve.
fn empty_answer(genesis: Hash, request: &SyncRequest) -> SyncResponse {
    match request {
        SyncRequest::Status => SyncResponse::Status { genesis, height: 0, tip: genesis, tip_work: [0; 32] },
        SyncRequest::Headers { .. } => SyncResponse::Headers(Vec::new()),
        SyncRequest::Blocks { .. } | SyncRequest::BlocksByHash { .. } => SyncResponse::Blocks(Vec::new()),
        SyncRequest::SnapshotList => SyncResponse::Snapshots(Vec::new()),
        SyncRequest::SnapshotChunk { height, index } => {
            SyncResponse::Chunk { height: *height, index: *index, data: Vec::new() }
        }
    }
}

/// Runs fast sync to `checkpoint` and installs the snapshot into the database at `db_path`.
/// Returns the peers connected at the end, which normal sync takes over.
#[allow(clippy::too_many_lines, reason = "one event loop over the three phases, kept together")]
pub async fn bootstrap(
    db_path: &Path,
    genesis: Hash,
    chain_id: u32,
    checkpoint: Checkpoint,
    p2p: &mut P2pHandle,
) -> Result<Vec<PeerId>, FastSyncError> {
    let commands = p2p.commands.clone();
    let mut boot = Boot::new(genesis, checkpoint);
    tracing::info!(height = checkpoint.height, hash = %hex::encode(checkpoint.hash), "fast sync to checkpoint");
    let mut ticker = tokio::time::interval(Duration::from_secs(1));
    loop {
        tokio::select! {
            event = p2p.events.recv() => {
                let Some(event) = event else { return Err(FastSyncError::NetworkStopped) };
                match event {
                    Event::Listening(addr) => tracing::info!(%addr, "p2p listening"),
                    Event::Connected(peer) => {
                        boot.peers.insert(peer);
                        if matches!(boot.phase, Phase::Offers { .. }) {
                            Boot::send(&commands, peer, SyncRequest::SnapshotList).await;
                        }
                    }
                    Event::Disconnected(peer) => {
                        boot.peers.remove(&peer);
                        boot.requeue(|p, _| *p == peer);
                    }
                    Event::Block { id, from, .. } | Event::Transaction { id, from, .. } | Event::Share { id, from, .. } => {
                        let _ = commands.send(Command::Ignore { id, from }).await;
                    }
                    Event::Request { id, request, .. } => {
                        let _ = commands.send(Command::Respond { id, response: empty_answer(genesis, &request) }).await;
                    }
                    Event::RequestFailed { peer } => boot.requeue(|p, _| *p == peer),
                    Event::Response { peer, response } => match response {
                        SyncResponse::Headers(raw) if boot.header_request.is_some_and(|(p, _)| p == peer) => {
                            boot.header_request = None;
                            match link_headers(&raw, boot.tip(), chain_id, checkpoint.height) {
                                Some(batch) if !batch.is_empty() => {
                                    boot.headers.extend(batch);
                                    let (hash, height) = boot.tip();
                                    if height == checkpoint.height {
                                        if hash == checkpoint.hash {
                                            boot.ask_offers(&commands).await;
                                        } else {
                                            boot.on_wrong_checkpoint(peer, hash)?;
                                        }
                                    } else if height % 20_000 < u64::from(SYNC_MAX_HEADERS) {
                                        tracing::info!(height, target = checkpoint.height, "headers");
                                    }
                                }
                                _ => {
                                    tracing::debug!(%peer, "useless header batch; trying another peer");
                                    boot.bad_header_peers.insert(peer);
                                }
                            }
                        }
                        SyncResponse::Snapshots(offers) => {
                            let wanted = boot.checkpoint_header().map(|h| h.state_root);
                            if let Some(o) = offers.into_iter().find(|o| {
                                o.height == checkpoint.height
                                    && o.block_hash == checkpoint.hash
                                    && Some(o.state_root) == wanted
                                    && offer_is_sane(o)
                            }) {
                                boot.offers.insert(peer, o);
                            }
                        }
                        SyncResponse::Chunk { height, index, data } => {
                            let Phase::Chunks { offer } = &boot.phase else { continue };
                            if height != offer.height || boot.in_flight.get(&index).is_none_or(|(p, _)| *p != peer) {
                                continue;
                            }
                            boot.in_flight.remove(&index);
                            let expected = offer.chunk_hashes.get(usize::try_from(index).unwrap_or(usize::MAX));
                            let fits = data.len() <= SNAPSHOT_CHUNK;
                            if fits && expected == Some(&chunk_hash(&data)) {
                                if let Some(slot) = boot.chunks.get_mut(usize::try_from(index).unwrap_or(usize::MAX)) {
                                    *slot = Some(data);
                                }
                            } else {
                                tracing::debug!(%peer, index, "bad snapshot chunk; asking another peer");
                                boot.bad_chunk_peers.insert(peer);
                                boot.queue.push_back(index);
                            }
                            if boot.chunks.iter().all(Option::is_some) {
                                if let Some(snapshot) = boot.finish() {
                                    let state = snapshot.entries.into_iter().collect();
                                    crate::db::ChainDb::open(db_path)?.install_snapshot(&boot.headers, &state)?;
                                    tracing::info!(height = checkpoint.height, "snapshot installed; normal sync continues");
                                    return Ok(boot.peers.into_iter().collect());
                                }
                                tracing::warn!("snapshot does not rebuild the checkpoint state; trying another offer");
                                if let Phase::Chunks { offer } = std::mem::replace(&mut boot.phase, Phase::Headers) {
                                    boot.rejected_offers.push(offer);
                                }
                                boot.ask_offers(&commands).await;
                            }
                        }
                        _ => {}
                    },
                }
            }
            _ = ticker.tick() => {
                let now = Instant::now();
                boot.requeue(|_, t| now.duration_since(*t) > REQUEST_TIMEOUT);
                if let Phase::Offers { since } = boot.phase
                    && now.duration_since(since) > OFFER_WINDOW
                {
                    match boot.choose_offer() {
                        Some(offer) => boot.start_chunks(offer),
                        None if boot.rejected_offers.len() > 8 => return Err(FastSyncError::BadSnapshot),
                        None => boot.ask_offers(&commands).await,
                    }
                }
                if boot.bad_header_peers.len() >= boot.peers.len() {
                    boot.bad_header_peers.clear();
                }
            }
        }
        boot.request_headers(&commands).await;
        boot.request_chunks(&commands).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checkpoints_parse() {
        let hash = "ab".repeat(32);
        let cp: Checkpoint = format!("200:{hash}").parse().unwrap();
        assert_eq!((cp.height, cp.hash), (200, [0xab; 32]));
        assert!("200".parse::<Checkpoint>().is_err());
        assert!(format!("0:{hash}").parse::<Checkpoint>().is_err());
        assert!("5:abcd".parse::<Checkpoint>().is_err());
    }

    fn boot() -> Boot {
        Boot::new([1; 32], Checkpoint { height: 200, hash: [0xab; 32] })
    }

    /// Review 2026-12-19, M1: a header chain that ended at the checkpoint height with another hash ended the node ("checkpoint mismatch"), and the
    /// headers carry no proof of work, so any peer could do it for free. The peer is dropped and the headers are asked again from the others;
    /// only when several different peers disagree with the checkpoint is it taken as wrong.
    #[test]
    fn one_peer_that_disagrees_with_the_checkpoint_does_not_end_the_fast_sync() {
        let mut b = boot();
        let peers: Vec<PeerId> = (0..4).map(|_| PeerId::random()).collect();
        assert!(b.on_wrong_checkpoint(peers[0], [7; 32]).is_ok(), "one peer is not enough to give up");
        assert!(b.bad_header_peers.contains(&peers[0]) && b.headers.is_empty() && b.header_request.is_none());
        assert!(b.on_wrong_checkpoint(peers[0], [7; 32]).is_ok(), "the same peer twice is still one peer");
        assert!(b.on_wrong_checkpoint(peers[1], [7; 32]).is_ok());
        assert!(
            matches!(b.on_wrong_checkpoint(peers[2], [7; 32]), Err(FastSyncError::CheckpointMismatch(_))),
            "three different peers: the checkpoint is wrong"
        );
    }

    /// M1: the chunk list of an offer is not tied to its size and its length is not bounded: a peer could name millions of chunks (kept in memory
    /// until the snapshot fails to verify). An offer is sane when its chunks are the chunks of its size and the size is bounded.
    #[test]
    fn an_offer_whose_chunks_do_not_match_its_size_is_refused() {
        let chunks = |n: usize| vec![[0u8; 32]; n];
        let offer = |size: u64, n: usize| SnapshotOffer {
            height: 200,
            block_hash: [0xab; 32],
            state_root: [0; 32],
            size,
            chunk_hashes: chunks(n),
        };
        assert!(offer_is_sane(&offer(2_500_000, 3)));
        assert!(offer_is_sane(&offer(1_000_000, 1)));
        assert!(!offer_is_sane(&offer(2_500_000, 4)), "too many chunks for the size");
        assert!(!offer_is_sane(&offer(2_500_000, 2)), "too few");
        assert!(!offer_is_sane(&offer(0, 1)), "no bytes, one chunk");
        assert!(
            !offer_is_sane(&offer(
                MAX_SNAPSHOT_BYTES + 1,
                usize::try_from((MAX_SNAPSHOT_BYTES + 1).div_ceil(SNAPSHOT_CHUNK as u64)).unwrap()
            )),
            "above the bound"
        );
    }

    #[test]
    fn empty_answers_cover_every_request() {
        let g = [1; 32];
        assert!(matches!(empty_answer(g, &SyncRequest::Status), SyncResponse::Status { height: 0, .. }));
        assert_eq!(
            empty_answer(g, &SyncRequest::SnapshotChunk { height: 4, index: 2 }),
            SyncResponse::Chunk { height: 4, index: 2, data: Vec::new() }
        );
    }
}
