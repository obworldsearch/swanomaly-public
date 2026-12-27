//! Transaction validation and execution (§6.3, §6.13–§6.16, §7.5, §8.2, §13.6, B.4, ADR 0013).
//!
//! [`check_stateless`] runs every check that needs no state (chain id, fee floor, encoding,
//! strict signatures, memo and policy shapes); the mempool caches its result. [`apply`] runs the
//! stateful checks, then writes. A transaction either applies completely or returns an error
//! before its first write, so callers only need the overlay journal as a safety net.

use swanomaly_consensus::rules::minimum_fee;
use swanomaly_consensus::sponsorship::{WeightSnapshot, sponsor};
use swanomaly_crypto::{auth, ed25519};
use swanomaly_primitives::Address;
use swanomaly_primitives::address::protocol_accounts::{
    BURN, DEV_FUND, DEV_FUND_VESTING, SPONSORSHIP_POOL, TABLE_COUNCIL,
};
use swanomaly_primitives::hash::{Hash, encode};
use swanomaly_primitives::params::{MEMO_MAX, REGISTRY_ACTIVATION_DELAY};
use swanomaly_primitives::state::{
    ScheduledChange, Sponsorship, TABLE_ACTIVE, TABLE_DEPRECATED, TABLE_RETIRED, TABLE_SCHEDULED, TableState,
};
use swanomaly_primitives::transaction::{
    AuthKey, KeySignature, MultisigPolicy, RegistryAction, SignedTransaction, Transaction, TxKind, key_rotation_message,
};

use crate::error::TxError;
use crate::store::{Overlay, StateKey};

/// Largest number of keys in a multisig policy (ADR 0013). Key indexes are `u8`.
pub const MULTISIG_MAX_KEYS: usize = 16;

/// Block context of a transaction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TxContext {
    /// Chain id of the network.
    pub chain_id: u32,
    /// Height of the block that includes the transaction.
    pub height: u64,
}

/// Address of a named protocol account.
#[must_use]
pub fn protocol(name: &str) -> Address {
    Address::protocol_account(name)
}

/// Serialised size used by the fee rule: `borsh(SignedTransaction)` (ADR 0013).
pub fn encoded_len(stx: &SignedTransaction) -> Result<usize, TxError> {
    Ok(encode(stx)?.len())
}

/// Checks a multisig policy's shape: 1 ≤ threshold ≤ N ≤ 16, distinct valid keys, required
/// indexes strictly increasing, below N and no more than the threshold.
pub fn validate_policy(policy: &MultisigPolicy) -> Result<(), TxError> {
    let n = policy.keys.len();
    let t = usize::from(policy.threshold);
    let distinct = policy.keys.iter().enumerate().all(|(i, k)| policy.keys.iter().skip(i + 1).all(|o| o != k));
    let required_ok = policy.required.windows(2).all(|w| w.first() < w.get(1))
        && policy.required.iter().all(|&r| usize::from(r) < n)
        && policy.required.len() <= t;
    if !(1..=MULTISIG_MAX_KEYS).contains(&n) || t == 0 || t > n || !distinct || !required_ok {
        return Err(TxError::InvalidPolicy);
    }
    // An ML-DSA-65 public key has no further check in FIPS 204: any 1,952 bytes decode, and the
    // type already fixes the length.
    for k in &policy.keys {
        let ed = match k {
            AuthKey::Ed25519(ed) | AuthKey::Hybrid { ed25519: ed, .. } => ed,
        };
        ed25519::check_public_key(ed).map_err(|_| TxError::InvalidPolicy)?;
    }
    Ok(())
}

