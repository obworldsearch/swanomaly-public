//! Paying the workers, off the chain's accounting: `Transfer` transactions from the pool account.
//!
//! A payout reads the books, takes the workers whose matured balance (credits at least 720 blocks old, minus what was already sent) is at
//! least the minimum, signs one `Transfer` each with the pool key and sends it through the node (`SendTransaction`). Rules that keep it
//! safe to run again and again:
//!
//! * a payment is written to the ledger (with its signed bytes, `fsync`ed) **before** it is sent: a crash between the two leaves a
//!   payment on file that the next run sends again, never a payment on the chain that the books do not know;
//! * a payment whose account nonce has not been consumed is unconfirmed: the next run sends it again and creates no new payment;
//! * a payment whose nonce has been consumed is looked for in the blocks since it was sent: found, it is confirmed; not found, another
//!   transaction took its nonce, the payment never happened, and the worker is owed it again (review 2026-12-19, P-6);
//! * the total sent never exceeds the account's spendable balance (the chain's own maturity rule), whatever the books say;
//! * one payout at a time per data directory (a lock file);
//! * nothing is paid while the account has used a nonce the books never wrote: a restored or older copy of the books does not know the
//!   latest payments and would send them again (`accept-nonce` records transactions the operator made by hand);
//! * one run sends at most [`MAX_PAYMENTS_PER_RUN`] payments, the workers paid longest ago first: the next run pays the others;
//! * the network fee of each transaction is paid by the pool on top of the amount.
//!
//! The pool account must send transactions only through this command, or its nonces and its confirmation test lose their meaning.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context, bail, ensure};
use swanomaly_consensus::rules::minimum_fee;
use swanomaly_primitives::hash::encode;
use swanomaly_primitives::transaction::{
    AuthKey, AuthSig, KeySignature, MultisigPolicy, SignedTransaction, Transaction, TxKind,
};
use swanomaly_primitives::{Address, Network};
use swanomaly_rpc::grpc::pb;

use crate::keyfile::PoolKey;
use crate::ledger::{Balance, Books, Entry, Ledger, Paid, next_nonce};
use crate::settle::{Upstream, retry};
use swanomaly_primitives::block::Block;

/// Most payments of one run: the node's mempool takes no transaction more than 64 nonces above the account's (ADR 0013).
pub const MAX_PAYMENTS_PER_RUN: u64 = 64;

/// How far under its signing tip a payment is looked for: a reorganisation can put it in a lower block.
const REORG_MARGIN: u64 = 64;

/// A signed transfer.
pub struct SignedPayment {
    /// Borsh bytes of the signed transaction.
    pub raw: Vec<u8>,
    /// Transaction id.
    pub id: [u8; 32],
    /// The network fee, which the pool pays.
    pub fee: u64,
}

/// How the pool account signs a payment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Signing {
    /// The Ed25519 key signs alone (a classical account with no policy).
    Ed25519,
    /// The hybrid Ed25519 + ML-DSA-65 key of the seed signs alone (a hybrid account, or a classical address converted in place).
    Hybrid,
}

/// Decides how the pool account signs, from its real state and not from "has a policy" (ADR 0134, ADR 0144 D4).
///
/// * the pool address is the **hybrid** address (version 0x01) of the key: the hybrid key signs alone, no policy is needed (and a policy
///   on it is refused: the pool pays only from a single-key account);
/// * the pool address is the **classical** address (version 0x00) of the key:
///   * no policy: the Ed25519 key signs;
///   * the finished conversion, a 1-of-1 policy over the hybrid key of this seed: the hybrid key signs;
///   * the 2-of-2 step of the conversion ({the Ed25519 key, the hybrid key}, the update not yet sent): refused, neither key alone can move
///     funds, finish the conversion in a wallet first;
///   * any other policy: refused;
/// * any other address: the key is not the pool account's.
///
/// `multisig_policy` is the borsh policy the node reports for the account (empty when there is none).
pub fn signing_for(key: &PoolKey, pool: &Address, pool_text: &str, multisig_policy: &[u8]) -> anyhow::Result<Signing> {
    let hybrid_key = key.hybrid().public_key();
    let policy = if multisig_policy.is_empty() {
        None
    } else {
        Some(borsh::from_slice::<MultisigPolicy>(multisig_policy).context("the account policy does not decode")?)
    };
    if *pool == key.hybrid_address() {
        ensure!(
            policy.is_none(),
            "the pool account {pool_text} has a multisig policy: the pool pays only from a single-key account"
        );
        return Ok(Signing::Hybrid);
    }
    ensure!(*pool == key.address(), "the key file is not the key of the pool address {pool_text}");
    let Some(policy) = policy else { return Ok(Signing::Ed25519) };
    let own = AuthKey::Ed25519(key.ed25519().public_key());
    if policy.threshold == 1 && policy.keys == [hybrid_key.clone()] && policy.required.is_empty() {
        return Ok(Signing::Hybrid);
    }
    if policy.threshold == 2
        && policy.keys.len() == 2
        && policy.keys.contains(&own)
        && policy.keys.contains(&hybrid_key)
    {
        bail!(
            "the pool account {pool_text} is half way through its conversion to a hybrid key (the 2-of-2 step): finish the conversion in a wallet before paying"
        );
    }
    bail!("the pool account {pool_text} has a multisig policy this command cannot sign for")
}

