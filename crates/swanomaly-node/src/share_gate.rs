//! Bounds what checking shares can take from the node. A share is checked by replaying a whole simulation, and the node has blocks,
//! transactions, peers and RPC to serve at the same time. So:
//!
//! * shares handed over by RPC are replayed at most `places` at once. A bounded number of them may wait for a place; above that the
//!   caller is told that the node is busy;
//! * shares from the network are queued and replayed by one worker, off the node's event loop. The queue is bounded, and the sources
//!   take turns in it, so that a source with many shares does not push the others' out;
//! * the cheap checks of a share come first (in `service`), so that a late or malformed share never takes a place;
//! * a source (an IPv4 address, or the /64 of an IPv6 one) whose shares are refused by their replay [`STRIKES_TO_BAN`] times inside
//!   [`STRIKE_WINDOW`], with no share kept in between, gets no replay for [`BAN`]. Only its shares: its blocks and its transactions
//!   are handled as before. A caller on this machine is never slowed.
//!
//! The figures and the rule of the slowed source are those of the pool (`swanomaly-pool/src/gate.rs`). A limit by address does not
//! stop many addresses; the bounds on places and queues hold whatever the number of sources.

use std::collections::{HashMap, VecDeque};
use std::net::IpAddr;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use swanomaly_rpc::connections::client_group;

/// Refused shares that slow a source.
pub(crate) const STRIKES_TO_BAN: u32 = 5;
/// The refusals are counted over this long.
pub(crate) const STRIKE_WINDOW: Duration = Duration::from_secs(600);
/// How long a slowed source gets no replay.
pub(crate) const BAN: Duration = Duration::from_secs(600);
/// RPC shares of one source that may be in the node at once, waiting or being replayed. A farm behind one address sends its shares
/// spread over the round: far fewer than this at any moment.
pub(crate) const ADMITTED_PER_SOURCE: usize = 32;
/// RPC shares that may wait for a place, from all sources together.
pub(crate) const MAX_WAITING: usize = 64;
/// Shares from the network waiting to be replayed, in all.
pub(crate) const MAX_QUEUED: usize = 256;
/// Shares from the network waiting to be replayed, of one source. A node with a single peer receives every share from that one
/// address, so this is well above what a round brings while the node is busy with a block.
pub(crate) const QUEUED_PER_SOURCE: usize = 64;
/// Sources remembered at most.
const MAX_SOURCES: usize = 50_000;

/// What a sender is counted as; `None` for this machine, which is never slowed.
pub(crate) fn source_of(ip: IpAddr) -> Option<IpAddr> {
    (!ip.to_canonical().is_loopback()).then(|| client_group(ip))
}

#[derive(Debug, Default)]
struct Source {
    /// RPC shares of this source in the node.
    admitted: usize,
    /// Of those, the ones being replayed.
    running: usize,
    strikes: u32,
    window_start: Option<Instant>,
    banned_until: Option<Instant>,
}

impl Source {
    fn banned(&self, now: Instant) -> bool {
        self.banned_until.is_some_and(|t| t > now)
    }

    fn counting(&self, now: Instant) -> bool {
        self.window_start.is_some_and(|w| now.duration_since(w) < STRIKE_WINDOW)
    }
}

#[derive(Debug, Default)]
struct State {
    /// RPC shares being replayed.
    running: usize,
    /// RPC shares in the node, waiting or being replayed.
    admitted: usize,
    /// Places taken by this machine's callers.
    local: usize,
    sources: HashMap<IpAddr, Source>,
}

impl State {
    fn source(&mut self, ip: IpAddr, now: Instant) -> &mut Source {
        if self.sources.len() >= MAX_SOURCES && !self.sources.contains_key(&ip) {
            self.forget_some(now);
        }
        self.sources.entry(ip).or_default()
    }

    /// Makes room in a full table: first the sources with nothing to remember, then, if that is not enough, idle ones, down to nine
    /// tenths, so that the table never exceeds its size and is not swept at every new source.
    fn forget_some(&mut self, now: Instant) {
        self.sources.retain(|_, s| s.admitted > 0 || s.banned(now) || s.counting(now));
        let mut over = self.sources.len().saturating_sub(MAX_SOURCES / 10 * 9);
        for keep_banned in [true, false] {
            self.sources.retain(|_, s| {
                let forget = over > 0 && s.admitted == 0 && !(keep_banned && s.banned(now));
                over -= usize::from(forget);
                !forget
            });
        }
    }

    fn banned(&self, source: Option<IpAddr>, now: Instant) -> bool {
        source.and_then(|ip| self.sources.get(&ip)).is_some_and(|s| s.banned(now))
    }
}

