//! The pool's files: append-only JSON lines in the data directory, `std` only (no database).
//!
//! * `shares.jsonl`: one line per verified pool share (round, worker, attempt key). Written without a per-line `fsync` (the server syncs
//!   it about once a second): a crash can lose the last second of shares, never corrupt the file.
//! * `ledger.jsonl`: the money entries, each `fsync`ed before the call returns: credits booked from the chain ([`Settled`]), the scan
//!   cursor, credits voided by a reorganisation, and payments sent ([`Paid`]). The books are the fold of this file; nothing else is state.
//!
//! A line cut short by a crash is ignored when it is the last one; a bad line anywhere else is an error, never skipped silently. The
//! files only grow (no compaction in this reference implementation; a busy pool rotates them between rounds).

use std::collections::{BTreeMap, HashMap};
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use swanomaly_primitives::params::REWARD_MATURITY_BLOCKS;

/// A round of the chain: the height of the block it competes for and the hex of that block's parent hash. Two rounds of the same height on
/// different parents (a reorganisation) are different rounds.
pub type RoundKey = (u64, String);

/// Pool shares per worker address.
pub type Counts = BTreeMap<String, u64>;

/// Which reward a [`Settled`] entry books.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// The winner reward of a block the pool's workers found.
    Winner,
    /// The pay of the pool's paid shares of a round.
    Shares,
    /// A credit that could not be attributed to workers: it stays with the pool.
    Unattributed,
}

/// What one worker is owed from one booked credit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Part {
    /// The worker's payout address.
    pub worker: String,
    /// Cygnets.
    pub amount: u64,
}

/// One reward credited to the pool address by the chain, split among the workers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settled {
    /// Height of the block that credited it; the reward matures 720 blocks later.
    pub height: u64,
    /// Hash (hex) of that block, to detect a reorganisation before maturity.
    pub hash: String,
    /// Which reward.
    pub kind: Kind,
    /// The round whose pool shares it was split by (its height).
    pub round: u64,
    /// The credit, cygnets.
    pub amount: u64,
    /// Fee kept by the pool.
    pub fee: u64,
    /// Rounding remainder kept by the pool.
    pub remainder: u64,
    /// What each worker is owed.
    pub parts: Vec<Part>,
}

/// A payment sent to a worker.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Paid {
    /// The worker.
    pub worker: String,
    /// Cygnets sent (the network fee is paid by the pool on top).
    pub amount: u64,
    /// Nonce of the pool account used.
    pub nonce: u64,
    /// Transaction id (hex).
    pub tx: String,
    /// The signed transaction (hex), kept so an unconfirmed payment can be sent again.
    pub raw: String,
    /// The tip when it was sent.
    pub tip: u64,
}

/// One line of `ledger.jsonl`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum Entry {
    /// Blocks up to this height are booked.
    Cursor {
        /// Height.
        height: u64,
    },
    /// A credit booked.
    Settled(Settled),
    /// A booked credit whose block left the chain in a reorganisation.
    Void {
        /// Height of the block.
        height: u64,
        /// Its hash (hex).
        hash: String,
    },
    /// A payment sent.
    Paid(Paid),
    /// A payment found in a block of the chain: its nonce was used by this very transaction (review 2026-12-19, P-6).
    Confirmed {
        /// Transaction id (hex).
        tx: String,
    },
    /// A payment whose nonce was used by another transaction, or that the operator voided: it never happened, so the worker is owed it
    /// again (P-6).
    Lost {
        /// Transaction id (hex).
        tx: String,
    },
    /// A block the booking read, so that a later run can tell that a reorganisation replaced it, whether it paid the pool or not.
    Seen {
        /// Height.
        height: u64,
        /// Its hash (hex).
        hash: String,
    },
    /// The pool account's transactions under this nonce are accounted for: 0 when the pool starts the books, more when the operator
    /// states that he made transactions by hand.
    NonceAccepted {
        /// The account nonce at the time.
        up_to: u64,
    },
}