/// Signs a transfer from the pool account `sender` with the minimum fee, as `signing` says.
pub fn sign_transfer(
    key: &PoolKey,
    sender: Address,
    signing: Signing,
    network: Network,
    nonce: u64,
    to: Address,
    amount: u64,
) -> anyhow::Result<SignedPayment> {
    let hybrid = signing == Signing::Hybrid;
    let kind = TxKind::Transfer { to, amount, memo: Vec::new() };
    let (ed, hy) = (key.ed25519(), key.hybrid());
    let make = |fee: u64| -> anyhow::Result<(SignedTransaction, [u8; 32])> {
        let tx = Transaction { chain_id: network.chain_id(), sender, nonce, fee, kind: kind.clone() };
        let id = tx.id().map_err(|e| anyhow::anyhow!("{e}"))?;
        let (auth_key, signature) = if hybrid {
            let sig = hy.sign(&id, &mut rand::rng()).map_err(|e| anyhow::anyhow!("signing: {e}"))?;
            (hy.public_key(), sig)
        } else {
            (AuthKey::Ed25519(ed.public_key()), AuthSig::Ed25519(ed.sign(&id)))
        };
        Ok((SignedTransaction { tx, signatures: vec![KeySignature { key_index: 0, key: auth_key, signature }] }, id))
    };
    // The fee does not change the length of the signatures, so the size measured with fee 0 is the final size.
    let (draft, _) = make(0)?;
    let fee = minimum_fee(encode(&draft).map_err(|e| anyhow::anyhow!("{e}"))?.len());
    let (stx, id) = make(fee)?;
    Ok(SignedPayment { raw: encode(&stx).map_err(|e| anyhow::anyhow!("{e}"))?, id, fee })
}

/// The workers to pay: matured balance at least `min_payout` (and at least 1), in worker order, with the amount.
#[must_use]
pub fn payable(balances: &BTreeMap<String, Balance>, min_payout: u64) -> Vec<(String, u64)> {
    balances
        .iter()
        .map(|(w, b)| (w.clone(), b.payable()))
        .filter(|(_, amount)| *amount > 0 && *amount >= min_payout)
        .collect()
}

/// What a payout did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PayoutReport {
    /// The tip.
    pub tip: u64,
    /// Payments sent now: worker, cygnets, transaction id (hex).
    pub sent: Vec<(String, u64, String)>,
    /// Payments of an earlier run that were not confirmed and were sent again.
    pub resent: usize,
    /// Workers with a payable balance that the spendable balance of the account could not cover.
    pub unfunded: usize,
    /// Workers under the minimum.
    pub below_minimum: usize,
    /// Payments that would be sent, in a dry run.
    pub planned: Vec<(String, u64)>,
    /// Payments whose nonce another transaction took: not paid, owed again.
    pub lost: usize,
    /// Workers left for the next run: this one already sends as many payments as the node's mempool takes.
    pub deferred: usize,
}

/// What the blocks hold: which of the wanted transactions, and every transaction of the pool account at one of the wanted nonces.
#[derive(Default)]
struct OnChain {
    found: BTreeSet<[u8; 32]>,
    by_nonce: BTreeMap<u64, ([u8; 32], TxKind)>,
}

