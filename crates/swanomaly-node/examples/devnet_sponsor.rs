//! Devnet only: the devnet faucet (a key derived from the public devnet seed) sends one `SponsorTable` transaction to a
//! running devnet node, and prints the transaction id. Used by `tools/campaign-devnet.sh` (ADR 0169, ADR 0171).
//!
//! ```text
//! devnet_sponsor <rpc host:port> <table_id> <added weight> <duration blocks> [fee extra percent]
//! ```
//!
//! A transaction the chain cannot include yet stays in the mempool; one with the same nonce replaces it only with a fee at least 10 % higher
//! (replace-by-fee), hence the optional extra percent.
//!
//! The amount is `weight × duration × SPONSOR_P0`, the price when the table has no sponsored weight yet. Never part of a release.

#![allow(
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "a command-line helper for the devnet, never part of a release"
)]

use std::io::{Read, Write};
use std::net::TcpStream;

use serde_json::{Value, json};

use swanomaly_consensus::rules::minimum_fee;
use swanomaly_node::devnet::DevnetKeys;
use swanomaly_primitives::Network;
use swanomaly_primitives::hash::encode;
use swanomaly_primitives::params::SPONSOR_P0;
use swanomaly_primitives::transaction::{KeySignature, SignedTransaction, Transaction, TxKind};

const CHAIN: u32 = 3;

fn rpc(addr: &str, method: &str, params: &Value) -> anyhow::Result<Value> {
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params }).to_string();
    let mut s = TcpStream::connect(addr)?;
    write!(
        s,
        "POST / HTTP/1.1\r\nHost: {addr}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )?;
    let mut out = String::new();
    s.read_to_string(&mut out)?;
    let json = out.split("\r\n\r\n").nth(1).ok_or_else(|| anyhow::anyhow!("no body"))?;
    Ok(serde_json::from_str(json)?)
}

fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    anyhow::ensure!(
        (4..=5).contains(&a.len()),
        "usage: devnet_sponsor <rpc host:port> <table_id> <added weight> <duration blocks> [fee extra percent]"
    );
    let extra: u64 = a.get(4).map_or(Ok(0), |x| x.parse())?;
    let (addr, table_id, weight, duration): (&str, u32, u64, u32) =
        (&a[0], a[1].parse()?, a[2].parse()?, a[3].parse()?);
    let keys = DevnetKeys::derive()?;
    let me = keys.faucet.address();
    let text = me.encode(Network::Devnet)?;
    let acct = rpc(addr, "get_account", &json!({ "address": text }))?;
    let nonce = acct["result"]["nonce"].as_u64().ok_or_else(|| anyhow::anyhow!("no nonce: {acct}"))?;
    let amount = weight * u64::from(duration) * SPONSOR_P0;
    let kind = TxKind::SponsorTable { table_id, amount, duration_blocks: duration };
    let sign = |fee: u64| -> anyhow::Result<SignedTransaction> {
        let tx = Transaction { chain_id: CHAIN, sender: me, nonce, fee, kind: kind.clone() };
        let id = tx.id()?;
        Ok(SignedTransaction {
            tx,
            signatures: vec![KeySignature::ed25519(0, keys.faucet.public_key(), keys.faucet.sign(&id))],
        })
    };
    let fee = minimum_fee(encode(&sign(0)?)?.len()) * (100 + extra) / 100;
    let signed = sign(fee)?;
    let reply = rpc(addr, "send_transaction", &json!({ "raw": hex::encode(encode(&signed)?) }))?;
    println!(
        "sender {text} nonce {nonce} amount {amount} cygnets weight {weight} blocks {duration} table {table_id} fee {fee}"
    );
    println!("{reply}");
    Ok(())
}
