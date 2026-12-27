//! Replays pool shares for a pool written in another language (`PROTOCOL.md`, section 5): one share per line on standard input (the
//! `ShareLeaf` bytes in hex), one answer per line on standard output: `ok` when the nonce replays to the trace digest of the share,
//! the score reaches the share rarity and the ticket is the hash of the digest and the template; `bad <reason>` otherwise.
//! The round, the miner address, the pool threshold and duplicates are for the caller to check.
#![allow(clippy::print_stdout, clippy::unwrap_used, missing_docs)]

use std::io::{BufRead, Write};

use swanomaly_consensus::lottery::{attempt_seed, ticket};
use swanomaly_node::replay::ReferenceReplay;
use swanomaly_primitives::block::ShareLeaf;
use swanomaly_state::replay::AttemptReplay;

fn check(line: &str) -> Result<(), String> {
    let raw = hex::decode(line.trim()).map_err(|_| "not hex")?;
    let leaf: ShareLeaf = borsh::from_slice(&raw).map_err(|_| "not a share")?;
    let template_hash = leaf.template.hash().map_err(|_| "template does not encode")?;
    if leaf.ticket != ticket(&leaf.trace_digest, &template_hash) {
        return Err("ticket does not match the trace digest".into());
    }
    let seed = attempt_seed(&template_hash, &leaf.nonce);
    let t = &leaf.template;
    let out = ReferenceReplay.replay(t.table_id, t.table_version, &seed, t.rarity_bits).map_err(|e| e.to_string())?;
    if out.trace_digest != leaf.trace_digest {
        return Err("the replay gives another trace digest".into());
    }
    if !out.wins_share {
        return Err("the score is under the share rarity".into());
    }
    Ok(())
}

fn main() -> std::io::Result<()> {
    let mut out = std::io::stdout().lock();
    for line in std::io::stdin().lock().lines() {
        match check(&line?) {
            Ok(()) => writeln!(out, "ok")?,
            Err(reason) => writeln!(out, "bad {reason}")?,
        }
        out.flush()?;
    }
    Ok(())
}
