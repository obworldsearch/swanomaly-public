//! The work guard (`behind`) against peers that are honest, lie, stall or vanish: the network events are fed to the node by hand, so that
//! each case is exact and the clocks can be aged. The same cases with real processes are in an internal working paper.

use std::collections::BTreeSet;

use rand::SeedableRng;
use rand::rngs::StdRng;
use swanomaly_p2p::PeerId;
use swanomaly_state::genesis::Genesis;

use super::*;
use crate::devnet::DEVNET_GENESIS_TIME;

/// A node at the genesis, a chain of `blocks` blocks that an honest peer holds, and the network side of the node.
struct Rig {
    shared: Shared,
    ahead: Shared,
    net: NetState,
    commands: mpsc::Sender<Command>,
    sent: mpsc::Receiver<Command>,
    keys: Arc<DevnetKeys>,
    genesis: Genesis,
    _dirs: (tempfile::TempDir, tempfile::TempDir),
}

impl Rig {
    fn new(blocks: u64) -> Rig {
        let keys = Arc::new(DevnetKeys::derive().unwrap());
        let genesis = swanomaly_state::genesis::build(&keys.genesis_config().unwrap()).unwrap();
        let dirs = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let node = |dir: &std::path::Path| {
            Shared::new(Node::open(dir, Some(&genesis)).unwrap(), None).with_devnet(Arc::clone(&keys))
        };
        let (ahead, shared) = (node(dirs.0.path()), node(dirs.1.path()));
        shared.set_template_budget(1_000_000, Duration::from_millis(1));
        let mut rng = StdRng::seed_from_u64(11);
        for i in 1..=blocks {
            produce_block_at(&ahead, &keys, &mut rng, DEVNET_GENESIS_TIME + 120 * i).unwrap();
        }
        let (commands, sent) = mpsc::channel(4096);
        Rig { shared, ahead, net: NetState::default(), commands, sent, keys, genesis, _dirs: dirs }
    }

    fn served(&self) -> bool {
        match (&self.shared as &dyn Backend).template(self.keys.miner_address()) {
            Ok(_) => true,
            Err(e) => {
                assert_eq!(e.code, swanomaly_rpc::codes::NOT_SYNCED, "{e}");
                false
            }
        }
    }

    fn height(&self) -> u64 {
        self.shared.lock().unwrap().chain.height()
    }

    async fn event(&mut self, event: Event) {
        on_p2p(&self.shared, &self.commands, &mut self.net, event).await;
    }

    async fn connect(&mut self) -> PeerId {
        let peer = PeerId::random();
        self.event(Event::Connected(peer)).await;
        peer
    }

    async fn hear(&mut self, peer: PeerId, response: SyncResponse) {
        on_response(&self.shared, &self.commands, &mut self.net, peer, response).await;
    }

    async fn tick(&mut self) {
        on_sync_tick(&mut self.net, &self.commands).await;
        self.shared.note_claims(&self.net);
    }

    /// A claim of a chain far longer and heavier than anything real; each call shows another tip.
    async fn lie(&mut self, peer: PeerId, tip: u8) {
        let claim = SyncResponse::Status {
            genesis: self.genesis.hash,
            height: 1_000_000,
            tip: [tip; 32],
            tip_work: [0xff; 32],
        };
        self.hear(peer, claim).await;
    }

    /// What the honest peer answers to `request`.
    async fn honest(&mut self, peer: PeerId, request: SyncRequest) {
        let response = answer(&self.ahead, request).await.unwrap();
        self.hear(peer, response).await;
    }

    async fn honest_status(&mut self, peer: PeerId) {
        self.honest(peer, SyncRequest::Status).await;
    }

    async fn honest_headers(&mut self, peer: PeerId, from_height: u64) {
        self.honest(peer, SyncRequest::Headers { from_height, count: SYNC_MAX_HEADERS }).await;
    }

    async fn honest_blocks(&mut self, peer: PeerId, from_height: u64, count: u32) {
        self.honest(peer, SyncRequest::Blocks { from_height, count }).await;
    }

    /// The peers asked for headers since the last call, and those banned.
    fn drain(&mut self) -> (BTreeSet<PeerId>, BTreeSet<PeerId>) {
        let (mut asked, mut banned) = (BTreeSet::new(), BTreeSet::new());
        while let Ok(command) = self.sent.try_recv() {
            match command {
                Command::Request { peer, request: SyncRequest::Headers { .. } } => {
                    asked.insert(peer);
                }
                Command::Ban(peer) => {
                    banned.insert(peer);
                }
                _ => {}
            }
        }
        (asked, banned)
    }