/// Looks for the payments `wanted` (id to nonce) in the blocks from `from` to the tip, read from the tip down.
async fn find_on_chain(
    upstream: &Upstream,
    pool: &Address,
    wanted: &BTreeMap<[u8; 32], u64>,
    from: u64,
    tip: u64,
) -> anyhow::Result<OnChain> {
    let mut chain = OnChain::default();
    let nonces: BTreeSet<u64> = wanted.values().copied().collect();
    for height in (from.max(1)..=tip).rev() {
        if chain.found.len() == wanted.len() {
            break;
        }
        let reply = retry(|| {
            let mut node = upstream.clone();
            let req = pb::BlockRequest { selector: Some(pb::block_request::Selector::Height(height)) };
            async move { node.get_block(req).await }
        })
        .await
        .with_context(|| format!("get_block {height}: the payment cannot be looked for"))?;
        let block: Block = borsh::from_slice(&reply.raw).context("a block does not decode")?;
        for stx in block.body.transactions.iter().filter(|t| t.tx.sender == *pool) {
            let Ok(id) = stx.tx.id() else { continue };
            if wanted.contains_key(&id) {
                chain.found.insert(id);
            }
            if nonces.contains(&stx.tx.nonce) {
                chain.by_nonce.insert(stx.tx.nonce, (id, stx.tx.kind.clone()));
            }
        }
    }
    Ok(chain)
}

/// Sends payments of an earlier run again; returns how many the node took (one already in its mempool may be refused, which is fine).
async fn resend(upstream: &Upstream, unconfirmed: &[&Paid]) -> anyhow::Result<usize> {
    let mut taken = 0;
    for p in unconfirmed {
        let raw = hex::decode(&p.raw).context("a stored payment does not decode")?;
        borsh::from_slice::<SignedTransaction>(&raw).context("a stored payment does not decode")?;
        let sent = retry(|| {
            let mut node = upstream.clone();
            let req = pb::RawRequest { raw: raw.clone() };
            async move { node.send_transaction(req).await }
        })
        .await;
        match sent {
            Ok(_) => taken += 1,
            Err(s) => {
                tracing::warn!(worker = %p.worker, error = %s.message(), "an unconfirmed payment was refused when sent again (it may be in the mempool already)");
            }
        }
    }
    Ok(taken)
}

/// A nonce the account has used belongs to some transaction: ours, or another one. "The nonce moved" was taken for "the payment is in a block",
/// and a payment whose nonce another transaction took was recorded as paid for ever (review 2026-12-19, P-6). Each payment whose nonce is used is
/// looked for in the blocks since it was sent: found, it is confirmed; not found, it is lost and the worker is owed it again.
#[allow(clippy::too_many_arguments)]
async fn reconcile(
    upstream: &Upstream,
    ledger: &Ledger,
    books: &mut Books,
    pool_text: &str,
    pool: &Address,
    network: Network,
    accepted_nonce: u64,
    account_nonce: u64,
    tip: u64,
    dry_run: bool,
    report: &mut PayoutReport,
) -> anyhow::Result<()> {
    let mut to_check: Vec<([u8; 32], Paid)> = Vec::new();
    for p in books.paid.iter().filter(|p| p.nonce < account_nonce && !books.confirmed.contains(&p.tx)) {
        let id: [u8; 32] =
            hex::decode(&p.tx).ok().and_then(|v| v.try_into().ok()).context("a stored payment id does not decode")?;
        to_check.push((id, p.clone()));
    }
    let Some(from) = to_check.iter().map(|(_, p)| p.tip).min() else { return Ok(()) };
    let wanted: BTreeMap<[u8; 32], u64> = to_check.iter().map(|(id, p)| (*id, p.nonce)).collect();
    let chain = find_on_chain(upstream, pool, &wanted, from.saturating_sub(REORG_MARGIN), tip).await?;
    let found = &chain.found;
    // Not found is only "lost" if the chain that was searched is one where the nonce is still used.
    let nonce_now = if found.len() == wanted.len() {
        account_nonce
    } else {
        retry(|| {
            let mut node = upstream.clone();
            let req = pb::AccountRequest { address: pool_text.to_string() };
            async move { node.get_account(req).await }
        })
        .await
        .context("get_account")?
        .nonce
    };
    let mut resolved = Vec::new();
    for (id, p) in &to_check {
        // The transaction that used the nonce, when the blocks show one the books did not write.
        let other = chain.by_nonce.get(&p.nonce).filter(|(other, _)| {
            let other = hex::encode(other);
            !books.paid.iter().any(|b| b.tx == other)
        });
        let same = other.is_some_and(|(_, kind)| {
            matches!(kind, TxKind::Transfer { to, amount, .. }
                if *amount == p.amount && to.encode(network).is_ok_and(|to| to == p.worker))
        });
        if found.contains(id) || same {
            // `same`: the very payment under another signature (another copy of the books signed it): the worker has it.
            resolved.push(Entry::Confirmed { tx: p.tx.clone() });
        } else {
            if let Some((other, _)) = other {
                ensure!(
                    p.nonce < accepted_nonce,
                    "nonce {} was used by transaction {}, which these books do not hold: probably a payment from another copy of the \
                     books. Nothing is paid. Bring its lines into these books; only if you made this transfer yourself, run \
                     `accept-nonce --nonce {account_nonce}`",
                    p.nonce,
                    hex::encode(other)
                );
            }
            ensure!(
                nonce_now > p.nonce,
                "the chain was reorganised during this run: nothing new is paid, run it again"
            );
            tracing::error!(worker = %p.worker, amount = p.amount, tx = %p.tx, nonce = p.nonce,
                "the nonce of this payment was used by another transaction: the payment never happened and the worker is owed it again");
            resolved.push(Entry::Lost { tx: p.tx.clone() });
            report.lost += 1;
        }
    }
    if !dry_run {
        ledger.money()?.append(&resolved, true)?;
    }
    for e in resolved {
        books.apply(e);
    }
    Ok(())
}