/// The blocks read and still below the cursor, as (height, hash): a cursor that moves back forgets the ones above it.
#[must_use]
pub fn checkpoints(entries: &[Entry]) -> BTreeMap<u64, String> {
    let mut seen = BTreeMap::new();
    for entry in entries {
        match entry {
            Entry::Seen { height, hash } => {
                seen.insert(*height, hash.clone());
            }
            Entry::Cursor { height } => {
                seen.split_off(&height.saturating_add(1));
            }
            _ => {}
        }
    }
    seen
}

/// The lowest nonce of the pool account that these books know nothing about: above every payment that stands. A payment written and then
/// lost or voided does not count its nonce as used (a voided one can still be mined elsewhere, and must then be noticed). `None` when the
/// books hold no record of the account at all (books the pool never started).
#[must_use]
pub fn next_nonce(entries: &[Entry]) -> Option<u64> {
    let lost: std::collections::HashSet<&str> =
        entries.iter().filter_map(|e| if let Entry::Lost { tx } = e { Some(tx.as_str()) } else { None }).collect();
    entries
        .iter()
        .filter_map(|e| match e {
            Entry::Paid(p) => Some(p.nonce.saturating_add(u64::from(!lost.contains(p.tx.as_str())))),
            Entry::NonceAccepted { up_to } => Some(*up_to),
            _ => None,
        })
        .max()
}

/// One line of `shares.jsonl`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShareEntry {
    /// Round height.
    pub h: u64,
    /// Hex of the round's parent hash.
    pub prev: String,
    /// The worker.
    pub worker: String,
    /// The attempt key (hex): unique per template and nonce, so a share counts once.
    pub key: String,
    /// True for a line that only records who sent the attempt and counts for nothing: a block the node has not (or not yet) put on its
    /// chain. The solo scheme needs the sender if the block ends up on the chain after all.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub uncounted: bool,
}

/// An append-only JSON-lines file.
#[derive(Debug)]
pub struct Journal {
    file: Mutex<File>,
    path: PathBuf,
}

/// A crash, or a full disk, can leave a last line cut short. It was never acknowledged, but a line appended after it would be glued to it
/// and make the whole file unreadable: it is cut off first. A whole line that only lacks its newline is kept and ended. Returns what to
/// write before the new lines. The caller holds the file lock.
fn end_last_line(file: &mut File, path: &Path) -> io::Result<&'static [u8]> {
    let len = file.metadata()?.len();
    let mut start = len;
    let mut chunk = [0u8; 4096];
    let mut tail = Vec::new();
    while start > 0 {
        let n = usize::try_from(start.min(4096)).unwrap_or(4096);
        start -= n as u64;
        file.seek(SeekFrom::Start(start))?;
        file.read_exact(&mut chunk[..n])?;
        let newline = chunk[..n].iter().rposition(|b| *b == b'\n');
        tail.splice(0..0, chunk[newline.map_or(0, |i| i + 1)..n].iter().copied());
        if let Some(i) = newline {
            start += i as u64 + 1;
            break;
        }
    }
    if tail.is_empty() {
        return Ok(b"");
    }
    if serde_json::from_slice::<serde_json::Value>(&tail).is_ok() {
        return Ok(b"\n");
    }
    tracing::warn!(file = %path.display(), bytes = tail.len(), "cutting off a last line left short by a crash");
    OpenOptions::new().write(true).open(path)?.set_len(start)?;
    Ok(b"")
}

impl Journal {
    /// Opens (or creates) the file for appending.
    pub fn open(path: &Path) -> io::Result<Journal> {
        let file = OpenOptions::new().create(true).read(true).append(true).open(path)?;
        Ok(Journal { file: Mutex::new(file), path: path.to_path_buf() })
    }

    /// A journal that cannot be written to (the file is opened for reading only), to test what the pool does when its disk refuses a line.
    #[doc(hidden)]
    pub fn unwritable(path: &Path) -> io::Result<Journal> {
        Ok(Journal { file: Mutex::new(OpenOptions::new().read(true).open(path)?), path: path.to_path_buf() })
    }