/// Why a share is turned away before its replay.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Turned {
    /// Its source sent too many refused shares lately.
    Banned,
    /// The waiting room or the source's part of it is full, or no place came free in time.
    Busy,
}

/// The gate, and the queue of the shares from the network.
#[derive(Debug)]
pub(crate) struct ShareGate<N> {
    state: Mutex<State>,
    freed: Condvar,
    places: usize,
    ban: Duration,
    network: Mutex<FairQueue<N>>,
}

/// An RPC share the node took in; everything it holds is given back when it is dropped.
#[derive(Debug)]
pub(crate) struct Admission<N> {
    gate: Arc<ShareGate<N>>,
    source: Option<IpAddr>,
    placed: bool,
}

impl<N> Admission<N> {
    /// Takes a replay place, waiting at most `wait` for one.
    pub(crate) fn take_place(&mut self, wait: Duration) -> Result<(), Turned> {
        if self.placed {
            return Ok(());
        }
        let gate = &self.gate;
        let deadline = Instant::now() + wait;
        // A source leaves one place to the others when there are several. So do this machine's callers, who are never slowed (a proxy
        // that is not declared makes every client look local).
        let part = gate.places.saturating_sub(1).max(1);
        let Ok(mut state) = gate.state.lock() else { return Err(Turned::Busy) };
        loop {
            let now = Instant::now();
            // The source may have been slowed by its own shares while this one waited.
            if state.banned(self.source, now) {
                return Err(Turned::Banned);
            }
            let own = match self.source {
                Some(ip) => state.sources.get(&ip).map_or(0, |s| s.running),
                None => state.local,
            };
            if state.running < gate.places && own < part {
                break;
            }
            let left = deadline.saturating_duration_since(now);
            if left.is_zero() {
                return Err(Turned::Busy);
            }
            let Ok((next, _)) = gate.freed.wait_timeout(state, left) else { return Err(Turned::Busy) };
            state = next;
        }
        state.running += 1;
        match self.source {
            Some(ip) => {
                if let Some(s) = state.sources.get_mut(&ip) {
                    s.running += 1;
                }
            }
            None => state.local += 1,
        }
        self.placed = true;
        Ok(())
    }
}

impl<N> Drop for Admission<N> {
    fn drop(&mut self) {
        let Ok(mut state) = self.gate.state.lock() else { return };
        state.admitted = state.admitted.saturating_sub(1);
        if self.placed {
            state.running = state.running.saturating_sub(1);
            if self.source.is_none() {
                state.local = state.local.saturating_sub(1);
            }
        }
        if let Some(ip) = self.source
            && let Some(s) = state.sources.get_mut(&ip)
        {
            s.admitted = s.admitted.saturating_sub(1);
            if self.placed {
                s.running = s.running.saturating_sub(1);
            }
            // Nothing to remember about a source with no share here and no refusal.
            if s.admitted == 0 && s.strikes == 0 && s.banned_until.is_none() {
                state.sources.remove(&ip);
            }
        }
        drop(state);
        if self.placed {
            self.gate.freed.notify_all();
        }
    }
}

impl<N> ShareGate<N> {
    /// A gate with `places` replay places for shares handed over by RPC.
    pub(crate) fn new(places: usize) -> Arc<ShareGate<N>> {
        Self::with_ban(places, BAN)
    }

    /// [`Self::new`] with another length of the slowing (tests).
    pub(crate) fn with_ban(places: usize, ban: Duration) -> Arc<ShareGate<N>> {
        Arc::new(ShareGate {
            state: Mutex::default(),
            freed: Condvar::new(),
            places: places.max(1),
            ban,
            network: Mutex::new(FairQueue::default()),
        })
    }

    /// Takes an RPC share of `source` into the node, without waiting.
    pub(crate) fn admit(self: &Arc<Self>, source: Option<IpAddr>) -> Result<Admission<N>, Turned> {
        let now = Instant::now();
        let Ok(mut state) = self.state.lock() else { return Err(Turned::Busy) };
        if state.banned(source, now) {
            return Err(Turned::Banned);
        }
        if state.admitted >= self.places + MAX_WAITING {
            return Err(Turned::Busy);
        }
        if let Some(ip) = source {
            let s = state.source(ip, now);
            if s.admitted >= ADMITTED_PER_SOURCE {
                return Err(Turned::Busy);
            }
            s.admitted += 1;
        }
        state.admitted += 1;
        Ok(Admission { gate: Arc::clone(self), source, placed: false })
    }