/// One payout run.
#[allow(clippy::too_many_lines)]
pub async fn run(
    upstream: &Upstream,
    ledger: &Ledger,
    key: &PoolKey,
    pool_text: &str,
    min_payout: u64,
    dry_run: bool,
) -> anyhow::Result<PayoutReport> {
    let _lock = ledger.payout_lock().context("payout lock")?;
    let info = retry(|| {
        let mut node = upstream.clone();
        async move { node.get_network_info(pb::Empty {}).await }
    })
    .await
    .context("get_network_info")?;
    let network = Network::from_chain_id(info.chain_id).context("unknown chain id")?;
    let pool = Address::decode(pool_text, network).context("the pool address is not an address of this network")?;
    let account = retry(|| {
        let mut node = upstream.clone();
        let req = pb::AccountRequest { address: pool_text.to_string() };
        async move { node.get_account(req).await }
    })
    .await
    .context("get_account")?;
    let signing = signing_for(key, &pool, pool_text, &account.multisig_policy)?;
    // The tip is read after the account: every transaction its nonce counts is then in a block at or under it.
    let info = retry(|| {
        let mut node = upstream.clone();
        async move { node.get_network_info(pb::Empty {}).await }
    })
    .await
    .context("get_network_info")?;
    let entries = ledger.entries()?;
    let known = next_nonce(&entries);
    let accepted =
        entries.iter().filter_map(|e| if let Entry::NonceAccepted { up_to } = e { Some(*up_to) } else { None }).max();
    let accepted = accepted.unwrap_or(0);
    if let Some(known) = known
        && account.nonce > known
    {
        bail!(
            "the pool account is at nonce {} and these books know of nothing from nonce {known} on: they are older than the last payment, \
             or the account was used by hand. Nothing is paid. Bring the books up to date; only if you made these transactions yourself, \
             run `accept-nonce --nonce {}`",
            account.nonce,
            account.nonce
        );
    }
    let mut books = Books::from_entries(entries);
    let mut report = PayoutReport { tip: info.height, ..PayoutReport::default() };

    reconcile(
        upstream,
        ledger,
        &mut books,
        pool_text,
        &pool,
        network,
        accepted,
        account.nonce,
        info.height,
        dry_run,
        &mut report,
    )
    .await?;

    // Payments not confirmed yet: send them again and wait for them before making new ones.
    let unconfirmed = books.unconfirmed(account.nonce);
    if !unconfirmed.is_empty() {
        report.resent = if dry_run { 0 } else { resend(upstream, &unconfirmed).await? };
        tracing::warn!(
            count = unconfirmed.len(),
            "payments of an earlier run are not confirmed yet: no new payment until they are"
        );
        return Ok(report);
    }

    let balances = books.balances(info.height);
    let owed_but_small = balances.values().filter(|b| b.payable() > 0 && b.payable() < min_payout).count();
    report.below_minimum = owed_but_small;
    let mut spendable = account.spendable;
    let mut nonce = account.nonce;
    let journal = ledger.money()?;
    // Never paid first, then the one paid longest ago: with more workers than one run takes, every one of them gets its turn.
    let mut due = payable(&balances, min_payout);
    let last_paid: BTreeMap<&str, usize> = books.paid.iter().enumerate().map(|(i, p)| (p.worker.as_str(), i)).collect();
    due.sort_by_key(|(worker, _)| last_paid.get(worker.as_str()).copied());
    for (worker, amount) in due {
        let Ok(to) = Address::decode(&worker, network) else {
            tracing::warn!(%worker, "a worker address is not valid on this network: not paying it");
            continue;
        };
        if nonce - account.nonce >= MAX_PAYMENTS_PER_RUN {
            report.deferred += 1;
            continue;
        }
        let signed = sign_transfer(key, pool, signing, network, nonce, to, amount)?;
        let cost = amount.saturating_add(signed.fee);
        if cost > spendable {
            report.unfunded += 1;
            tracing::warn!(%worker, amount, spendable, "the pool account cannot cover this payment yet");
            continue;
        }
        if dry_run {
            report.planned.push((worker, amount));
            spendable -= cost;
            nonce += 1;
            continue;
        }
        let tx_id = hex::encode(signed.id);
        // On file first, then sent.
        journal.append(
            &[Entry::Paid(Paid {
                worker: worker.clone(),
                amount,
                nonce,
                tx: tx_id.clone(),
                raw: hex::encode(&signed.raw),
                tip: info.height,
            })],
            true,
        )?;
        spendable -= cost;
        nonce += 1;
        let tx: SignedTransaction = borsh::from_slice(&signed.raw)?;
        let sent = retry(|| {
            let mut node = upstream.clone();
            let req = pb::RawRequest { raw: encode(&tx).unwrap_or_default() };
            async move { node.send_transaction(req).await }
        })
        .await;
        match sent {
            Ok(_) => {
                tracing::info!(%worker, amount, tx = %tx_id, "payment sent");
                report.sent.push((worker, amount, tx_id));
            }
            Err(s) => {
                // It stays on file: the next run sends it again.
                tracing::warn!(%worker, error = %s.message(), "the node refused the payment; it is on file and will be sent again");
                bail!(
                    "the node refused a payment: {}. If it will never take it, `void-payment --tx {tx_id}` removes it from the books",
                    s.message()
                );
            }
        }
    }
    Ok(report)
}