    /// Appends the items as lines in one write, under an exclusive file lock (the server and the payout command both append to the money
    /// file). With `sync` the data is on disk before the call returns.
    pub fn append<T: Serialize>(&self, items: &[T], sync: bool) -> io::Result<()> {
        let mut buf = Vec::new();
        for item in items {
            serde_json::to_writer(&mut buf, item).map_err(io::Error::other)?;
            buf.push(b'\n');
        }
        let mut file = self.file.lock().map_err(|_| io::Error::other("journal lock poisoned"))?;
        file.lock()?;
        let written = end_last_line(&mut file, &self.path)
            .and_then(|before| file.write_all(before))
            .and_then(|()| file.write_all(&buf))
            .and_then(|()| if sync { file.sync_data() } else { Ok(()) });
        let unlocked = file.unlock();
        written.and(unlocked)
    }

    /// Flushes what was appended without `sync`.
    pub fn sync(&self) -> io::Result<()> {
        self.file.lock().map_err(|_| io::Error::other("journal lock poisoned"))?.sync_data()
    }
}

/// Reads every line of a JSON-lines file. A last line cut short by a crash is dropped; any other bad line is an error.
pub fn read_entries<T: DeserializeOwned>(path: &Path) -> io::Result<Vec<T>> {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let complete = text.ends_with('\n');
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    let mut out = Vec::with_capacity(lines.len());
    for (i, line) in lines.iter().enumerate() {
        match serde_json::from_str(line) {
            Ok(v) => out.push(v),
            Err(_) if i + 1 == lines.len() && !complete => {
                tracing::warn!(file = %path.display(), "ignoring a last line cut short by a crash");
            }
            Err(e) => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("{}: line {}: {e}", path.display(), i + 1),
                ));
            }
        }
    }
    Ok(out)
}

/// What a worker has earned, has had matured and has been paid.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Balance {
    /// Everything booked for the worker, matured or not.
    pub earned: u64,
    /// The part of it whose credits are 720 blocks old.
    pub matured: u64,
    /// Everything sent to the worker.
    pub paid: u64,
}

impl Balance {
    /// Owed and matured: what a payout may send now.
    #[must_use]
    pub fn payable(&self) -> u64 {
        self.matured.saturating_sub(self.paid)
    }

    /// Owed in all, matured or not.
    #[must_use]
    pub fn owed(&self) -> u64 {
        self.earned.saturating_sub(self.paid)
    }
}

/// What the pool kept rather than distributed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Retained {
    /// Fees.
    pub fee: u64,
    /// Rounding remainders.
    pub remainder: u64,
    /// Credits that could not be attributed (included in `remainder` of their entries; shown here as a whole).
    pub unattributed: u64,
}

/// The books: the fold of `ledger.jsonl`.
#[derive(Debug, Default, Clone)]
pub struct Books {
    /// Blocks up to this height are booked.
    pub cursor: Option<u64>,
    /// The credits booked and not voided.
    pub settled: Vec<Settled>,
    /// The payments sent and not lost.
    pub paid: Vec<Paid>,
    /// Ids (hex) of the payments found in a block.
    pub confirmed: std::collections::BTreeSet<String>,
}

impl Books {
    /// Folds the entries in order.
    #[must_use]
    pub fn from_entries(entries: Vec<Entry>) -> Books {
        let mut books = Books::default();
        for entry in entries {
            books.apply(entry);
        }
        books
    }

    /// Folds one entry.
    pub fn apply(&mut self, entry: Entry) {
        match entry {
            Entry::Cursor { height } => self.cursor = Some(height),
            Entry::Settled(s) => {
                // A credit torn from its cursor by a crash is booked again on restart: the same block and kind counts once.
                if !self.settled.iter().any(|b| (b.height, &b.hash, b.kind) == (s.height, &s.hash, s.kind)) {
                    self.settled.push(s);
                }
            }
            Entry::Void { height, hash } => self.settled.retain(|s| !(s.height == height && s.hash == hash)),
            Entry::Paid(p) => self.paid.push(p),
            Entry::Confirmed { tx } => {
                self.confirmed.insert(tx);
            }
            Entry::Lost { tx } => self.paid.retain(|p| p.tx != tx),
            Entry::Seen { .. } | Entry::NonceAccepted { .. } => {}
        }
    }