    /// Whether `source` gets no replay at the moment.
    pub(crate) fn banned(&self, source: Option<IpAddr>) -> bool {
        self.state.lock().is_ok_and(|s| s.banned(source, Instant::now()))
    }

    /// A share of `source` was refused by its replay.
    pub(crate) fn strike(&self, source: Option<IpAddr>, now: Instant) {
        let Some(ip) = source else { return };
        let Ok(mut state) = self.state.lock() else { return };
        let s = state.source(ip, now);
        if !s.counting(now) {
            s.window_start = Some(now);
            s.strikes = 0;
        }
        s.strikes += 1;
        if s.strikes >= STRIKES_TO_BAN {
            s.banned_until = Some(now + self.ban);
            s.strikes = 0;
            s.window_start = None;
            drop(state);
            tracing::warn!(source = %ip, "too many refused shares from this address: its shares are not replayed for a while");
            self.freed.notify_all();
        }
    }

    /// A share of `source` was kept: its refusals are forgiven.
    pub(crate) fn forgive(&self, source: Option<IpAddr>) {
        let Some(ip) = source else { return };
        let Ok(mut state) = self.state.lock() else { return };
        if let Some(s) = state.sources.get_mut(&ip) {
            s.strikes = 0;
            s.window_start = None;
        }
    }

    /// Puts a share from the network in the queue.
    pub(crate) fn offer(&self, source: Option<IpAddr>, share: N) -> Offered<N> {
        if self.banned(source) {
            return Offered::Left(share);
        }
        match self.network.lock() {
            Ok(mut queue) => queue.offer(source, share),
            Err(_) => Offered::Left(share),
        }
    }

    /// The next share for the network worker; `None` ends the worker (the next [`Self::offer`] asks for a new one).
    pub(crate) fn next_offered(&self) -> Option<(Option<IpAddr>, N)> {
        self.network.lock().ok()?.next()
    }

    /// Empties the queue and ends the worker: the node is stopping.
    pub(crate) fn clear_queue(&self) {
        if let Ok(mut queue) = self.network.lock() {
            *queue = FairQueue::default();
        }
    }
}

/// What became of a share offered to the queue.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Offered<N> {
    /// Queued. With `start_worker`, no worker runs: the caller starts one. `pushed_out` is a share of the source that held the most,
    /// removed to make room.
    Queued { start_worker: bool, pushed_out: Option<N> },
    /// Left aside: the queue or the source's part of it is full, or the source is slowed.
    Left(N),
}

/// A bounded queue in which the sources take turns. A source is in `turns` exactly while it has shares in `waiting`.
#[derive(Debug)]
struct FairQueue<N> {
    waiting: HashMap<Option<IpAddr>, VecDeque<N>>,
    turns: VecDeque<Option<IpAddr>>,
    len: usize,
    worker: bool,
}

impl<N> Default for FairQueue<N> {
    fn default() -> Self {
        FairQueue { waiting: HashMap::new(), turns: VecDeque::new(), len: 0, worker: false }
    }
}

impl<N> FairQueue<N> {
    fn offer(&mut self, source: Option<IpAddr>, share: N) -> Offered<N> {
        let mine = self.waiting.get(&source).map_or(0, VecDeque::len);
        if mine >= QUEUED_PER_SOURCE {
            return Offered::Left(share);
        }
        let mut pushed_out = None;
        if self.len >= MAX_QUEUED {
            let longest = self.waiting.values_mut().max_by_key(|q| q.len());
            match longest {
                Some(q) if q.len() > mine + 1 => pushed_out = q.pop_back(),
                _ => return Offered::Left(share),
            }
            self.len -= 1;
        }
        let queue = self.waiting.entry(source).or_default();
        if queue.is_empty() {
            self.turns.push_back(source);
        }
        queue.push_back(share);
        self.len += 1;
        let start_worker = !self.worker;
        self.worker = true;
        Offered::Queued { start_worker, pushed_out }
    }