/// The floor of a founder policy (ADR 0176), at a mainnet genesis and after every replacement: at least two signatures, at least one key
/// more than the threshold, no required key (so that one stolen key can do nothing and one lost key freezes nothing), and no Ed25519
/// half and no ML-DSA-65 half appearing twice. Two entries built on one secret (an Ed25519 key and a hybrid key with the same Ed25519
/// half, say) would let one stolen secret count twice, and one lost secret take two keys away, which in 2 of 3 freezes the account.
#[must_use]
pub fn founder_policy_floor(policy: &MultisigPolicy) -> bool {
    let halves = |k: &AuthKey| match k {
        AuthKey::Ed25519(ed) => (*ed, None),
        AuthKey::Hybrid { ed25519, ml_dsa_65 } => (*ed25519, Some(ml_dsa_65.clone())),
    };
    let independent = policy.keys.iter().enumerate().all(|(i, a)| {
        let (ed, ml) = halves(a);
        policy.keys.iter().skip(i + 1).all(|b| {
            let (other_ed, other_ml) = halves(b);
            ed != other_ed && (ml.is_none() || ml != other_ml)
        })
    });
    policy.threshold >= 2
        && policy.keys.len() > usize::from(policy.threshold)
        && policy.required.is_empty()
        && independent
}

/// Whether a founder account may move from `current` to `new` by a `MultisigRotate` (ADR 0176): `new` holds the floor, and an account
/// that holds only hybrid keys never goes back to a key without the post-quantum half.
/// Public so that the founder tool refuses, before anyone signs, what the node would refuse.
#[must_use]
pub fn rotation_allowed(current: &MultisigPolicy, new: &MultisigPolicy) -> bool {
    let hybrid = |p: &MultisigPolicy| p.keys.iter().all(|k| matches!(k, AuthKey::Hybrid { .. }));
    founder_policy_floor(new) && (hybrid(new) || !hybrid(current))
}

/// The accounts whose policy is the founder's: replaced only by `MultisigRotate`.
fn founder_account(address: &Address) -> bool {
    [TABLE_COUNCIL, DEV_FUND, DEV_FUND_VESTING].iter().any(|name| *address == protocol(name))
}

/// Checks that need no state. Returns the transaction id (the signing message).
pub fn check_stateless(stx: &SignedTransaction, chain_id: u32) -> Result<Hash, TxError> {
    let tx: &Transaction = &stx.tx;
    if tx.chain_id != chain_id {
        return Err(TxError::WrongChain);
    }
    if tx.fee < minimum_fee(encoded_len(stx)?) {
        return Err(TxError::FeeTooLow);
    }
    let sigs = &stx.signatures;
    if sigs.is_empty() || sigs.len() > MULTISIG_MAX_KEYS {
        return Err(TxError::Unauthorised);
    }
    if !sigs.windows(2).all(|w| w.first().map(|a| a.key_index) < w.get(1).map(|b| b.key_index)) {
        return Err(TxError::Unauthorised);
    }
    let id = tx.id()?;
    for s in sigs {
        auth::verify(&s.key, &id, &s.signature)?;
    }
    match &tx.kind {
        TxKind::Transfer { memo, .. } if memo.len() > MEMO_MAX => return Err(TxError::MemoTooLong),
        TxKind::MultisigCreate { policy } | TxKind::MultisigUpdate { policy } => validate_policy(policy)?,
        TxKind::MultisigRotate { policy, proofs } => {
            validate_policy(policy)?;
            if proofs.len() != policy.keys.len() {
                return Err(TxError::InvalidPolicy);
            }
            let message = key_rotation_message(tx.chain_id, &tx.sender, tx.nonce, policy)?;
            for (key, proof) in policy.keys.iter().zip(proofs) {
                auth::verify(key, &message, proof)?;
            }
        }
        _ => {}
    }
    Ok(id)
}

/// Signatures satisfy a policy: each key matches its index, at least `threshold` signatures,
/// every required index present. Signatures are already verified and strictly ordered.
/// Public so that the founder tool (`swanomaly-founder verify`) runs this very function, not a copy.
#[must_use]
pub fn satisfies(policy: &MultisigPolicy, sigs: &[KeySignature]) -> bool {
    let keys_match = sigs.iter().all(|s| policy.keys.get(usize::from(s.key_index)).is_some_and(|k| *k == s.key));
    let required = policy.required.iter().all(|r| sigs.iter().any(|s| s.key_index == *r));
    keys_match && sigs.len() >= usize::from(policy.threshold) && required
}