    /// Per worker: earned, matured at `tip` (credit height + 720 <= tip) and paid.
    #[must_use]
    pub fn balances(&self, tip: u64) -> BTreeMap<String, Balance> {
        let mut out: BTreeMap<String, Balance> = BTreeMap::new();
        for s in &self.settled {
            let mature = s.height.saturating_add(REWARD_MATURITY_BLOCKS) <= tip;
            for p in &s.parts {
                let b = out.entry(p.worker.clone()).or_default();
                b.earned = b.earned.saturating_add(p.amount);
                if mature {
                    b.matured = b.matured.saturating_add(p.amount);
                }
            }
        }
        for p in &self.paid {
            let b = out.entry(p.worker.clone()).or_default();
            b.paid = b.paid.saturating_add(p.amount);
        }
        out
    }

    /// What the pool kept: fees, remainders and unattributed credits.
    #[must_use]
    pub fn retained(&self) -> Retained {
        let mut r = Retained::default();
        for s in &self.settled {
            r.fee = r.fee.saturating_add(s.fee);
            if s.kind == Kind::Unattributed {
                r.unattributed = r.unattributed.saturating_add(s.amount);
            } else {
                r.remainder = r.remainder.saturating_add(s.remainder);
            }
        }
        r
    }

    /// Payments whose nonce the account has not consumed yet: sent, not confirmed.
    #[must_use]
    pub fn unconfirmed(&self, account_nonce: u64) -> Vec<&Paid> {
        self.paid.iter().filter(|p| p.nonce >= account_nonce).collect()
    }
}

/// The pool shares of the rounds in memory: how many each worker has per round, and the attempts already seen with their sender.
#[derive(Debug, Default)]
pub struct ShareBook {
    rounds: BTreeMap<RoundKey, RoundShares>,
}

#[derive(Debug, Default)]
struct RoundShares {
    counts: Counts,
    keys: HashMap<[u8; 32], Attempt>,
}

#[derive(Debug, Default)]
struct Attempt {
    worker: Option<String>,
    counted: bool,
}

impl ShareBook {
    /// Rebuilds the book from `shares.jsonl` entries, dropping rounds under `min_height`.
    #[must_use]
    pub fn load(entries: Vec<ShareEntry>, min_height: u64) -> ShareBook {
        let mut book = ShareBook::default();
        for e in entries.into_iter().filter(|e| e.h >= min_height) {
            let round = (e.h, e.prev);
            if let Some(key) = hex::decode(&e.key).ok().and_then(|k| <[u8; 32]>::try_from(k).ok()) {
                book.reserve(&round, key);
                book.assign(&round, &key, &e.worker);
                if !e.uncounted {
                    book.mark_counted(&round, &key);
                }
            }
            if !e.uncounted {
                book.credit(&round, &e.worker);
            }
        }
        book
    }

    /// Notes an attempt key of a round. False when it was already there: the share is a duplicate and counts once.
    pub fn reserve(&mut self, round: &RoundKey, key: [u8; 32]) -> bool {
        match self.rounds.entry(round.clone()).or_default().keys.entry(key) {
            std::collections::hash_map::Entry::Occupied(_) => false,
            std::collections::hash_map::Entry::Vacant(v) => {
                v.insert(Attempt::default());
                true
            }
        }
    }

    /// Records who sent a reserved attempt. The first sender stays.
    pub fn assign(&mut self, round: &RoundKey, key: &[u8; 32], worker: &str) {
        if let Some(a) = self.rounds.get_mut(round).and_then(|r| r.keys.get_mut(key))
            && a.worker.is_none()
        {
            a.worker = Some(worker.to_string());
        }
    }

    /// The sender of an attempt, when the pool recorded one.
    #[must_use]
    pub fn owner(&self, round: &RoundKey, key: &[u8; 32]) -> Option<String> {
        self.rounds.get(round).and_then(|r| r.keys.get(key)).and_then(|a| a.worker.clone())
    }

    /// Marks an attempt as counted as a pool share. False when it was already counted, or is not reserved.
    pub fn mark_counted(&mut self, round: &RoundKey, key: &[u8; 32]) -> bool {
        match self.rounds.get_mut(round).and_then(|r| r.keys.get_mut(key)) {
            Some(a) if !a.counted => {
                a.counted = true;
                true
            }
            _ => false,
        }
    }

