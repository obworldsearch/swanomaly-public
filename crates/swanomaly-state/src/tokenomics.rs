//! Supply and founder-account figures read from chain state (ADR 0087): the data behind the
//! explorer labels and the supply dashboard (brief C.7, G.3). Everything here is public chain
//! data; nothing is consensus.

use borsh::BorshDeserialize;

use swanomaly_consensus::emission::{
    Ramp, founder_locked, founder_reserved, locked, loyalty_locked, mining_ceiling, scheduled_with, unemitted,
};
use swanomaly_primitives::Address;
use swanomaly_primitives::address::protocol_accounts::{BURN, DEV_FUND, DEV_FUND_VESTING, SPONSORSHIP_POOL};
use swanomaly_primitives::params::{BPS_DENOMINATOR, INITIAL_SUBSIDY};
use swanomaly_primitives::state::{Account, LabelledAccount, StateKind, TestnetParticipant, TokenomicsSnapshot};

use crate::error::StateError;
use crate::store::{Overlay, Store};

fn labelled(view: &Overlay<'_>, name: &str, height: u64) -> Result<LabelledAccount, StateError> {
    let address = Address::protocol_account(name);
    let account = view.account(&address)?;
    Ok(LabelledAccount {
        address,
        balance: account.balance,
        spendable: view.spendable(&address, &account, height, false)?,
    })
}

/// Reads the snapshot from a committed store.
pub fn snapshot(store: &Store) -> Result<TokenomicsSnapshot, StateError> {
    let view = Overlay::new(store);
    let params = view.tokenomics()?;
    let totals = view.chain_totals()?;
    let next = totals.height + 1;
    let ramp = Ramp::of(&params);
    let era_full = INITIAL_SUBSIDY.checked_shr(u32::try_from(next / 1_000_000).unwrap_or(64)).unwrap_or(0);
    let factor = if era_full == 0 {
        BPS_DENOMINATOR
    } else {
        u64::try_from(u128::from(scheduled_with(ramp, next)) * u128::from(BPS_DENOMINATOR) / u128::from(era_full))
            .unwrap_or(BPS_DENOMINATOR)
    };
    let fv = view.founder_vesting()?;
    let (mut participants, mut payouts, mut vesting_locked, mut bonuses, mut bonus_locked) =
        (0u64, 0u64, 0u64, 0u64, 0u64);
    for (key, bytes) in view.entries_of_kind(StateKind::TestnetParticipant) {
        let p = TestnetParticipant::try_from_slice(&bytes).map_err(|_| StateError::Corrupt)?;
        let address = Address(key.id.as_slice().try_into().map_err(|_| StateError::Corrupt)?);
        participants += 1;
        payouts = payouts.saturating_add(p.payout);
        bonuses = bonuses.saturating_add(p.bonus);
        bonus_locked = bonus_locked.saturating_add(loyalty_locked(p.bonus, next));
        if let Some(v) = view.account(&address)?.vesting {
            vesting_locked = vesting_locked.saturating_add(locked(&v, next));
        }
    }
    // One pass over the accounts, so the supply is what the state holds, not what a formula
    // predicts. Linear in the number of accounts (ADR 0106).
    let mut account_balances = 0u64;
    for (_, bytes) in view.entries_of_kind(StateKind::Account) {
        let account = Account::try_from_slice(&bytes).map_err(|_| StateError::Corrupt)?;
        account_balances = account_balances.checked_add(account.balance).ok_or(StateError::Corrupt)?;
    }
    let balance = |name: &str| view.account(&Address::protocol_account(name)).map(|a| a.balance);
    Ok(TokenomicsSnapshot {
        params,
        height: totals.height,
        mined_supply: totals.mined_supply,
        mining_ceiling: mining_ceiling(ramp),
        slow_start_unemitted: unemitted(ramp),
        slow_start_factor_bps: factor,
        operations: labelled(&view, DEV_FUND, next)?,
        founder_vesting: labelled(&view, DEV_FUND_VESTING, next)?,
        founder_vesting_locked: founder_locked(&fv, &params),
        founder_sponsored: fv.sponsored,
        founder_reserved: founder_reserved(&fv, &params),
        burned: view.account(&Address::protocol_account(BURN))?.balance,
        testnet_participants: participants,
        testnet_payouts: payouts,
        testnet_vesting_locked: vesting_locked,
        loyalty_bonuses: bonuses,
        loyalty_locked: bonus_locked,
        account_balances,
        round_pool: totals.round_pool,
        sponsorship_pool: balance(SPONSORSHIP_POOL)?,
    })
}
