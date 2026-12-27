//! Whether a node should hold back mining work because it is catching up. A block mined on an old tip is lost.
//!
//! This is local policy, not consensus. What a peer says about its chain cannot be checked, and a header proves little by itself (its
//! difficulty and its winning attempt are only checked with the block), so **a claim never holds work back by itself**, however many
//! peers make it. Work is held only while the node is seen to be catching up: a sync is adding blocks to the best chain, each fully
//! validated, faster than the network makes them, and a peer whose claim is not in doubt still shows a heavier chain well above the
//! tip. When the blocks stop coming, the hold ends by itself.
//!
//! The one exception is the start. A node that has peers to dial waits for the first of them to report, and while a peer claims to be
//! far ahead, but never longer than [`STARTUP_HOLD`].
//!
//! On the mainnet a node with peers to reach also waits, without any limit, while it has no peer at all.
//!
//! The age of the tip plays no part: at the genesis, and when the whole network restarts a chain that stood still, work is handed out.

use std::time::{Duration, Instant};

use ruint::aliases::U256;

/// A claim must be more than this many blocks above our tip: a node that is a few blocks late still hands out work.
pub const BEHIND_BLOCKS: u64 = 3;

/// The node is catching up when a sync added more than [`BEHIND_BLOCKS`] blocks to its best chain within this time: four times the
/// pace at which the network makes them.
pub const PROOF_WINDOW: Duration = Duration::from_secs(120);

/// The longest a node waits at start-up for its peers before it hands out work.
pub const STARTUP_HOLD: Duration = Duration::from_secs(30);

const PROOF_BLOCKS: usize = 4;
const _: () = assert!(PROOF_BLOCKS as u64 == BEHIND_BLOCKS + 1);

/// What one connected peer says about its chain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Claim {
    /// Height of the peer's tip.
    pub height: u64,
    /// Total work of the peer's chain.
    pub work: U256,
}

/// The last blocks a sync added to the best chain, each validated in full.
#[derive(Debug, Default, Clone, Copy)]
pub struct Progress {
    /// Oldest first; only as many as it takes to decide.
    times: [Option<Instant>; PROOF_BLOCKS],
}

impl Progress {
    /// A block downloaded by a sync connected to the best chain.
    pub fn note(&mut self, now: Instant) {
        self.times.rotate_left(1);
        self.times[PROOF_BLOCKS - 1] = Some(now);
    }

    /// The sync reached what its peer claimed: nothing is being caught up any more.
    pub fn clear(&mut self) {
        *self = Progress::default();
    }

    fn catching_up(&self, now: Instant) -> bool {
        self.times[0].is_some_and(|at| now.saturating_duration_since(at) < PROOF_WINDOW)
    }
}

/// What the node knows from its peers.
#[derive(Debug, Default, Clone)]
pub struct Claims {
    /// The claims of the connected peers that are not in doubt.
    pub peers: Vec<Claim>,
    /// What the syncs have shown.
    pub progress: Progress,
    /// Whether any connected peer has reported, in doubt or not.
    pub heard: bool,
}

impl Claims {
    /// The lowest height claimed for a heavier chain far above the tip.
    fn far_ahead(&self, height: u64, work: U256) -> Option<u64> {
        let far = height.saturating_add(BEHIND_BLOCKS);
        self.peers.iter().filter(|c| c.work > work && c.height > far).map(|c| c.height).min()
    }
}

/// The height the node is catching up to, when it is clearly behind: a claim of a heavier chain far above the tip, backed by blocks
/// that are arriving and passing validation.
#[must_use]
pub fn clearly_behind(claims: &Claims, height: u64, work: U256, now: Instant) -> Option<u64> {
    claims.far_ahead(height, work).filter(|_| claims.progress.catching_up(now))
}

/// Why no work is handed out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hold {
    /// The node is on a network where it must have a peer, and has none.
    NoPeer,
    /// The node has just started and its peers have not all but confirmed that it is in step.
    Starting,
    /// The node is catching up to this height.
    CatchingUp(u64),
}