    /// Forgets a key that was reserved for a share that then failed its replay, or for a block the node refused.
    pub fn release(&mut self, round: &RoundKey, key: &[u8; 32]) {
        if let Some(r) = self.rounds.get_mut(round) {
            r.keys.remove(key);
            // Nothing left: a client that sends refused blocks of invented rounds leaves nothing behind.
            if r.keys.is_empty() && r.counts.is_empty() {
                self.rounds.remove(round);
            }
        }
    }

    /// Whether the attempt is on record for `worker` and not yet counted as a pool share.
    #[must_use]
    pub fn awaits_count(&self, round: &RoundKey, key: &[u8; 32], worker: &str) -> bool {
        self.rounds
            .get(round)
            .and_then(|r| r.keys.get(key))
            .is_some_and(|a| !a.counted && a.worker.as_deref() == Some(worker))
    }

    /// Counts one verified share for the worker.
    pub fn credit(&mut self, round: &RoundKey, worker: &str) {
        *self.rounds.entry(round.clone()).or_default().counts.entry(worker.to_string()).or_insert(0) += 1;
    }

    /// The worker counts of a round.
    #[must_use]
    pub fn counts(&self, round: &RoundKey) -> Counts {
        self.rounds.get(round).map_or_else(Counts::new, |r| r.counts.clone())
    }

    /// The worker counts of every round of the heights `from..=to` (the loyalty window of the solo scheme).
    #[must_use]
    pub fn counts_between(&self, from: u64, to: u64) -> Counts {
        let mut total = Counts::new();
        for (_, round) in self.rounds.iter().filter(|((h, _), _)| (from..=to).contains(h)) {
            for (worker, count) in &round.counts {
                *total.entry(worker.clone()).or_insert(0) += count;
            }
        }
        total
    }

    /// Drops the rounds under `height`: they are booked and no longer needed in memory.
    pub fn prune_before(&mut self, height: u64) {
        self.rounds.retain(|(h, _), _| *h >= height);
    }

    /// Number of rounds held.
    #[must_use]
    pub fn rounds(&self) -> usize {
        self.rounds.len()
    }
}

/// A data directory.
#[derive(Debug, Clone)]
pub struct Ledger {
    dir: PathBuf,
}

/// Held by a running payout; a second one is refused while it lives.
#[derive(Debug)]
pub struct PayoutLock {
    _file: File,
}

impl Ledger {
    /// Opens the directory, creating it when it is not there.
    pub fn open(dir: &Path) -> io::Result<Ledger> {
        std::fs::create_dir_all(dir)?;
        Ok(Ledger { dir: dir.to_path_buf() })
    }

    /// `ledger.jsonl`.
    #[must_use]
    pub fn money_path(&self) -> PathBuf {
        self.dir.join("ledger.jsonl")
    }

    /// `shares.jsonl`.
    #[must_use]
    pub fn shares_path(&self) -> PathBuf {
        self.dir.join("shares.jsonl")
    }

    /// The books, read from disk now.
    pub fn books(&self) -> io::Result<Books> {
        Ok(Books::from_entries(read_entries(&self.money_path())?))
    }

    /// Every entry of the money file, in order.
    pub fn entries(&self) -> io::Result<Vec<Entry>> {
        read_entries(&self.money_path())
    }

    /// The money file, for appending.
    pub fn money(&self) -> io::Result<Journal> {
        Journal::open(&self.money_path())
    }

    /// The shares file, for appending.
    pub fn shares(&self) -> io::Result<Journal> {
        Journal::open(&self.shares_path())
    }

    /// The share book from disk, for the rounds at `min_height` and above.
    pub fn load_shares(&self, min_height: u64) -> io::Result<ShareBook> {
        Ok(ShareBook::load(read_entries(&self.shares_path())?, min_height))
    }