    /// The peers asked for bodies since the last call.
    fn bodies_asked(&mut self) -> BTreeSet<PeerId> {
        let mut asked = BTreeSet::new();
        while let Ok(command) = self.sent.try_recv() {
            if let Command::Request { peer, request: SyncRequest::BlocksByHash { .. } } = command {
                asked.insert(peer);
            }
        }
        asked
    }

    /// Makes the current sync look as if it had not moved for longer than it may.
    fn age_the_sync(&mut self) {
        let past = Instant::now().checked_sub(SYNC_STALE + Duration::from_secs(5));
        assert!(past.is_some(), "the clock of this machine is too young for the test");
        self.net.sync_since = past;
        self.net.progress = None;
    }

    /// `count` headers that link to the genesis and win their own ticket at the easiest difficulty: nothing but a few hashes to make.
    fn fabricated_headers(&self, count: u64) -> Vec<Vec<u8>> {
        let real = answer_headers(&self.ahead, 1);
        let mut prev = self.genesis.hash;
        let mut out = Vec::new();
        for height in 1..=count {
            let mut header = real.clone();
            header.height = height;
            header.prev_hash = prev;
            header.difficulty_bits = swanomaly_primitives::params::L_MIN.max(header.rarity_bits);
            let template = header.template().hash().unwrap();
            let mut n = 0u64;
            loop {
                header.trace_digest = [0; 32];
                header.trace_digest[..8].copy_from_slice(&n.to_le_bytes());
                let ticket = swanomaly_consensus::lottery::ticket(&header.trace_digest, &template);
                if swanomaly_consensus::lottery::ticket_wins_block(&ticket, header.difficulty_bits, header.rarity_bits)
                {
                    break;
                }
                n += 1;
            }
            prev = header.hash().unwrap();
            out.push(swanomaly_primitives::hash::encode(&header).unwrap());
        }
        out
    }
}

fn answer_headers(shared: &Shared, height: u64) -> BlockHeader {
    let node = shared.lock().unwrap();
    let hash = node.chain.hash_at(height).unwrap();
    node.chain.header(&hash).unwrap().clone()
}

#[tokio::test]
async fn claims_never_stop_mining_whether_one_two_or_many_peers_lie() {
    // With no honest peer at all this is a node eclipsed by a majority: it keeps serving work.
    for liars in [1, 2, 3, 40] {
        let mut rig = Rig::new(0);
        assert!(rig.served(), "genesis start with no peer");
        for i in 0..liars {
            let peer = rig.connect().await;
            rig.lie(peer, i).await;
            assert!(rig.served(), "{liars} liars, after claim {i}");
        }
        rig.tick().await;
        assert!(rig.served());
    }
}

#[tokio::test]
async fn liars_among_honest_peers_change_nothing() {
    let mut rig = Rig::new(0);
    let honest = rig.connect().await;
    rig.honest_status(honest).await;
    for i in 0..5 {
        let liar = rig.connect().await;
        rig.lie(liar, i).await;
    }
    assert!(rig.served());
}

#[tokio::test]
async fn a_node_that_falls_behind_holds_work_until_it_is_in_step() {
    let mut rig = Rig::new(10);
    let honest = rig.connect().await;
    rig.honest_status(honest).await;
    assert!(rig.served(), "a claim alone, even an honest one, holds nothing");
    rig.honest_headers(honest, 1).await;
    rig.honest_blocks(honest, 1, 3).await;
    assert!(rig.served(), "three blocks are within the margin");
    rig.honest_blocks(honest, 4, 2).await;
    assert!(!rig.served(), "five real blocks arrived and five more are claimed");
    assert!(
        (&rig.shared.clone().with_mine_while_behind(true) as &dyn Backend).template(rig.keys.miner_address()).is_ok()
    );
    rig.honest_blocks(honest, 6, 5).await;
    assert_eq!(rig.height(), 10);
    assert!(rig.served(), "in step: mining resumes by itself");
}

/// Once a catch-up is over, its blocks cannot be used by a peer that lies afterwards.
#[tokio::test]
async fn a_liar_cannot_use_a_catch_up_that_is_over() {
    let mut rig = Rig::new(8);
    let honest = rig.connect().await;
    rig.honest_status(honest).await;
    rig.honest_headers(honest, 1).await;
    rig.honest_blocks(honest, 1, 8).await;
    assert_eq!(rig.height(), 8);
    for i in 0..2 {
        let liar = rig.connect().await;
        rig.lie(liar, i).await;
        assert!(rig.served());
    }
}