/// Removes from the books a payment the node refuses for good, so that it stops blocking the later ones and the worker is owed it again.
/// Only a payment whose nonce is still free can be voided here (one whose nonce was used is settled by `run`, which looks in the blocks), and
/// only if the node refuses to take it now for a reason other than already holding it: a payment the node holds may still be mined.
///
/// # Errors
/// The payment is unknown, or its nonce was used, or the node took it or already has it.
pub async fn void(upstream: &Upstream, ledger: &Ledger, pool_text: &str, tx: &str) -> anyhow::Result<()> {
    let _lock = ledger.payout_lock().context("payout lock")?;
    let books = ledger.books()?;
    let p = books.paid.iter().find(|p| p.tx == tx).context("no such payment in the books")?;
    ensure!(!books.confirmed.contains(&p.tx), "this payment is confirmed in a block");
    let account = retry(|| {
        let mut node = upstream.clone();
        let req = pb::AccountRequest { address: pool_text.to_string() };
        async move { node.get_account(req).await }
    })
    .await
    .context("get_account")?;
    ensure!(
        p.nonce >= account.nonce,
        "the nonce of this payment is used: run a payout, which looks for it in the blocks and settles it"
    );
    let raw = hex::decode(&p.raw).context("a stored payment does not decode")?;
    let sent = retry(|| {
        let mut node = upstream.clone();
        let req = pb::RawRequest { raw: raw.clone() };
        async move { node.send_transaction(req).await }
    })
    .await;
    match sent {
        Ok(_) => bail!("the node took the payment: it is pending now, nothing is voided"),
        Err(s) if s.message().contains("already known") => {
            bail!("the node already holds this payment: it may still be mined, nothing is voided")
        }
        Err(s) if s.message().contains("replacement fee") => {
            bail!("the node holds another transaction under this nonce: wait until it is in a block, nothing is voided")
        }
        Err(s) if s.message().contains("nonce already used") => {
            bail!("the nonce of this payment is used: run a payout, which looks for it in the blocks and settles it")
        }
        Err(s) if matches!(s.code(), tonic::Code::FailedPrecondition | tonic::Code::InvalidArgument) => {
            tracing::warn!(tx, error = %s.message(), "payment voided: the node refuses it");
            ledger.money()?.append(&[Entry::Lost { tx: tx.to_string() }], true)?;
            Ok(())
        }
        Err(s) => Err(s).context("the node did not answer about this payment: nothing is voided"),
    }
}