/// Public so that the transaction pool asks the same question as execution: a signature that is valid but not the
/// sender's must never take a sender's nonce in the pool.
pub fn authorise(
    sender: &Address,
    policy: Option<&MultisigPolicy>,
    kind: &TxKind,
    sigs: &[KeySignature],
) -> Result<(), TxError> {
    let ok = match (kind, policy) {
        // The owner converts a single-key account: the new policy must be met and the account's
        // own key must be one of its signers.
        (TxKind::MultisigCreate { policy: new }, None) => {
            satisfies(new, sigs) && sigs.iter().any(|s| Address::from_auth_key(&s.key) == *sender)
        }
        (TxKind::MultisigCreate { .. }, Some(_)) | (TxKind::MultisigUpdate { .. }, None) => {
            return Err(TxError::InvalidPolicy);
        }
        (_, Some(current)) => satisfies(current, sigs),
        (_, None) => match sigs {
            [only] => only.key_index == 0 && Address::from_auth_key(&only.key) == *sender,
            _ => false,
        },
    };
    if ok { Ok(()) } else { Err(TxError::Unauthorised) }
}

/// Which senders may send which kinds (ADR 0013). Public so that the transaction pool runs this very check.
pub fn check_sender(sender: &Address, kind: &TxKind) -> Result<(), TxError> {
    let council = *sender == protocol(TABLE_COUNCIL);
    match kind {
        TxKind::RegistryUpdate { .. } if !council => Err(TxError::WrongSender),
        TxKind::MultisigRotate { .. } if !founder_account(sender) => Err(TxError::WrongSender),
        // A founder policy is replaced only with proof that the new keys sign (ADR 0176).
        TxKind::MultisigUpdate { .. } if founder_account(sender) => Err(TxError::InvalidPolicy),
        _ => Ok(()),
    }
}

/// Validates and applies one transaction. Returns its fee.
pub fn apply(view: &mut Overlay<'_>, ctx: &TxContext, stx: &SignedTransaction) -> Result<u64, TxError> {
    let id = check_stateless(stx, ctx.chain_id)?;
    let tx = &stx.tx;
    let mut account = view.account(&tx.sender)?;
    if tx.nonce != account.nonce {
        return Err(TxError::BadNonce);
    }
    check_sender(&tx.sender, &tx.kind)?;
    authorise(&tx.sender, account.multisig.as_ref(), &tx.kind, &stx.signatures)?;

    let amount = match &tx.kind {
        TxKind::Transfer { amount, .. } | TxKind::SponsorTable { amount, .. } => *amount,
        _ => 0,
    };
    let spend = tx.fee.checked_add(amount).ok_or(TxError::Overflow)?;
    // Vesting founder coins may be spent at any time, but only in SponsorTable (brief C.3).
    let sponsor = matches!(tx.kind, TxKind::SponsorTable { .. });
    if spend > view.spendable(&tx.sender, &account, ctx.height, sponsor)? {
        return Err(TxError::InsufficientFunds);
    }

    // Validate the kind completely before the first write.
    let effect = plan(view, ctx, &id, &tx.kind, account.multisig.as_ref())?;
    if sponsor && tx.sender == protocol(DEV_FUND_VESTING) {
        let mut fv = view.founder_vesting()?;
        fv.sponsored = fv.sponsored.checked_add(spend).ok_or(TxError::Overflow)?;
        view.put(StateKey::founder_vesting(), &fv)?;
    }

    account.balance -= spend;
    account.nonce = account.nonce.checked_add(1).ok_or(TxError::Overflow)?;
    if let TxKind::MultisigCreate { policy }
    | TxKind::MultisigUpdate { policy }
    | TxKind::MultisigRotate { policy, .. } = &tx.kind
    {
        account.multisig = Some(policy.clone());
    }
    view.set_account(&tx.sender, &account)?;
    effect.write(view)?;
    Ok(tx.fee)
}