#[tokio::test]
async fn losing_every_connection_releases_work() {
    let mut rig = Rig::new(10);
    let honest = rig.connect().await;
    rig.honest_status(honest).await;
    rig.honest_headers(honest, 1).await;
    rig.honest_blocks(honest, 1, 5).await;
    assert!(!rig.served());
    rig.event(Event::Disconnected(honest)).await;
    assert!(rig.served(), "with nobody there, nothing says the node is behind");
    // Back again: the catch-up resumes and ends.
    let again = rig.connect().await;
    rig.honest_status(again).await;
    rig.honest_headers(again, 6).await;
    rig.honest_blocks(again, 6, 5).await;
    assert_eq!(rig.height(), 10);
    assert!(rig.served());
}

#[tokio::test]
async fn a_sync_that_stalls_releases_work_without_the_operator() {
    let mut rig = Rig::new(10);
    let honest = rig.connect().await;
    rig.honest_status(honest).await;
    rig.honest_headers(honest, 1).await;
    rig.honest_blocks(honest, 1, 5).await;
    assert!(!rig.served());
    // Nothing more comes. After SYNC_STALE the sync is dropped and its peer doubted: its claim no longer counts.
    rig.age_the_sync();
    rig.tick().await;
    assert!(rig.net.is_doubted(honest) && rig.net.idle());
    assert!(rig.served());
    // The doubt ends; the peer is tried again although neither tip has changed, and the node gets there.
    tokio::time::sleep(DOUBT_FIRST + Duration::from_millis(200)).await;
    rig.drain();
    rig.tick().await;
    rig.honest_status(honest).await;
    assert!(rig.drain().0.contains(&honest), "asked again");
    rig.honest_headers(honest, 6).await;
    rig.honest_blocks(honest, 6, 5).await;
    assert_eq!(rig.height(), 10);
    assert!(rig.served());
}

#[tokio::test]
async fn a_peer_that_announces_and_never_answers_loses_its_turn() {
    let mut rig = Rig::new(10);
    let liar = rig.connect().await;
    let honest = rig.connect().await;
    rig.drain();
    rig.lie(liar, 1).await;
    assert!(rig.drain().0.contains(&liar));
    rig.event(Event::RequestFailed { peer: liar }).await;
    assert!(rig.net.is_doubted(liar));
    // A new tip does not give it another turn: the honest peer gets the sync.
    rig.lie(liar, 2).await;
    assert!(rig.drain().0.is_empty());
    rig.honest_status(honest).await;
    assert!(rig.drain().0.contains(&honest));
    assert!(rig.served());
}

/// Liars answer faster than anyone; the turn still goes to the peer that has let us down least, then to the one known longest.
#[tokio::test]
async fn an_honest_peer_is_not_starved_by_liars_that_answer_first() {
    let mut rig = Rig::new(10);
    let first = rig.connect().await;
    let honest = rig.connect().await;
    rig.lie(first, 1).await;
    rig.honest_status(honest).await;
    rig.event(Event::RequestFailed { peer: first }).await;
    rig.drain();
    // The liar's doubt is over and it answers before the honest peer does: the honest peer is asked all the same.
    rig.net.doubted.get_mut(&first).unwrap().until = Instant::now();
    rig.lie(first, 2).await;
    let asked = rig.drain().0;
    assert!(asked.contains(&honest) && !asked.contains(&first), "{asked:?}");
    // A new identity, with a clean record, does not pass a peer known longer.
    rig.event(Event::Disconnected(first)).await;
    rig.net.reset();
    rig.net.attempted.clear();
    let fresh = rig.connect().await;
    rig.drain();
    rig.lie(fresh, 3).await;
    let asked = rig.drain().0;
    assert!(asked.contains(&honest) && !asked.contains(&fresh), "{asked:?}");
}

/// Bodies are spread over the peers. A silent one must not hold up the sync with an honest one, nor get it blamed.
#[tokio::test]
async fn a_body_that_a_silent_peer_does_not_send_is_asked_of_the_sync_source() {
    let mut rig = Rig::new(10);
    let silent = rig.connect().await;
    let honest = rig.connect().await;
    rig.honest_status(honest).await;
    // The first body batch goes to the silent peer.
    rig.net.next_peer = rig.net.peers.iter().position(|p| *p == silent).unwrap();
    rig.honest_headers(honest, 1).await;
    assert_eq!(rig.bodies_asked(), BTreeSet::from([silent]));
    rig.event(Event::RequestFailed { peer: silent }).await;
    assert_eq!(rig.bodies_asked(), BTreeSet::from([honest]), "at once, and of the source");
    rig.honest_blocks(honest, 1, 10).await;
    assert_eq!(rig.height(), 10);
    assert!(!rig.net.is_doubted(honest));
}

