//! # swanomaly-fuzz
//!
//! Bounded-time mutational fuzzing of every decoder that reads untrusted input (ADR 0058): Borsh
//! templates, shares, transactions and blocks, bech32 addresses, P2P gossip and
//! sync messages, the node's JSON-RPC and the public API's queries.
//!
//! The dev image has stable Rust only, so libFuzzer (`cargo fuzz`, nightly) is not used. Instead
//! each target starts from valid encodings taken from a real devnet chain, mutates them (bit flips,
//! interesting integers over length prefixes, insertions, deletions, truncation, splicing) and
//! keeps inputs that pass decoding as new bases: a cheap stand-in for coverage feedback. Every
//! target is a plain `fn(&[u8])`, so it plugs into a `cargo fuzz` `fuzz_target!` unchanged when a
//! nightly toolchain is available.
//!
//! A target fails by panicking: a decoder panic, a broken round trip (an accepted encoding that is
//! not canonical) or a server error on the public API.

#![forbid(unsafe_code)]

pub mod raw_sig;
pub mod targets;

use std::panic::AssertUnwindSafe;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Instant;

/// Largest input a mutation produces.
pub const MAX_INPUT: usize = 1 << 20;
/// Largest corpus kept per target.
const MAX_CORPUS: usize = 512;

/// What a target did with an input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Refused (the normal fate of a mutated input).
    Rejected,
    /// Decoded and processed: kept as a base for further mutations.
    Accepted,
}

/// The function a target runs on each input.
pub type RunFn = Box<dyn Fn(&[u8]) -> Outcome>;

/// A fuzz target: valid seed inputs and a function over untrusted bytes that must never panic.
pub struct Target {
    /// Name used by `--target` and in reports.
    pub name: &'static str,
    /// Valid encodings to start from.
    pub seeds: Vec<Vec<u8>>,
    /// The function under test.
    pub run: RunFn,
}

/// A deterministic xorshift64* generator (reproducible runs from a printed seed).
pub struct Rng(u64);

impl Rng {
    /// A generator from a seed (zero is replaced).
    #[must_use]
    pub fn new(seed: u64) -> Rng {
        Rng(if seed == 0 { 0x9E37_79B9_7F4A_7C15 } else { seed })
    }

    /// The next 64 random bits.
    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// A number in `0..n` (`n` > 0).
    pub fn below(&mut self, n: usize) -> usize {
        usize::try_from(self.next_u64() % u64::try_from(n.max(1)).unwrap_or(u64::MAX)).unwrap_or(0)
    }

    /// A random byte.
    pub fn byte(&mut self) -> u8 {
        self.next_u64().to_le_bytes()[0]
    }
}

const BYTES: [u8; 6] = [0x00, 0x01, 0x7f, 0x80, 0xfe, 0xff];
const U32S: [u32; 10] = [0, 1, 2, 0xff, 0x100, 0xffff, 0x1_0000, 0x7fff_ffff, 0x8000_0000, 0xffff_ffff];
const U64S: [u64; 6] = [0, 1, u64::MAX, 0x7fff_ffff_ffff_ffff, 0x8000_0000_0000_0000, 1 << 32];

fn overwrite(out: &mut [u8], at: usize, bytes: &[u8]) {
    for (i, b) in bytes.iter().enumerate() {
        if let Some(slot) = out.get_mut(at + i) {
            *slot = *b;
        }
    }
}

/// One mutation of `input` (one to four elementary edits), possibly spliced with `other`.
pub fn mutate(rng: &mut Rng, input: &[u8], other: &[u8]) -> Vec<u8> {
    let mut out = input.to_vec();
    for _ in 0..=rng.below(4) {
        let len = out.len();
        let at = rng.below(len.max(1));
        match rng.below(9) {
            0 if len > 0 => {
                let bit = rng.below(8);
                if let Some(b) = out.get_mut(at) {
                    *b ^= 1 << bit;
                }
            }
            1 if len > 0 => overwrite(&mut out, at, &[BYTES[rng.below(BYTES.len())]]),
            2 => {
                let n = 1 + rng.below(16);
                let bytes: Vec<u8> = (0..n).map(|_| rng.byte()).collect();
                let at = at.min(len);
                out.splice(at..at, bytes);
            }
            3 if len > 0 => {
                let end = (at + 1 + rng.below(32)).min(len);
                out.drain(at..end);
            }
            4 => out.truncate(at),
            5 if len > 0 => overwrite(&mut out, at, &U32S[rng.below(U32S.len())].to_le_bytes()),
            6 if len > 0 => overwrite(&mut out, at, &U64S[rng.below(U64S.len())].to_le_bytes()),
            7 if !other.is_empty() => {
                let from = rng.below(other.len());
                out.truncate(at);
                out.extend_from_slice(&other[from..]);
            }
            _ if len > 0 => {
                let end = (at + 1 + rng.below(64)).min(len);
                let chunk = out[at..end].to_vec();
                out.splice(at..at, chunk);
            }
            _ => out.push(rng.byte()),
        }
    }
    out.truncate(MAX_INPUT);
    out
}

/// A failing input.
#[derive(Clone, Debug)]
pub struct Crash {
    /// The input.
    pub input: Vec<u8>,
    /// The panic message and location.
    pub message: String,
}