    fn next(&mut self) -> Option<(Option<IpAddr>, N)> {
        let Some(source) = self.turns.pop_front() else {
            self.worker = false;
            return None;
        };
        let queue = self.waiting.get_mut(&source)?;
        let share = queue.pop_front()?;
        if queue.is_empty() {
            self.waiting.remove(&source);
        } else {
            self.turns.push_back(source);
        }
        self.len -= 1;
        Some((source, share))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: Duration = Duration::ZERO;

    fn gate(places: usize) -> Arc<ShareGate<u32>> {
        ShareGate::new(places)
    }

    fn ip(n: u32) -> Option<IpAddr> {
        let [_, a, b, c] = n.to_be_bytes();
        source_of(IpAddr::from([10, a, b, c]))
    }

    /// Admitted and placed at once.
    fn enter(gate: &Arc<ShareGate<u32>>, source: Option<IpAddr>) -> Result<Admission<u32>, Turned> {
        let mut admission = gate.admit(source)?;
        admission.take_place(NOW)?;
        Ok(admission)
    }

    #[test]
    fn five_refused_shares_slow_a_source_for_a_while_and_a_kept_one_forgives() {
        let gate = gate(4);
        let t = Instant::now();
        for _ in 0..4 {
            gate.strike(ip(1), t);
        }
        gate.forgive(ip(1));
        for _ in 0..4 {
            gate.strike(ip(1), t);
        }
        assert!(gate.admit(ip(1)).is_ok(), "four refusals do not slow a source");
        gate.strike(ip(1), t);
        assert_eq!(gate.admit(ip(1)).unwrap_err(), Turned::Banned);
        assert_eq!(gate.offer(ip(1), 7), Offered::Left(7));
        assert!(gate.admit(ip(2)).is_ok(), "another source is not touched");
        let state = gate.state.lock().unwrap();
        assert!(state.banned(ip(1), t + BAN / 2));
        assert!(!state.banned(ip(1), t + BAN + Duration::from_secs(1)), "and it is let back in");
    }

    #[test]
    fn a_slowed_source_is_admitted_again_when_its_time_is_over() {
        let gate: Arc<ShareGate<u32>> = ShareGate::with_ban(2, Duration::from_millis(100));
        for _ in 0..STRIKES_TO_BAN {
            gate.strike(ip(1), Instant::now());
        }
        assert_eq!(gate.admit(ip(1)).unwrap_err(), Turned::Banned);
        std::thread::sleep(Duration::from_millis(150));
        assert!(enter(&gate, ip(1)).is_ok());
    }

    #[test]
    fn old_refusals_expire() {
        let gate = gate(2);
        let t = Instant::now();
        for _ in 0..4 {
            gate.strike(ip(1), t);
        }
        gate.strike(ip(1), t + STRIKE_WINDOW + Duration::from_secs(1));
        assert!(gate.admit(ip(1)).is_ok());
    }

    #[test]
    fn an_ipv6_source_is_its_whole_64_and_this_machine_is_never_slowed() {
        assert_eq!(source_of("2001:db8::1".parse().unwrap()), source_of("2001:db8::ffff:2".parse().unwrap()));
        assert_eq!(source_of("::ffff:127.0.0.1".parse().unwrap()), None);
        assert_eq!(source_of("::1".parse().unwrap()), None);
        let gate = gate(3);
        for _ in 0..50 {
            gate.strike(None, Instant::now());
        }
        let (_a, _b) = (enter(&gate, None).unwrap(), enter(&gate, None).unwrap());
        assert_eq!(enter(&gate, None).unwrap_err(), Turned::Busy);
        assert!(enter(&gate, ip(1)).is_ok(), "a place is left for a remote caller");
    }

    #[test]
    fn no_more_shares_are_replayed_at_once_than_there_are_places() {
        let gate = gate(3);
        let running = std::sync::atomic::AtomicUsize::new(0);
        let peak = std::sync::atomic::AtomicUsize::new(0);
        std::thread::scope(|scope| {
            for n in 0..24 {
                let (gate, running, peak) = (&gate, &running, &peak);
                scope.spawn(move || {
                    for _ in 0..5 {
                        let mut admission = gate.admit(ip(n)).unwrap();
                        admission.take_place(Duration::from_secs(30)).unwrap();
                        let now = running.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
                        peak.fetch_max(now, std::sync::atomic::Ordering::SeqCst);
                        std::thread::sleep(Duration::from_millis(1));
                        running.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
                    }
                });
            }
        });
        assert_eq!(peak.into_inner(), 3);
        let state = gate.state.lock().unwrap();
        assert_eq!((state.running, state.admitted, state.sources.len()), (0, 0, 0), "everything is given back");
    }

    #[test]
    fn the_waiting_room_is_bounded_per_source_and_in_all() {
        let gate = gate(4);
        let one: Vec<_> = (0..ADMITTED_PER_SOURCE).map(|_| gate.admit(ip(1)).unwrap()).collect();
        assert_eq!(gate.admit(ip(1)).unwrap_err(), Turned::Busy);
        let rest: Vec<_> = (ADMITTED_PER_SOURCE..4 + MAX_WAITING)
            .map(|n| gate.admit(ip(u32::try_from(n).unwrap())).unwrap())
            .collect();
        assert_eq!(gate.admit(ip(9_999)).unwrap_err(), Turned::Busy);
        assert_eq!(gate.admit(None).unwrap_err(), Turned::Busy);
        drop(one);
        assert!(gate.admit(ip(1)).is_ok());
        drop(rest);
    }

    #[test]
    fn a_waiting_share_gets_the_place_that_frees_and_one_source_leaves_a_place_to_the_others() {
        let single = gate(1);
        let first = enter(&single, ip(1)).unwrap();
        assert_eq!(enter(&single, ip(2)).unwrap_err(), Turned::Busy);
        let waiter = {
            let gate = Arc::clone(&single);
            std::thread::spawn(move || gate.admit(ip(2)).unwrap().take_place(Duration::from_secs(10)))
        };
        std::thread::sleep(Duration::from_millis(50));
        drop(first);
        assert_eq!(waiter.join().unwrap(), Ok(()));

        let several = gate(4);
        let _held: Vec<_> = (0..3).map(|_| enter(&several, ip(1)).unwrap()).collect();
        assert_eq!(enter(&several, ip(1)).unwrap_err(), Turned::Busy);
        assert!(enter(&several, ip(2)).is_ok());
    }

    #[test]
    fn a_share_waiting_behind_its_source_s_refused_ones_is_turned_away() {
        let gate = gate(1);
        let first = enter(&gate, ip(1)).unwrap();
        let waiter = {
            let gate = Arc::clone(&gate);
            let mut admission = gate.admit(ip(1)).unwrap();
            std::thread::spawn(move || admission.take_place(Duration::from_secs(10)))
        };
        std::thread::sleep(Duration::from_millis(50));
        for _ in 0..STRIKES_TO_BAN {
            gate.strike(ip(1), Instant::now());
        }
        assert_eq!(waiter.join().unwrap(), Err(Turned::Banned));
        drop(first);
    }

    #[test]
    fn the_table_of_sources_never_exceeds_its_size() {
        let gate = gate(1);
        let t = Instant::now();
        for n in 0..u32::try_from(MAX_SOURCES).unwrap() + 2_000 {
            for _ in 0..(if n < 10 { STRIKES_TO_BAN } else { 1 }) {
                gate.strike(ip(n), t);
            }
        }
        let state = gate.state.lock().unwrap();
        assert!(state.sources.len() <= MAX_SOURCES, "{}", state.sources.len());
        assert!((0..10).all(|n| state.banned(ip(n), t)), "a slowed source is forgotten last");
    }

    #[test]
    fn the_network_queue_is_bounded_and_its_sources_take_turns() {
        let gate = gate(1);
        for n in 0..QUEUED_PER_SOURCE {
            let offered = gate.offer(ip(1), u32::try_from(n).unwrap());
            assert_eq!(offered, Offered::Queued { start_worker: n == 0, pushed_out: None });
        }
        assert_eq!(gate.offer(ip(1), 999), Offered::Left(999), "one source has its part and no more");
        assert!(matches!(gate.offer(ip(2), 1_000), Offered::Queued { start_worker: false, .. }));
        assert_eq!(gate.next_offered(), Some((ip(1), 0)));
        assert_eq!(
            gate.next_offered(),
            Some((ip(2), 1_000)),
            "the second source does not wait behind all of the first"
        );
        assert_eq!(gate.next_offered(), Some((ip(1), 1)));
        while gate.next_offered().is_some() {}
        assert!(matches!(gate.offer(ip(3), 1), Offered::Queued { start_worker: true, .. }), "the worker had ended");
    }

    #[test]
    fn a_full_network_queue_still_takes_the_share_of_a_quiet_source() {
        let gate = gate(1);
        for source in 0..4 {
            for n in 0..QUEUED_PER_SOURCE {
                assert!(matches!(gate.offer(ip(source), u32::try_from(n).unwrap()), Offered::Queued { .. }));
            }
        }
        // Full. A source that holds little takes the room of the one that holds the most.
        assert!(matches!(gate.offer(ip(50), 1), Offered::Queued { pushed_out: Some(_), .. }));
        let mut taken = 0;
        let mut quiet = None;
        while let Some((source, _)) = gate.next_offered() {
            if source == ip(50) {
                quiet = Some(taken);
            }
            taken += 1;
        }
        assert_eq!(taken, MAX_QUEUED, "never more than the bound");
        assert_eq!(quiet, Some(4), "served in its turn, not behind the whole queue");
        // Full of sources that hold one each: the next one is left aside.
        for source in 0..u32::try_from(MAX_QUEUED).unwrap() {
            assert!(matches!(gate.offer(ip(source), 0), Offered::Queued { .. }));
        }
        assert_eq!(gate.offer(ip(5_000), 3), Offered::Left(3));
    }
}
