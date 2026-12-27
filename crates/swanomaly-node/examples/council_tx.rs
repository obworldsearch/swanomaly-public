//! Devnet only: signs and sends what the Table Council and the founder accounts can sign, for the devnet rehearsal
//! `tools/council-devnet.py`. Every key is derived from a public devnet label. Never part of a release.
//!
//! ```text
//! council_tx address <account>
//! council_tx <rpc> send <account> <signers> <kind> [arguments ...]
//! ```
//! `account`: `council`, `dev-fund`, `dev-fund-vesting`, `faucet` or `user-<n>`.
//! `signers`: `index:key,index:key`, or `-` for the two first devnet founder keys (the faucet and a user sign with their own).
//! `key`: `f0` to `f2` (the devnet founder keys), `k<n>` (a throwaway Ed25519 key) or `h<n>` (a throwaway hybrid key).
//!
//! Kinds: `transfer <account> <cygnets>`, `reweight <table> <weight> <height>`, `deprecate <table> <now|later>`,
//! `retire <table>`, `add <code> <weight> <height>`, `upgrade <table> <version> <min bits> <max bits> <weight> <height>`,
//! `sponsor <table> <cygnets> <blocks>`, `update <threshold> <keys>`, `rotate <threshold> <keys> [good|no-proof|bad-proof]`.
//!
//! `AHEAD=<n>` in the environment signs for the account's nonce plus `n`, to put several transactions in one block. `FEE_X=<n>`
//! multiplies the minimum fee (default 2): a refused transaction stays in the node's pool, and another with the same nonce has to
//! pay at least 10 % more.

#![allow(clippy::print_stdout, clippy::indexing_slicing, clippy::arithmetic_side_effects, reason = "a devnet helper")]

use std::io::{Read, Write};
use std::net::TcpStream;

use serde_json::{Value, json};
use swanomaly_consensus::rules::minimum_fee;
use swanomaly_crypto::auth::HybridKeyPair;
use swanomaly_crypto::ed25519::KeyPair;
use swanomaly_node::devnet::DevnetKeys;
use swanomaly_primitives::address::protocol_accounts::{DEV_FUND, DEV_FUND_VESTING, TABLE_COUNCIL};
use swanomaly_primitives::catalog::CATALOG;
use swanomaly_primitives::family::TableCode;
use swanomaly_primitives::hash::{encode, tagged_hash};
use swanomaly_primitives::params::BIT_UNIT;
use swanomaly_primitives::transaction::{
    AuthKey, AuthSig, KeySignature, MultisigPolicy, RegistryAction, SignedTransaction, TableEntry, Transaction, TxKind,
    key_rotation_message,
};
use swanomaly_primitives::{Address, Network};

enum Signer {
    Ed(KeyPair),
    Hybrid(HybridKeyPair),
}

impl Signer {
    fn public(&self) -> AuthKey {
        match self {
            Signer::Ed(k) => AuthKey::Ed25519(k.public_key()),
            Signer::Hybrid(k) => k.public_key(),
        }
    }

    fn sign(&self, message: &[u8]) -> anyhow::Result<AuthSig> {
        Ok(match self {
            Signer::Ed(k) => AuthSig::Ed25519(k.sign(message)),
            Signer::Hybrid(k) => k.sign_deterministic(message).map_err(|e| anyhow::anyhow!("{e:?}"))?,
        })
    }
}

fn seed(label: &str) -> [u8; 32] {
    tagged_hash("swanomaly/devnet/council-rehearsal", label.as_bytes())
}

fn key(name: &str) -> anyhow::Result<Signer> {
    let keys = DevnetKeys::derive()?;
    Ok(match name.split_at(1) {
        ("f", n) => {
            let n: usize = n.parse()?;
            let mut founders = keys.founders;
            anyhow::ensure!(n < founders.len(), "no founder key {n}");
            Signer::Ed(founders.swap_remove(n))
        }
        ("k", _) => Signer::Ed(KeyPair::from_secret(&seed(name))),
        ("h", _) => Signer::Hybrid(HybridKeyPair::from_ed25519_seed(&seed(name))),
        _ => anyhow::bail!("unknown key {name}"),
    })
}

fn account(name: &str) -> anyhow::Result<Address> {
    Ok(match name {
        "council" => Address::protocol_account(TABLE_COUNCIL),
        "dev-fund" => Address::protocol_account(DEV_FUND),
        "dev-fund-vesting" => Address::protocol_account(DEV_FUND_VESTING),
        "faucet" => DevnetKeys::derive()?.faucet.address(),
        user if user.starts_with("user-") => KeyPair::from_secret(&seed(user)).address(),
        other => anyhow::bail!("unknown account {other}"),
    })
}

fn signers(sender: &str, spec: &str) -> anyhow::Result<Vec<(u8, Signer)>> {
    if spec == "-" {
        return Ok(match sender {
            "faucet" => vec![(0, Signer::Ed(DevnetKeys::derive()?.faucet))],
            user if user.starts_with("user-") => vec![(0, Signer::Ed(KeyPair::from_secret(&seed(user))))],
            _ => vec![(0, key("f0")?), (1, key("f1")?)],
        });
    }
    spec.split(',')
        .map(|pair| {
            let (index, name) = pair.split_once(':').ok_or_else(|| anyhow::anyhow!("signer is index:key"))?;
            Ok((index.parse()?, key(name)?))
        })
        .collect()
}