/// The result of fuzzing one target.
#[derive(Debug)]
pub struct Report {
    /// Target name.
    pub name: &'static str,
    /// Inputs executed.
    pub execs: u64,
    /// Inputs accepted.
    pub accepted: u64,
    /// Final corpus size.
    pub corpus: usize,
    /// Distinct failures (by message), first input of each.
    pub crashes: Vec<Crash>,
}

static LAST_PANIC: Mutex<Option<String>> = Mutex::new(None);

/// Where a build with `panic = "abort"` (the production release profile) saves the input that was running when a panic aborted the
/// process, and that input. With unwinding the panic is caught and reported as a [`Crash`] instead.
static ABORT_RECORD: Mutex<Option<(PathBuf, Vec<u8>)>> = Mutex::new(None);

/// Replaces the panic hook with one that records the message instead of printing it.
pub fn install_quiet_hook() {
    std::panic::set_hook(Box::new(|info| {
        if let Ok(mut last) = LAST_PANIC.lock() {
            *last = Some(info.to_string());
        }
        // Under `panic = "abort"` nothing returns from here: write the failing input and the message first.
        if cfg!(panic = "abort")
            && let Ok(record) = ABORT_RECORD.lock()
            && let Some((dir, input)) = record.as_ref()
        {
            let _ = std::fs::create_dir_all(dir);
            let _ = std::fs::write(dir.join("abort-input.bin"), input);
            let _ = std::fs::write(dir.join("abort-message.txt"), info.to_string());
        }
    }));
}

/// Under `panic = "abort"`, remember the input of every execution and write it to `<dir>/abort-input.bin` (with the message in
/// `abort-message.txt`) when a panic aborts the process. A no-op with unwinding. Call after [`install_quiet_hook`].
pub fn record_aborts_in(dir: PathBuf) {
    if cfg!(panic = "abort")
        && let Ok(mut record) = ABORT_RECORD.lock()
    {
        *record = Some((dir, Vec::new()));
    }
}

/// One mutation of `base` for the target called `name`: the region-aware mutations of the raw signature targets a part of the time,
/// the generic ones otherwise.
fn mutate_for(name: &str, rng: &mut Rng, base: &[u8], other: &[u8]) -> Vec<u8> {
    match raw_sig::layout(name) {
        Some(layout) if rng.below(4) != 0 => {
            let first = raw_sig::mutate_regions(rng, base, other, layout);
            // Sometimes two edits: a region one and a generic one.
            if rng.below(4) == 0 { mutate(rng, &first, other) } else { first }
        }
        _ => mutate(rng, base, other),
    }
}

/// Runs `input` through `target`; `Err` carries the panic message.
pub fn execute(target: &Target, input: &[u8]) -> Result<Outcome, String> {
    if cfg!(panic = "abort")
        && let Ok(mut record) = ABORT_RECORD.lock()
        && let Some((_, saved)) = record.as_mut()
    {
        saved.clear();
        saved.extend_from_slice(input);
    }
    std::panic::catch_unwind(AssertUnwindSafe(|| (target.run)(input))).map_err(|payload| {
        LAST_PANIC.lock().ok().and_then(|mut l| l.take()).unwrap_or_else(|| {
            payload
                .downcast_ref::<&str>()
                .map(ToString::to_string)
                .or_else(|| payload.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "panic".into())
        })
    })
}

/// When a run stops.
#[derive(Clone, Copy, Debug)]
pub enum Budget {
    /// At this instant.
    Until(Instant),
    /// After this many executions.
    Execs(u64),
}

/// Counts one execution; `true` when the input should join the corpus.
fn record(report: &mut Report, input: &[u8], result: Result<Outcome, String>) -> bool {
    report.execs += 1;
    match result {
        Ok(Outcome::Accepted) => {
            report.accepted += 1;
            true
        }
        Ok(Outcome::Rejected) => false,
        Err(message) => {
            if report.crashes.len() < 16 && report.crashes.iter().all(|c| c.message != message) {
                report.crashes.push(Crash { input: input.to_vec(), message });
            }
            false
        }
    }
}

/// Fuzzes one target: its seeds and the empty input first, then mutations until the budget ends.
pub fn fuzz(target: &Target, rng: &mut Rng, budget: Budget) -> Report {
    let mut corpus: Vec<Vec<u8>> = target.seeds.clone();
    let mut report = Report { name: target.name, execs: 0, accepted: 0, corpus: 0, crashes: Vec::new() };
    let mut fixed: Vec<Vec<u8>> = target.seeds.clone();
    fixed.push(Vec::new());
    for input in &fixed {
        let result = execute(target, input);
        record(&mut report, input, result);
    }
    let done = |execs: u64| match budget {
        Budget::Until(t) => Instant::now() >= t,
        Budget::Execs(n) => execs >= n,
    };
    while !done(report.execs) {
        let input = if corpus.is_empty() || rng.below(32) == 0 {
            (0..rng.below(256)).map(|_| rng.byte()).collect()
        } else {
            let base = &corpus[rng.below(corpus.len())];
            let other = &corpus[rng.below(corpus.len())];
            mutate_for(target.name, rng, base, other)
        };
        let result = execute(target, &input);
        if record(&mut report, &input, result) {
            if corpus.len() < MAX_CORPUS {
                corpus.push(input);
            } else {
                let slot = rng.below(MAX_CORPUS);
                corpus[slot] = input;
            }
        }
    }
    report.corpus = corpus.len();
    report
}

#[cfg(test)]
mod tests;