/// Whether a sponsorship could be applied to this state, caps included: the pool's admission check (node policy).
pub fn check_sponsorship(
    view: &Overlay<'_>,
    ctx: &TxContext,
    table_id: u32,
    amount: u64,
    duration: u32,
) -> Result<(), TxError> {
    plan_sponsor(view, ctx, &[0; 32], table_id, amount, duration).map(|_| ())
}

/// State changes of a validated transaction kind.
enum Effect {
    None,
    Credit(Address, u64),
    Sponsor { burned: u64, to_pool: u64, table: TableState, sponsorship: Sponsorship },
    Table(TableState),
    Schedule(u64, ScheduledChange, Option<TableState>),
}

impl Effect {
    fn write(self, view: &mut Overlay<'_>) -> Result<(), TxError> {
        match self {
            Effect::None => {}
            Effect::Credit(to, amount) => view.credit(&to, amount)?,
            Effect::Sponsor { burned, to_pool, table, sponsorship } => {
                view.credit(&protocol(BURN), burned)?;
                view.credit(&protocol(SPONSORSHIP_POOL), to_pool)?;
                view.set_table(&table)?;
                view.push_schedule(sponsorship.end_height, ScheduledChange::SponsorshipEnd { id: sponsorship.id })?;
                view.put(StateKey::sponsorship(&sponsorship.id), &sponsorship)?;
            }
            Effect::Table(t) => view.set_table(&t)?,
            Effect::Schedule(at, change, table) => {
                if let Some(t) = table {
                    view.set_table(&t)?;
                }
                view.push_schedule(at, change)?;
            }
        }
        Ok(())
    }
}

fn plan(
    view: &Overlay<'_>,
    ctx: &TxContext,
    id: &Hash,
    kind: &TxKind,
    current: Option<&MultisigPolicy>,
) -> Result<Effect, TxError> {
    match kind {
        TxKind::Transfer { to, amount, .. } => Ok(Effect::Credit(*to, *amount)),
        TxKind::MultisigCreate { .. } | TxKind::MultisigUpdate { .. } => Ok(Effect::None),
        TxKind::MultisigRotate { policy, .. } => match current {
            Some(current) if rotation_allowed(current, policy) => Ok(Effect::None),
            _ => Err(TxError::InvalidPolicy),
        },
        TxKind::SponsorTable { table_id, amount, duration_blocks } => {
            plan_sponsor(view, ctx, id, *table_id, *amount, *duration_blocks)
        }
        TxKind::RegistryUpdate { action } => plan_registry(view, ctx, action),
    }
}

fn plan_sponsor(
    view: &Overlay<'_>,
    ctx: &TxContext,
    id: &Hash,
    table_id: u32,
    amount: u64,
    duration: u32,
) -> Result<Effect, TxError> {
    let mut table = view.table(table_id)?.filter(|t| t.status == TABLE_ACTIVE).ok_or(TxError::UnknownTable)?;
    if table.entry.base_weight == 0 {
        return Err(TxError::TrainingOnlyTable);
    }
    let active: Vec<TableState> = view.tables()?.into_iter().filter(|t| t.status == TABLE_ACTIVE).collect();
    let total = active
        .iter()
        .try_fold(0u64, |acc, t| acc.checked_add(u64::from(t.entry.base_weight))?.checked_add(t.sponsored_weight));
    let all_sponsored = active.iter().try_fold(0u64, |acc, t| acc.checked_add(t.sponsored_weight));
    let snapshot = WeightSnapshot {
        table_base: u64::from(table.entry.base_weight),
        table_sponsored: table.sponsored_weight,
        all_sponsored: all_sponsored.ok_or(TxError::Overflow)?,
        total: total.ok_or(TxError::Overflow)?,
    };
    let s = sponsor(amount, duration, &snapshot)?;
    table.sponsored_weight = table.sponsored_weight.checked_add(s.added_weight).ok_or(TxError::Overflow)?;
    let start = ctx.height + 1;
    let sponsorship = Sponsorship {
        id: *id,
        table_id,
        weight: s.added_weight,
        start_height: start,
        end_height: start + u64::from(duration),
        pool_remaining: s.to_pool,
    };
    Ok(Effect::Sponsor { burned: s.burned, to_pool: s.to_pool, table, sponsorship })
}