    /// Takes the payout lock, or says that another payout is running.
    pub fn payout_lock(&self) -> io::Result<PayoutLock> {
        let file = OpenOptions::new().create(true).append(true).open(self.dir.join("payout.lock"))?;
        match file.try_lock() {
            Ok(()) => Ok(PayoutLock { _file: file }),
            Err(std::fs::TryLockError::WouldBlock) => {
                Err(io::Error::new(io::ErrorKind::WouldBlock, "another payout is running on this data directory"))
            }
            Err(std::fs::TryLockError::Error(e)) => Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settled(height: u64, kind: Kind, parts: &[(&str, u64)]) -> Settled {
        let parts: Vec<Part> = parts.iter().map(|(w, a)| Part { worker: (*w).into(), amount: *a }).collect();
        let amount = parts.iter().map(|p| p.amount).sum::<u64>() + 1;
        Settled { height, hash: format!("h{height}"), kind, round: height, amount, fee: 0, remainder: 1, parts }
    }

    #[test]
    fn the_money_file_round_trips_and_folds_into_books() {
        let dir = tempfile::tempdir().unwrap();
        let ledger = Ledger::open(dir.path()).unwrap();
        let journal = ledger.money().unwrap();
        let entries = vec![
            Entry::Settled(settled(10, Kind::Winner, &[("a", 70), ("b", 30)])),
            Entry::Settled(settled(11, Kind::Shares, &[("a", 10)])),
            Entry::Cursor { height: 11 },
            Entry::Paid(Paid { worker: "a".into(), amount: 5, nonce: 0, tx: "aa".into(), raw: "bb".into(), tip: 800 }),
        ];
        journal.append(&entries, true).unwrap();
        let books = ledger.books().unwrap();
        assert_eq!(books.cursor, Some(11));
        assert_eq!(books.settled.len(), 2);
        assert_eq!(books.paid.len(), 1);
        // Maturity: height + 720 <= tip.
        let early = books.balances(729);
        assert_eq!(early["a"], Balance { earned: 80, matured: 0, paid: 5 });
        let mid = books.balances(730);
        assert_eq!(mid["a"].matured, 70);
        assert_eq!(mid["b"].payable(), 30);
        let late = books.balances(731);
        assert_eq!(late["a"].matured, 80);
        assert_eq!(late["a"].payable(), 75);
        assert_eq!(late["a"].owed(), 75);
    }

    #[test]
    fn a_torn_last_line_is_ignored_and_a_bad_middle_line_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("l.jsonl");
        std::fs::write(&path, "{\"t\":\"cursor\",\"height\":3}\n{\"t\":\"cursor\",\"hei").unwrap();
        let v: Vec<Entry> = read_entries(&path).unwrap();
        assert_eq!(v, vec![Entry::Cursor { height: 3 }]);
        std::fs::write(&path, "{\"t\":\"cursor\",\"height\":3}\nnot json\n{\"t\":\"cursor\",\"height\":4}\n").unwrap();
        assert!(read_entries::<Entry>(&path).is_err());
        assert_eq!(read_entries::<Entry>(&dir.path().join("absent.jsonl")).unwrap().len(), 0);
    }

    #[test]
    fn a_void_removes_the_credit_and_a_duplicate_books_once() {
        let s = settled(10, Kind::Winner, &[("a", 70)]);
        let books = Books::from_entries(vec![
            Entry::Settled(s.clone()),
            Entry::Settled(s.clone()),
            Entry::Settled(settled(12, Kind::Shares, &[("a", 5)])),
        ]);
        assert_eq!(books.settled.len(), 2);
        let voided = Books::from_entries(vec![
            Entry::Settled(s),
            Entry::Void { height: 10, hash: "h10".into() },
            Entry::Settled(settled(10, Kind::Winner, &[("b", 9)])),
        ]);
        // The new block at height 10 has the same test hash here, so it is booked again after the void.
        assert_eq!(voided.settled.len(), 1);
        assert_eq!(voided.balances(10_000)["b"].matured, 9);
    }

    #[test]
    fn retained_counts_fees_remainders_and_unattributed() {
        let mut a = settled(10, Kind::Winner, &[("a", 70)]);
        a.fee = 4;
        let mut u = settled(11, Kind::Unattributed, &[]);
        u.amount = 40;
        let r = Books::from_entries(vec![Entry::Settled(a), Entry::Settled(u)]).retained();
        assert_eq!(r, Retained { fee: 4, remainder: 1, unattributed: 40 });
    }

    #[test]
    fn unconfirmed_payments_are_the_ones_whose_nonce_is_not_consumed() {
        let p = |n| Paid { worker: "a".into(), amount: 1, nonce: n, tx: String::new(), raw: String::new(), tip: 0 };
        let books = Books {
            cursor: None,
            settled: vec![],
            paid: vec![p(0), p(1), p(2)],
            confirmed: std::collections::BTreeSet::default(),
        };
        assert_eq!(books.unconfirmed(2).len(), 1);
        assert_eq!(books.unconfirmed(3).len(), 0);
        assert_eq!(books.unconfirmed(0).len(), 3);
    }

    #[test]
    fn the_share_book_counts_once_per_attempt_and_prunes() {
        let mut book = ShareBook::default();
        let round: RoundKey = (5, "p".into());
        assert!(book.reserve(&round, [1; 32]));
        assert!(!book.reserve(&round, [1; 32]), "a duplicate is not a new share");
        book.credit(&round, "a");
        book.credit(&round, "a");
        book.credit(&round, "b");
        assert_eq!(book.counts(&round)["a"], 2);
        book.release(&round, &[1; 32]);
        assert!(book.reserve(&round, [1; 32]), "a released key may come again");
        book.reserve(&(9, "q".into()), [2; 32]);
        book.prune_before(6);
        assert_eq!(book.rounds(), 1);
        assert!(book.counts(&round).is_empty());
    }

    #[test]
    fn the_share_book_loads_from_disk_for_the_rounds_still_needed() {
        let dir = tempfile::tempdir().unwrap();
        let ledger = Ledger::open(dir.path()).unwrap();
        let j = ledger.shares().unwrap();
        let e = |h: u64, w: &str, k: u8| ShareEntry {
            h,
            prev: "p".into(),
            worker: w.into(),
            key: hex::encode([k; 32]),
            uncounted: false,
        };
        j.append(&[e(4, "a", 1), e(5, "a", 2), e(5, "b", 3)], false).unwrap();
        j.sync().unwrap();
        let book = ledger.load_shares(5).unwrap();
        assert_eq!(book.counts(&(5, "p".into())).len(), 2);
        assert!(book.counts(&(4, "p".into())).is_empty());
        assert_eq!(book.owner(&(5, "p".into()), &[3; 32]).as_deref(), Some("b"));
    }

    #[test]
    fn the_counts_of_a_window_add_the_rounds_of_its_heights_only() {
        let mut book = ShareBook::default();
        for (h, prev, worker) in [(4, "p", "a"), (5, "p", "a"), (5, "q", "b"), (6, "p", "a"), (7, "p", "c")] {
            book.credit(&(h, prev.into()), worker);
        }
        let window = book.counts_between(5, 6);
        assert_eq!(window, Counts::from([("a".into(), 2), ("b".into(), 1)]));
        assert!(book.counts_between(8, 9).is_empty());
    }

    #[test]
    fn a_line_that_only_records_a_sender_counts_for_nothing_and_survives_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let ledger = Ledger::open(dir.path()).unwrap();
        let entry =
            ShareEntry { h: 5, prev: "p".into(), worker: "a".into(), key: hex::encode([1u8; 32]), uncounted: true };
        ledger.shares().unwrap().append(&[entry], true).unwrap();
        let book = ledger.load_shares(0).unwrap();
        let round: RoundKey = (5, "p".into());
        assert!(book.counts(&round).is_empty());
        assert_eq!(book.owner(&round, &[1; 32]).as_deref(), Some("a"));
        // A line written before the field existed is a counted share.
        let old: ShareEntry = serde_json::from_str("{\"h\":1,\"prev\":\"p\",\"worker\":\"a\",\"key\":\"00\"}").unwrap();
        assert!(!old.uncounted);
    }

    #[test]
    fn one_payout_at_a_time() {
        let dir = tempfile::tempdir().unwrap();
        let ledger = Ledger::open(dir.path()).unwrap();
        let first = ledger.payout_lock().unwrap();
        let second = ledger.payout_lock().unwrap_err();
        assert_eq!(second.kind(), io::ErrorKind::WouldBlock);
        drop(first);
        assert!(ledger.payout_lock().is_ok());
    }
}
