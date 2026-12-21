//! Typed accessors over an [`Overlay`] (B.6).

use borsh::BorshDeserialize;

use swanomaly_consensus::draw::Candidate;
use swanomaly_consensus::emission::{founder_reserved, immature, locked, loyalty_locked, loyalty_period};
use swanomaly_primitives::Address;
use swanomaly_primitives::address::protocol_accounts::{DEV_FUND, DEV_FUND_VESTING};
use swanomaly_primitives::hash::Hash;
use swanomaly_primitives::params::REWARD_MATURITY_BLOCKS;
use swanomaly_primitives::state::{
    Account, ChainTotals, DatasetRecord, DifficultyAnchor, FounderPayoutRecord, FounderVesting, HeldoutRecord,
    Maturing, MaturingCredit, ModelRecord, ScheduledChange, Sponsorship, StateKind, TABLE_ACTIVE, TableState,
    TestnetParticipant, TokenomicsParams, TrainingParams,
};

use crate::error::StateError;
use crate::store::{Overlay, StateKey};

impl Overlay<'_> {
    /// Account (default when absent).
    pub fn account(&self, address: &Address) -> Result<Account, StateError> {
        Ok(self.get(&StateKey::account(address))?.unwrap_or_default())
    }

    /// Stores an account; a default account is deleted so the root stays canonical.
    pub fn set_account(&mut self, address: &Address, account: &Account) -> Result<(), StateError> {
        if *account == Account::default() {
            self.delete(StateKey::account(address));
            Ok(())
        } else {
            self.put(StateKey::account(address), account)
        }
    }

    /// Adds cygnets to an account.
    pub fn credit(&mut self, address: &Address, amount: u64) -> Result<(), StateError> {
        if amount == 0 {
            return Ok(());
        }
        let mut a = self.account(address)?;
        // Total supply is at most 2 × 10^15 cygnets, far below u64::MAX.
        a.balance = a.balance.checked_add(amount).ok_or(StateError::Corrupt)?;
        self.set_account(address, &a)
    }

    /// Rewards of an address waiting for maturity (empty when absent).
    pub fn maturing(&self, address: &Address) -> Result<Maturing, StateError> {
        Ok(self.get(&StateKey::maturing(address))?.unwrap_or_default())
    }

    /// Credits an amount that matures after `REWARD_MATURITY_BLOCKS` (ADR 0087): the whole amount
    /// joins the balance and a credit at `height`; credits already mature at `height` are dropped
    /// first, so an address holds at most 720 credits.
    pub fn credit_maturing(&mut self, address: &Address, amount: u64, height: u64) -> Result<(), StateError> {
        if amount == 0 {
            return Ok(());
        }
        self.credit(address, amount)?;
        let mut m = self.maturing(address)?;
        m.credits.retain(|c| c.height.saturating_add(REWARD_MATURITY_BLOCKS) > height);
        match m.credits.last_mut() {
            Some(c) if c.height == height => c.amount = c.amount.checked_add(amount).ok_or(StateError::Corrupt)?,
            _ => m.credits.push(MaturingCredit { height, amount }),
        }
        self.put(StateKey::maturing(address), &m)
    }

    /// Credits a block reward or share payout (brief B.1): it matures after 720 blocks, and during
    /// the first 64,800 blocks it marks the loyalty period of a testnet participant (brief F.5).
    pub fn credit_reward(&mut self, address: &Address, amount: u64, height: u64) -> Result<(), StateError> {
        if amount == 0 {
            return Ok(());
        }
        self.credit_maturing(address, amount, height)?;
        if let Some(period) = loyalty_period(height)
            && let Some(mut p) = self.testnet_participant(address)?
        {
            let bit = 1u16.checked_shl(period).ok_or(StateError::Corrupt)?;
            if p.periods & bit == 0 {
                p.periods |= bit;
                self.put(StateKey::testnet_participant(address), &p)?;
            }
        }
        Ok(())
    }

    /// A testnet-program participant.
    pub fn testnet_participant(&self, address: &Address) -> Result<Option<TestnetParticipant>, StateError> {
        self.get(&StateKey::testnet_participant(address))
    }

    /// Tokenomics genesis parameters.
    pub fn tokenomics(&self) -> Result<TokenomicsParams, StateError> {
        self.get(&StateKey::tokenomics())?.ok_or(StateError::Corrupt)
    }

    /// The founder's payout address, when the genesis carries one (ADR 0164).
    pub fn founder_payout(&self) -> Result<Option<Address>, StateError> {
        Ok(self.get::<FounderPayoutRecord>(&StateKey::founder_payout())?.map(|r| r.address))
    }

    /// The account that receives the Development Fund credits of a block (ADR 0164): the founder's payout address when the genesis has
    /// one, else the protocol account `DEV_FUND`.
    pub fn fund_account(&self) -> Result<Address, StateError> {
        Ok(self.founder_payout()?.unwrap_or_else(|| Address::protocol_account(DEV_FUND)))
    }

    /// The founder's rolling vesting (default before block 1).
    pub fn founder_vesting(&self) -> Result<FounderVesting, StateError> {
        Ok(self.get(&StateKey::founder_vesting())?.unwrap_or_default())
    }

    /// What `address` may spend in block `height` (ADR 0087): balance minus testnet vesting, the
    /// locked part of a loyalty bonus, immature rewards and, for `DEV_FUND_VESTING` outside a
    /// `SponsorTable` transaction (`sponsor` false), the founder coins still vesting.
    pub fn spendable(
        &self,
        address: &Address,
        account: &Account,
        height: u64,
        sponsor: bool,
    ) -> Result<u64, StateError> {
        let mut held = u128::from(account.vesting.as_ref().map_or(0, |v| locked(v, height)));
        held += u128::from(immature(&self.maturing(address)?, height));
        if let Some(p) = self.testnet_participant(address)? {
            held += u128::from(loyalty_locked(p.bonus, height));
        }
        if *address == Address::protocol_account(DEV_FUND_VESTING) && !sponsor {
            held += u128::from(founder_reserved(&self.founder_vesting()?, &self.tokenomics()?));
        }
        Ok(u64::try_from(u128::from(account.balance).saturating_sub(held)).unwrap_or(0))
    }

    /// Removes cygnets from an account (protocol pools only; never below zero).
    pub fn debit(&mut self, address: &Address, amount: u64) -> Result<(), StateError> {
        if amount == 0 {
            return Ok(());
        }
        let mut a = self.account(address)?;
        a.balance = a.balance.checked_sub(amount).ok_or(StateError::Corrupt)?;
        self.set_account(address, &a)
    }

    /// A table.
    pub fn table(&self, table_id: u32) -> Result<Option<TableState>, StateError> {
        self.get(&StateKey::table(table_id))
    }

    /// Stores a table.
    pub fn set_table(&mut self, table: &TableState) -> Result<(), StateError> {
        self.put(StateKey::table(table.entry.table_id), table)
    }

    /// Every table, sorted by `table_id`.
    pub fn tables(&self) -> Result<Vec<TableState>, StateError> {
        let mut out = self
            .entries_of_kind(StateKind::Table)
            .iter()
            .map(|(_, v)| TableState::try_from_slice(v).map_err(|_| StateError::Corrupt))
            .collect::<Result<Vec<_>, _>>()?;
        out.sort_by_key(|t| t.entry.table_id);
        Ok(out)
    }

    /// The registry snapshot used by the draw: Active tables with their effective weight
    /// `base_weight + sponsored_weight`, sorted by `table_id` (§6.5 step 1).
    pub fn draw_candidates(&self) -> Result<Vec<Candidate>, StateError> {
        Ok(self
            .tables()?
            .iter()
            .filter(|t| t.status == TABLE_ACTIVE)
            .map(|t| Candidate {
                table_id: t.entry.table_id,
                weight: u64::from(t.entry.base_weight).saturating_add(t.sponsored_weight),
            })
            .collect())
    }

    /// Every running sponsorship campaign.
    pub fn sponsorships(&self) -> Result<Vec<Sponsorship>, StateError> {
        self.entries_of_kind(StateKind::Sponsorship)
            .iter()
            .map(|(_, v)| borsh::from_slice::<Sponsorship>(v).map_err(|_| StateError::Corrupt))
            .collect()
    }

    /// A sponsorship.
    pub fn sponsorship(&self, id: &Hash) -> Result<Option<Sponsorship>, StateError> {
        self.get(&StateKey::sponsorship(id))
    }

    /// The ASERT anchor.
    pub fn difficulty_anchor(&self) -> Result<DifficultyAnchor, StateError> {
        self.get(&StateKey::difficulty_anchor())?.ok_or(StateError::Corrupt)
    }

    /// Chain totals.
    pub fn chain_totals(&self) -> Result<ChainTotals, StateError> {
        Ok(self.get(&StateKey::chain_totals())?.unwrap_or_default())
    }

    /// Stores chain totals.
    pub fn set_chain_totals(&mut self, totals: &ChainTotals) -> Result<(), StateError> {
        self.put(StateKey::chain_totals(), totals)
    }

    /// Changes scheduled for an activation height.
    pub fn schedule(&self, height: u64) -> Result<Vec<ScheduledChange>, StateError> {
        Ok(self.get(&StateKey::schedule(height))?.unwrap_or_default())
    }

    /// Appends a change to the schedule of an activation height.
    pub fn push_schedule(&mut self, height: u64, change: ScheduledChange) -> Result<(), StateError> {
        let mut list = self.schedule(height)?;
        list.push(change);
        self.put(StateKey::schedule(height), &list)
    }
}

impl Overlay<'_> {
    /// The training switches (absent when the genesis registers no model).
    pub fn training_params(&self) -> Result<Option<TrainingParams>, StateError> {
        self.get(&StateKey::training_params())
    }

    /// The model of a table, if it has one.
    pub fn model(&self, table_id: u32) -> Result<Option<ModelRecord>, StateError> {
        self.get(&StateKey::model(table_id))
    }

    /// The dataset hash bound to a table's real-data model by the genesis, if it has one (ADR 0149 part C).
    pub fn dataset(&self, table_id: u32) -> Result<Option<DatasetRecord>, StateError> {
        self.get(&StateKey::dataset(table_id))
    }

    /// The held-out window record of a table, if it has one.
    pub fn heldout(&self, table_id: u32) -> Result<Option<HeldoutRecord>, StateError> {
        self.get(&StateKey::heldout(table_id))
    }

    /// The table ids that have a model, in order.
    pub fn model_tables(&self) -> Result<Vec<u32>, StateError> {
        self.entries_of_kind(StateKind::Model)
            .iter()
            .map(|(k, _)| Ok(u32::from_le_bytes(k.id.as_slice().try_into().map_err(|_| StateError::Corrupt)?)))
            .collect()
    }
}