/// Whether a table other than `table_id` can be drawn (Active, base weight above 0). With none, no block has a table, so no block
/// can carry the transaction that would bring one back: the chain would be stopped for good (ADR 0174).
fn another_table_can_be_drawn(view: &Overlay<'_>, table_id: u32) -> Result<bool, TxError> {
    Ok(view
        .tables()?
        .iter()
        .any(|t| t.entry.table_id != table_id && t.status == TABLE_ACTIVE && t.entry.base_weight > 0))
}

fn plan_registry(view: &Overlay<'_>, ctx: &TxContext, action: &RegistryAction) -> Result<Effect, TxError> {
    // An Upgrade carries a base weight too: it would give a training-only table the draw weight a Reweight is refused.
    if let RegistryAction::Upgrade(e) = action
        && e.base_weight > 0
        && view.table(e.table_id)?.is_some_and(|t| t.entry.base_weight == 0)
    {
        return Err(TxError::TrainingOnlyTable);
    }
    let delayed = ctx.height + REGISTRY_ACTIVATION_DELAY;
    let live = |id: u32| -> Result<TableState, TxError> {
        view.table(id)?.filter(|t| t.status != TABLE_RETIRED).ok_or(TxError::UnknownTable)
    };
    match action {
        // A table or a new version is playable only with its simulator and calibration curve, which are node software, and consensus cannot
        // know what a node carries. Drawn without them it stops the chain at that height, so both arrive with a release, never by a
        // transaction (ADR 0174).
        RegistryAction::Add(_) | RegistryAction::Upgrade(_) => Err(TxError::InvalidRegistryAction),
        RegistryAction::Reweight { table_id, base_weight, activation_height } => {
            let current = live(*table_id)?;
            if *base_weight == 0 {
                return Err(TxError::InvalidRegistryAction);
            }
            // A table of weight 0 is training only (ADR 0127): it has no attempt to play, so drawn it stops the chain.
            if current.entry.base_weight == 0 {
                return Err(TxError::TrainingOnlyTable);
            }
            if *activation_height < delayed {
                return Err(TxError::ActivationTooEarly);
            }
            Ok(Effect::Schedule(*activation_height, ScheduledChange::Registry(action.clone()), None))
        }
        RegistryAction::Deprecate { table_id, emergency } => {
            let mut current = live(*table_id)?;
            if current.status != TABLE_ACTIVE && current.status != TABLE_SCHEDULED {
                return Err(TxError::InvalidRegistryAction);
            }
            if !another_table_can_be_drawn(view, *table_id)? {
                return Err(TxError::InvalidRegistryAction);
            }
            if *emergency {
                // Emergency deprecation applies from the next block (§6.16, §11.5).
                current.status = TABLE_DEPRECATED;
                Ok(Effect::Table(current))
            } else {
                Ok(Effect::Schedule(delayed, ScheduledChange::Registry(action.clone()), None))
            }
        }
        RegistryAction::Retire { table_id } => {
            let mut current = live(*table_id)?;
            if current.status != TABLE_DEPRECATED {
                return Err(TxError::InvalidRegistryAction);
            }
            current.status = TABLE_RETIRED;
            Ok(Effect::Table(current))
        }
    }
}