#[tokio::test]
async fn headers_that_nobody_can_serve_hold_nothing_and_are_given_up() {
    let mut rig = Rig::new(10);
    let liar = rig.connect().await;
    rig.lie(liar, 1).await;
    let fake = rig.fabricated_headers(200);
    rig.hear(liar, SyncResponse::Headers(fake)).await;
    assert!(!rig.net.idle(), "the fabricated headers pass the cheap checks: their bodies are asked for");
    assert!(rig.served());
    // The body request times out first, as on a real network: the liar is still the one the sync is held against.
    rig.event(Event::RequestFailed { peer: liar }).await;
    rig.age_the_sync();
    rig.tick().await;
    assert!(rig.net.is_doubted(liar) && rig.net.idle() && rig.net.sync_peer.is_none());
    assert!(rig.served());
    let honest = rig.connect().await;
    rig.honest_status(honest).await;
    rig.honest_headers(honest, 1).await;
    rig.honest_blocks(honest, 1, 10).await;
    assert_eq!(rig.height(), 10, "the honest peer is followed at once");
}

#[tokio::test]
async fn invalid_headers_hold_nothing_and_their_sender_is_doubted() {
    let mut rig = Rig::new(10);
    let mut losing = answer_headers(&rig.ahead, 1);
    losing.trace_digest = [0x5a; 32];
    for bad in [vec![vec![1u8; 40]], vec![swanomaly_primitives::hash::encode(&losing).unwrap()]] {
        let liar = rig.connect().await;
        rig.lie(liar, 1).await;
        rig.hear(liar, SyncResponse::Headers(bad)).await;
        assert!(rig.net.is_doubted(liar) && rig.net.idle() && rig.net.sync_peer.is_none());
        assert!(rig.served());
    }
}

#[tokio::test]
async fn invalid_blocks_hold_nothing_and_their_sender_is_banned() {
    let mut rig = Rig::new(10);
    let liar = rig.connect().await;
    rig.lie(liar, 1).await;
    rig.honest_headers(liar, 1).await;
    // The real blocks, their bodies spoilt: the header is the one asked for, the content is not what it commits to.
    let SyncResponse::Blocks(mut raw) =
        answer(&rig.ahead, SyncRequest::Blocks { from_height: 1, count: 10 }).await.unwrap()
    else {
        panic!("blocks expected")
    };
    for bytes in &mut raw {
        let mut block = Block::try_from_slice(bytes).unwrap();
        let template = block.header.template();
        block.body.share_payouts.push(ShareLeaf { template, nonce: [1; 32], trace_digest: [2; 32], ticket: [3; 32] });
        *bytes = swanomaly_primitives::hash::encode(&block).unwrap();
    }
    rig.drain();
    rig.hear(liar, SyncResponse::Blocks(raw)).await;
    assert!(rig.drain().1.contains(&liar), "banned");
    assert!(rig.net.is_doubted(liar));
    assert_eq!(rig.height(), 0);
    assert!(rig.served());
}

#[tokio::test]
async fn the_doubt_grows_and_stays_bounded() {
    let mut rig = Rig::new(0);
    let liar = PeerId::random();
    for strikes in 1..=20 {
        rig.net.doubt(liar);
        let left = rig.net.doubted[&liar].until.saturating_duration_since(Instant::now());
        assert!(left <= DOUBT_MAX, "strike {strikes}: {left:?}");
    }
    assert_eq!(rig.net.doubted[&liar].strikes, 20);
    for _ in 0..DOUBTED_CAP + 100 {
        rig.net.doubt(PeerId::random());
    }
    assert!(rig.net.doubted.len() <= DOUBTED_CAP);
}

#[tokio::test]
async fn where_a_peer_is_required_no_work_is_served_without_one_however_long() {
    let mut rig = Rig::new(0);
    rig.shared = rig.shared.clone().with_startup_hold(Duration::from_millis(100)).with_peer_required();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(!rig.served(), "the start-up wait is over, but there is still no peer");
    let honest = rig.connect().await;
    rig.honest_status(honest).await;
    assert!(rig.served(), "a peer in step");
}

#[tokio::test]
async fn at_start_up_work_waits_for_the_peers_but_not_for_long() {
    let mut rig = Rig::new(0);
    rig.shared = rig.shared.clone().with_startup_hold(Duration::from_secs(2));
    assert!(!rig.served(), "nobody has reported yet");
    let honest = rig.connect().await;
    rig.honest_status(honest).await;
    assert!(rig.served(), "a peer in step ends the wait");

    let mut rig = Rig::new(0);
    rig.shared = rig.shared.clone().with_startup_hold(Duration::from_secs(2));
    for i in 0..2 {
        let liar = rig.connect().await;
        rig.lie(liar, i).await;
    }
    assert!(!rig.served(), "claimed to be far behind, and the wait is not over");
    tokio::time::sleep(Duration::from_millis(2_100)).await;
    assert!(rig.served(), "claims cannot stretch the wait");
}