/// Records that the transactions of the pool account under `nonce`, unknown to the books, were made by the operator by hand.
///
/// # Errors
/// `nonce` is not the account's nonce now.
pub async fn accept_nonce(upstream: &Upstream, ledger: &Ledger, pool_text: &str, nonce: u64) -> anyhow::Result<()> {
    let _lock = ledger.payout_lock().context("payout lock")?;
    let account = retry(|| {
        let mut node = upstream.clone();
        let req = pb::AccountRequest { address: pool_text.to_string() };
        async move { node.get_account(req).await }
    })
    .await
    .context("get_account")?;
    ensure!(nonce == account.nonce, "the nonce of the account is {}, not {nonce}", account.nonce);
    ledger.money()?.append(&[Entry::NonceAccepted { up_to: nonce }], true)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use swanomaly_crypto::auth::verify;

    fn balances(v: &[(&str, u64, u64, u64)]) -> BTreeMap<String, Balance> {
        v.iter().map(|(w, e, m, p)| ((*w).to_string(), Balance { earned: *e, matured: *m, paid: *p })).collect()
    }

    #[test]
    fn only_matured_balances_at_least_the_minimum_are_payable() {
        let b = balances(&[
            ("a", 1_000, 1_000, 0),     // all matured
            ("b", 1_000, 0, 0),         // nothing matured yet
            ("c", 1_000, 600, 100),     // 500 payable
            ("d", 1_000, 90, 0),        // under the minimum
            ("e", 1_000, 1_000, 1_000), // already paid
        ]);
        assert_eq!(payable(&b, 100), vec![("a".to_string(), 1_000), ("c".to_string(), 500)]);
        assert_eq!(payable(&b, 0), vec![("a".to_string(), 1_000), ("c".to_string(), 500), ("d".to_string(), 90)]);
    }

    fn pool_key() -> PoolKey {
        PoolKey::from_secret([4; 32])
    }

    fn text(a: &Address) -> String {
        a.encode(Network::Devnet).unwrap()
    }

    #[test]
    fn an_ed25519_payment_is_a_valid_transfer_with_the_minimum_fee() {
        let key = pool_key();
        let to = Address::from_ed25519_public_key(&[8; 32]);
        let p = sign_transfer(&key, key.address(), Signing::Ed25519, Network::Devnet, 7, to, 1_234).unwrap();
        let stx: SignedTransaction = borsh::from_slice(&p.raw).unwrap();
        assert_eq!(stx.tx.sender, key.address());
        assert_eq!((stx.tx.nonce, stx.tx.chain_id), (7, Network::Devnet.chain_id()));
        assert_eq!(stx.tx.kind, TxKind::Transfer { to, amount: 1_234, memo: vec![] });
        assert_eq!(stx.tx.fee, p.fee);
        assert_eq!(p.fee, minimum_fee(p.raw.len()));
        assert_eq!(stx.tx.id().unwrap(), p.id);
        let sig = &stx.signatures[0];
        verify(&sig.key, &p.id, &sig.signature).unwrap();
        // The signature is bound to this transaction: another nonce does not verify under it.
        let mut other = stx.tx.clone();
        other.nonce = 8;
        assert!(verify(&sig.key, &other.id().unwrap(), &sig.signature).is_err());
    }

    #[test]
    fn a_converted_classical_account_signs_hybrid_and_keeps_its_address() {
        let key = pool_key();
        let to = Address::from_ed25519_public_key(&[8; 32]);
        let p = sign_transfer(&key, key.address(), Signing::Hybrid, Network::Devnet, 0, to, 5).unwrap();
        let stx: SignedTransaction = borsh::from_slice(&p.raw).unwrap();
        let sig = &stx.signatures[0];
        assert!(matches!(sig.key, AuthKey::Hybrid { .. }) && matches!(sig.signature, AuthSig::Hybrid { .. }));
        verify(&sig.key, &p.id, &sig.signature).unwrap();
        assert_eq!(p.fee, minimum_fee(p.raw.len()));
        assert_eq!(stx.tx.sender, key.address());
    }

    #[test]
    fn a_payment_from_a_hybrid_address_carries_the_hybrid_key_that_hashes_to_the_sender() {
        let key = pool_key();
        let to = Address::from_ed25519_public_key(&[8; 32]);
        let p = sign_transfer(&key, key.hybrid_address(), Signing::Hybrid, Network::Devnet, 3, to, 77).unwrap();
        let stx: SignedTransaction = borsh::from_slice(&p.raw).unwrap();
        assert_eq!(stx.tx.sender, key.hybrid_address());
        assert_eq!(stx.tx.sender.0[0], 0x01);
        let sig = &stx.signatures[0];
        assert!(matches!(sig.key, AuthKey::Hybrid { .. }) && matches!(sig.signature, AuthSig::Hybrid { .. }));
        // The sender is the address of the key in the record, as the chain checks it.
        assert_eq!(Address::from_auth_key(&sig.key), stx.tx.sender);
        verify(&sig.key, &p.id, &sig.signature).unwrap();
        assert_eq!(stx.tx.fee, p.fee);
        assert_eq!(p.fee, minimum_fee(p.raw.len()));
        // About 5.4 KB, so about 54,000 cygnets (10 per byte): far above an Ed25519 payment.
        assert!((5_300..5_500).contains(&p.raw.len()), "size {}", p.raw.len());
        let ed = sign_transfer(&key, key.address(), Signing::Ed25519, Network::Devnet, 3, to, 77).unwrap();
        assert!(p.fee > 25 * ed.fee);
    }

    fn policy(threshold: u8, keys: Vec<AuthKey>) -> Vec<u8> {
        borsh::to_vec(&MultisigPolicy { threshold, keys, required: vec![] }).unwrap()
    }

    #[test]
    fn the_signing_is_decided_from_the_address_and_the_real_policy() {
        let key = pool_key();
        let (v0, v1) = (key.address(), key.hybrid_address());
        let own = AuthKey::Ed25519(key.ed25519().public_key());
        let hybrid = key.hybrid().public_key();
        // A hybrid address signs hybrid with no policy at all.
        assert_eq!(signing_for(&key, &v1, &text(&v1), &[]).unwrap(), Signing::Hybrid);
        // A hybrid address with a policy is refused.
        assert!(signing_for(&key, &v1, &text(&v1), &policy(1, vec![hybrid.clone()])).is_err());
        // A classical address with no policy: Ed25519, as before.
        assert_eq!(signing_for(&key, &v0, &text(&v0), &[]).unwrap(), Signing::Ed25519);
        // The finished conversion (1-of-1 over the hybrid key): hybrid.
        assert_eq!(signing_for(&key, &v0, &text(&v0), &policy(1, vec![hybrid.clone()])).unwrap(), Signing::Hybrid);
        // The 2-of-2 step: refused with a clear message, whatever the order of the keys.
        for keys in [vec![own.clone(), hybrid.clone()], vec![hybrid.clone(), own.clone()]] {
            let e = signing_for(&key, &v0, &text(&v0), &policy(2, keys)).unwrap_err();
            assert!(format!("{e}").contains("half way through its conversion"), "{e}");
        }
        // Another policy (a 1-of-1 over the Ed25519 key, or over another hybrid key) is not one this command can sign for.
        assert!(signing_for(&key, &v0, &text(&v0), &policy(1, vec![own.clone()])).is_err());
        let other = PoolKey::from_secret([9; 32]).hybrid().public_key();
        assert!(signing_for(&key, &v0, &text(&v0), &policy(1, vec![other])).is_err());
        // A policy that does not decode.
        assert!(signing_for(&key, &v0, &text(&v0), &[1, 2, 3]).is_err());
        // An address that is neither of the key.
        let stranger = PoolKey::from_secret([5; 32]);
        for a in [stranger.address(), stranger.hybrid_address()] {
            let e = signing_for(&key, &a, &text(&a), &[]).unwrap_err();
            assert!(format!("{e}").contains("not the key of the pool address"), "{e}");
        }
    }
}