fn entry(code: &str, weight: u32, version: u32, bits: (i64, i64), height: u64) -> anyhow::Result<TableEntry> {
    let parsed = TableCode::parse(code).map_err(|e| anyhow::anyhow!("{e:?}"))?;
    let row = CATALOG.iter().find(|r| r.code == code).unwrap_or(&CATALOG[0]);
    let mut e =
        row.genesis_entry(bits.0 * BIT_UNIT, bits.1 * BIT_UNIT).map_err(|e| anyhow::anyhow!("catalogue: {e:?}"))?;
    e.table_id = parsed.table_id();
    e.family = parsed.family.code_bytes();
    e.code = code.as_bytes().try_into()?;
    e.base_weight = weight;
    e.version = version;
    e.activation_height = height;
    Ok(e)
}

fn code_of(table_id: u32) -> anyhow::Result<&'static str> {
    CATALOG
        .iter()
        .find(|r| r.table_code().is_ok_and(|c| c.table_id() == table_id))
        .map(|r| r.code)
        .ok_or_else(|| anyhow::anyhow!("no catalogue row for table {table_id}"))
}

fn policy(threshold: &str, names: &str) -> anyhow::Result<(MultisigPolicy, Vec<Signer>)> {
    let members = names.split(',').map(key).collect::<anyhow::Result<Vec<_>>>()?;
    let keys = members.iter().map(Signer::public).collect();
    Ok((MultisigPolicy { threshold: threshold.parse()?, keys, required: vec![] }, members))
}

fn kind(sender: Address, nonce: u64, words: &[&str]) -> anyhow::Result<TxKind> {
    let registry = |action| TxKind::RegistryUpdate { action };
    Ok(match words {
        ["transfer", to, amount] => TxKind::Transfer { to: account(to)?, amount: amount.parse()?, memo: vec![] },
        ["reweight", table, weight, at] => registry(RegistryAction::Reweight {
            table_id: table.parse()?,
            base_weight: weight.parse()?,
            activation_height: at.parse()?,
        }),
        ["deprecate", table, when] => {
            registry(RegistryAction::Deprecate { table_id: table.parse()?, emergency: *when == "now" })
        }
        ["retire", table] => registry(RegistryAction::Retire { table_id: table.parse()? }),
        ["add", code, weight, at] => {
            registry(RegistryAction::Add(entry(code, weight.parse()?, 1, (8, 40), at.parse()?)?))
        }
        ["upgrade", table, version, min, max, weight, at] => registry(RegistryAction::Upgrade(entry(
            code_of(table.parse()?)?,
            weight.parse()?,
            version.parse()?,
            (min.parse()?, max.parse()?),
            at.parse()?,
        )?)),
        ["sponsor", table, amount, blocks] => {
            TxKind::SponsorTable { table_id: table.parse()?, amount: amount.parse()?, duration_blocks: blocks.parse()? }
        }
        ["update", threshold, names] => TxKind::MultisigUpdate { policy: policy(threshold, names)?.0 },
        ["rotate", threshold, names, rest @ ..] => {
            let (policy, members) = policy(threshold, names)?;
            let chain = Network::Devnet.chain_id();
            let message = key_rotation_message(chain, &sender, nonce, &policy)?;
            let mut proofs = members.iter().map(|m| m.sign(&message)).collect::<anyhow::Result<Vec<_>>>()?;
            match rest.first().copied().unwrap_or("good") {
                "good" => {}
                "no-proof" => {
                    proofs.pop();
                }
                "bad-proof" => {
                    if let Some(last) = proofs.last_mut() {
                        *last = members[0].sign(&message)?;
                    }
                }
                other => anyhow::bail!("unknown proof choice {other}"),
            }
            TxKind::MultisigRotate { policy, proofs }
        }
        _ => anyhow::bail!("unknown kind: see the head of this file"),
    })
}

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
    let text = out.split("\r\n\r\n").nth(1).ok_or_else(|| anyhow::anyhow!("no body"))?;
    Ok(serde_json::from_str(text)?)
}

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let a: Vec<&str> = args.iter().map(String::as_str).collect();
    match a.as_slice() {
        ["address", name] => println!("{}", account(name)?.encode(Network::Devnet)?),
        [r, "send", from, with, words @ ..] => {
            let sender = account(from)?;
            let text = sender.encode(Network::Devnet)?;
            let on_chain = rpc(r, "get_account", &json!({ "address": text }))?;
            let ahead: u64 = std::env::var("AHEAD").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
            let nonce =
                on_chain["result"]["nonce"].as_u64().ok_or_else(|| anyhow::anyhow!("no nonce: {on_chain}"))? + ahead;
            let kind = kind(sender, nonce, words)?;
            let signers = signers(from, with)?;
            let build = |fee: u64| -> anyhow::Result<SignedTransaction> {
                let tx = Transaction { chain_id: Network::Devnet.chain_id(), sender, nonce, fee, kind: kind.clone() };
                let id = tx.id()?;
                let signatures = signers
                    .iter()
                    .map(|(i, k)| Ok(KeySignature { key_index: *i, key: k.public(), signature: k.sign(&id)? }))
                    .collect::<anyhow::Result<Vec<_>>>()?;
                Ok(SignedTransaction { tx, signatures })
            };
            let times: u64 = std::env::var("FEE_X").ok().and_then(|v| v.parse().ok()).unwrap_or(2);
            let fee = minimum_fee(encode(&build(0)?)?.len()) * times;
            let signed = build(fee)?;
            let reply = rpc(r, "send_transaction", &json!({ "raw": hex::encode(encode(&signed)?) }))?;
            println!("{}", json!({ "id": hex::encode(signed.tx.id()?), "nonce": nonce, "fee": fee, "reply": reply }));
        }
        _ => anyhow::bail!("see the head of this file"),
    }
    Ok(())
}