/// Whether to hold work back. `start_until` is the end of the start-up hold; it is cleared once that hold is over, for good.
#[must_use]
pub fn hold(claims: &Claims, start_until: &mut Option<Instant>, height: u64, work: U256, now: Instant) -> Option<Hold> {
    if let Some(theirs) = clearly_behind(claims, height, work, now) {
        return Some(Hold::CatchingUp(theirs));
    }
    let until = (*start_until)?;
    if now >= until || (claims.heard && claims.far_ahead(height, work).is_none()) {
        *start_until = None;
        return None;
    }
    Some(Hold::Starting)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn claim(height: u64, work: u64) -> Claim {
        Claim { height, work: U256::from(work) }
    }

    fn claims(peers: &[Claim], blocks: usize, at: Instant) -> Claims {
        let mut progress = Progress::default();
        for _ in 0..blocks {
            progress.note(at);
        }
        Claims { peers: peers.to_vec(), progress, heard: !peers.is_empty() }
    }

    fn behind(c: &Claims, now: Instant) -> Option<u64> {
        clearly_behind(c, 100, U256::from(100u8), now)
    }

    #[test]
    fn claims_alone_never_hold_work_however_many_peers_make_them() {
        let now = Instant::now();
        for peers in [1, 2, 3, 50, 1_000] {
            let lies = vec![claim(1_000_000, 1_000_000); peers];
            assert_eq!(behind(&claims(&lies, 0, now), now), None, "{peers} peers");
            // Nor with the few blocks a node in step receives.
            assert_eq!(behind(&claims(&lies, PROOF_BLOCKS - 1, now), now), None, "{peers} peers");
        }
    }

    #[test]
    fn blocks_arriving_and_a_claim_above_them_hold_work_only_while_they_keep_coming() {
        let now = Instant::now();
        let c = claims(&[claim(200, 200)], PROOF_BLOCKS, now);
        assert_eq!(behind(&c, now), Some(200));
        assert_eq!(behind(&c, now + Duration::from_secs(119)), Some(200));
        assert_eq!(behind(&c, now + PROOF_WINDOW), None);
    }

    #[test]
    fn blocks_at_the_pace_of_the_network_never_add_up() {
        let start = Instant::now();
        let mut c = claims(&[claim(200, 200)], 0, start);
        // One block every 50 s: at most three within the window.
        for i in 0..100 {
            let now = start + Duration::from_secs(50 * i);
            c.progress.note(now);
            assert_eq!(behind(&c, now), None, "block {i}");
        }
    }

    #[test]
    fn no_claim_above_the_tip_is_not_behind_whatever_arrives() {
        let now = Instant::now();
        assert_eq!(behind(&claims(&[], PROOF_BLOCKS, now), now), None);
        assert_eq!(behind(&claims(&[claim(103, 200)], PROOF_BLOCKS, now), now), None);
        assert_eq!(behind(&claims(&[claim(104, 200)], PROOF_BLOCKS, now), now), Some(104));
        // Higher but not heavier: not a chain the node would follow.
        assert_eq!(behind(&claims(&[claim(200, 100)], PROOF_BLOCKS, now), now), None);
        // The height shown is the most modest one.
        assert_eq!(behind(&claims(&[claim(1_000_000, 900), claim(200, 200)], PROOF_BLOCKS, now), now), Some(200));
    }

    #[test]
    fn the_start_up_hold_ends_with_the_first_answer_or_after_its_time() {
        let now = Instant::now();
        let at = |c: &Claims, until: &mut Option<Instant>, later: Duration| {
            hold(c, until, 100, U256::from(100u8), now + later)
        };
        let nobody = Claims::default();
        let in_step = claims(&[claim(100, 100)], 0, now);
        let lies = claims(&[claim(1_000_000, 1_000_000); 8], 0, now);
        // No peers to dial: no hold.
        assert_eq!(at(&nobody, &mut None, Duration::ZERO), None);
        // Peers to dial, none heard: held, but not past the limit.
        let mut until = Some(now + STARTUP_HOLD);
        assert_eq!(at(&nobody, &mut until, Duration::ZERO), Some(Hold::Starting));
        assert_eq!(at(&nobody, &mut until, STARTUP_HOLD), None);
        // A peer in step ends it at once, and a later claim does not bring it back.
        let mut until = Some(now + STARTUP_HOLD);
        assert_eq!(at(&in_step, &mut until, Duration::ZERO), None);
        assert_eq!(at(&lies, &mut until, Duration::from_secs(1)), None);
        // Claims of a heavier chain cannot stretch it.
        let mut until = Some(now + STARTUP_HOLD);
        assert_eq!(at(&lies, &mut until, Duration::from_secs(29)), Some(Hold::Starting));
        assert_eq!(at(&lies, &mut until, STARTUP_HOLD), None);
    }
}