/// Applies a scheduled registry change at its activation (end of block A − 1, ADR 0013).
/// Changes overtaken by later events (table retired, version moved on) are skipped.
pub fn apply_scheduled_registry(view: &mut Overlay<'_>, action: &RegistryAction) -> Result<(), TxError> {
    let id = match action {
        RegistryAction::Add(e) | RegistryAction::Upgrade(e) => e.table_id,
        RegistryAction::Reweight { table_id, .. }
        | RegistryAction::Deprecate { table_id, .. }
        | RegistryAction::Retire { table_id } => *table_id,
    };
    let Some(mut table) = view.table(id)? else { return Ok(()) };
    if table.status == TABLE_RETIRED {
        return Ok(());
    }
    match action {
        RegistryAction::Add(_) if table.status == TABLE_SCHEDULED => table.status = TABLE_ACTIVE,
        RegistryAction::Upgrade(entry) if entry.version > table.entry.version => {
            // A new version carries a new calibration curve: the correction restarts at 0.
            table.entry = entry.clone();
            table.c_t = 0;
            table.u_t = 0;
        }
        RegistryAction::Reweight { base_weight, .. } => table.entry.base_weight = *base_weight,
        // Checked again here: several delayed deprecations are each accepted while the others are still pending.
        RegistryAction::Deprecate { .. }
            if (table.status == TABLE_ACTIVE || table.status == TABLE_SCHEDULED)
                && another_table_can_be_drawn(view, id)? =>
        {
            table.status = TABLE_DEPRECATED;
        }
        _ => return Ok(()),
    }
    view.set_table(&table)?;
    Ok(())
}

/// Moves cygnets from `SPONSORSHIP_POOL` into the round share pool of the current block.
fn release_to_round_pool(view: &mut Overlay<'_>, amount: u64) -> Result<(), TxError> {
    if amount == 0 {
        return Ok(());
    }
    view.debit(&protocol(SPONSORSHIP_POOL), amount)?;
    let mut totals = view.chain_totals()?;
    totals.round_pool = totals.round_pool.checked_add(amount).ok_or(TxError::Overflow)?;
    view.set_chain_totals(&totals)?;
    Ok(())
}

/// Sponsorship release (§6.15, Q-09 decided by ADR 0017): when block h is drawn on a sponsored
/// table, every campaign of that table whose window contains h releases one share per remaining
/// window block, `pool_remaining − floor(pool_remaining × (end − 1 − h) / (end − h))`, into the
/// block's round share pool. Shares of blocks drawn on other tables stay in the pool and are
/// spread over the campaign's later draws.
pub fn release_sponsorships(view: &mut Overlay<'_>, table_id: u32, height: u64) -> Result<(), TxError> {
    let campaigns: Vec<Sponsorship> = view
        .entries_of_kind(swanomaly_primitives::state::StateKind::Sponsorship)
        .iter()
        .map(|(_, v)| borsh::from_slice::<Sponsorship>(v).map_err(|_| crate::StateError::Corrupt))
        .collect::<Result<_, _>>()?;
    for mut s in campaigns {
        if s.table_id != table_id || height < s.start_height || height >= s.end_height || s.pool_remaining == 0 {
            continue;
        }
        let remaining = u128::from(s.end_height - height);
        let keep = u128::from(s.pool_remaining) * (remaining - 1) / remaining;
        let release = s.pool_remaining - u64::try_from(keep).map_err(|_| TxError::Overflow)?;
        s.pool_remaining -= release;
        view.put(StateKey::sponsorship(&s.id), &s)?;
        release_to_round_pool(view, release)?;
    }
    Ok(())
}

/// Ends a sponsorship campaign at the end of its last block: its weight leaves the table, the
/// funds it has not released go to that block's round share pool (ADR 0017), and the campaign
/// record is removed.
pub fn end_sponsorship(view: &mut Overlay<'_>, id: &Hash) -> Result<(), TxError> {
    let Some(s) = view.sponsorship(id)? else { return Ok(()) };
    if let Some(mut t) = view.table(s.table_id)? {
        t.sponsored_weight = t.sponsored_weight.saturating_sub(s.weight);
        view.set_table(&t)?;
    }
    release_to_round_pool(view, s.pool_remaining)?;
    view.delete(StateKey::sponsorship(id));
    Ok(())
}
