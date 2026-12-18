//! Training tasks of the launch tables that have a simulator task (ADR 0130): one early-warning problem per table.
//!
//! For each table the run is simulated to the middle of its window, the **running extreme statistic** of the run so far is read, and the run
//! is finished. The label is "the final statistic reaches this table's event level". The features are that running statistic as a ratio of
//! the event level, its square, and a constant (all Q16 integers).
//!
//! What this is, and what it is not:
//! - The event level of each table is a **public constant of this file**, chosen once from a private measurement so that about one run in
//!   ten reaches it ([`LEVELS`], measured by `examples/ai_levels.rs`). It is not the calibration curve and not a rarity threshold: those stay
//!   private (spec §7.2, §17.1). Writing the level here discloses roughly the 90th percentile of the statistic of that table, which is the
//!   disclosure of any public training level (an AI table is treated as disclosed to the miners who train it).
//! - Whether a table's state at mid-window carries any information about its final extreme is a **measured property of the table**
//!   (an internal working paper: none on four of the five tables screened). The training runs on every table
//!   anyway; the validation gate keeps the public model of a table where it is when the updates do not improve it, and
//!   an internal working paper reports, table by table, whether the trained model beats the one-feature rule.
//! - Nothing here changes a simulator, a golden vector or a calibration.

use crate::intnet::ONE;
use crate::task::TrainTask;

/// One run read at the middle of its window: the running statistic so far and the final statistic, in the table's own raw units.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Probe {
    /// The running extreme statistic at the middle of the window.
    pub running: i64,
    /// The final statistic of the run.
    pub fin: i64,
}

/// ATM-03: the lazy Markov chain of S (hours).
#[must_use]
pub fn probe_atm03(seed: &[u8; 32]) -> Option<Probe> {
    let mut c = table_atm_03_v1::Chain::new(seed);
    while c.hour() < table_atm_03_v1::HOURS / 2 {
        c.step().ok()?;
    }
    let running = c.running_s().raw();
    while !c.is_finished() {
        c.step().ok()?;
    }
    Some(Probe { running, fin: c.running_s().raw() })
}

/// ATM-04 (steps).
#[must_use]
pub fn probe_atm04(seed: &[u8; 32]) -> Option<Probe> {
    let mut st = table_atm_04_v1::State::new(seed, None);
    st.advance_to(table_atm_04_v1::STEPS / 2, None).ok()?;
    let running = st.running_s().raw();
    Some(Probe { running, fin: st.finish(None).ok()?.s })
}

/// SWX-01 (hours): the statistic is the deepest minimum so far, read as a positive depth.
#[must_use]
pub fn probe_swx01(seed: &[u8; 32]) -> Option<Probe> {
    let mut st = table_swx_01_v1::State::new(seed, None, table_swx_01_v1::SIGMA_V_RAW).ok()?;
    st.advance_to(table_swx_01_v1::HOURS / 2, None).ok()?;
    let running = st.running_min().raw().checked_neg()?;
    Some(Probe { running, fin: st.finish(None).ok()?.s })
}

/// PHY-12 v2 (bins).
#[must_use]
pub fn probe_phy12(seed: &[u8; 32]) -> Option<Probe> {
    let mut st = table_phy_12_v2::State::new(seed);
    st.advance_to(table_phy_12_v2::BINS / 2, None).ok()?;
    let running = st.largest_z().raw();
    Some(Probe { running, fin: st.finish(None).ok()?.s })
}

/// FIN-01 (days): the largest fall so far, read in the middle of the window that follows the spin-up.
#[must_use]
pub fn probe_fin01(seed: &[u8; 32]) -> Option<Probe> {
    let mut st = table_fin_01_v1::State::new(seed);
    st.advance_to(table_fin_01_v1::SPIN_UP + table_fin_01_v1::WINDOW / 2, None).ok()?;
    let running = st.largest_fall().raw();
    Some(Probe { running, fin: st.finish(None).ok()?.s })
}

/// Features of a probe against an event level, Q16: the running statistic over the level (0 to 8), its square (0 to 8), and a constant.
#[must_use]
pub fn level_features(running: i64, level: i64) -> Vec<i32> {
    let eight = 8 * i128::from(ONE);
    let ratio = (i128::from(running.max(0)) * i128::from(ONE) / i128::from(level.max(1))).clamp(0, eight);
    let square = (ratio * ratio / i128::from(ONE)).clamp(0, eight);
    vec![i32::try_from(ratio).unwrap_or(0), i32::try_from(square).unwrap_or(0), i32::try_from(ONE).unwrap_or(65_536)]
}

/// Features per level task.
pub const LEVEL_DIM: usize = 3;

/// The event levels, raw units of each table's statistic: `(table id, level)`. Chosen from the private measurement of 2026-12-07
/// (`examples/ai_levels.rs`), about one run in ten at or above; see the module doc for what writing them here discloses.
pub const LEVELS: [(u32, i64); 5] = [
    (1_003, 640_000_000_000),
    (1_004, 290_000_000_000),
    (9_001, 2_300_000_000_000),
    (23_012, 16_000_000_000),
    (15_001, 19_000_000_000),
];

/// The event level of `table_id`, if it is one of the level tasks.
#[must_use]
pub fn level_of(table_id: u32) -> Option<i64> {
    LEVELS.iter().find(|(id, _)| *id == table_id).map(|(_, l)| *l)
}

/// The probe of `table_id`.
#[must_use]
pub fn probe_for(table_id: u32, seed: &[u8; 32]) -> Option<Probe> {
    match table_id {
        1_003 => probe_atm03(seed),
        1_004 => probe_atm04(seed),
        9_001 => probe_swx01(seed),
        23_012 => probe_phy12(seed),
        15_001 => probe_fin01(seed),
        _ => None,
    }
}

/// The example of the run of `seed` for a level task table: the features at mid-window and whether the run reaches the event level.
#[must_use]
pub fn level_example(table_id: u32, seed: &[u8; 32]) -> Option<(Vec<i32>, bool)> {
    let level = level_of(table_id)?;
    let p = probe_for(table_id, seed)?;
    Some((level_features(p.running, level), p.fin >= level))
}

macro_rules! level_task {
    ($name:ident, $id:expr) => {
        /// The learning task of one table (see the module documentation).
        #[derive(Debug, Clone, Copy, Default)]
        pub struct $name;
        impl TrainTask for $name {
            const TABLE_ID: u32 = $id;
            const DIM: usize = LEVEL_DIM;
            fn example(seed: &[u8; 32]) -> Option<(Vec<i32>, bool)> {
                level_example($id, seed)
            }
        }
    };
}

level_task!(Atm03Task, 1_003);
level_task!(Atm04Task, 1_004);
level_task!(Swx01Task, 9_001);
level_task!(Phy12Task, 23_012);
level_task!(Fin01Task, 15_001);

/// Runs in one training unit of a level task table: sized so that a unit costs about two seconds of one CPU core (measured 2026-12-07 with
/// `examples/ai_levels.rs`: 83, 161, 3,798, 2,601 and 3,167 runs a second per thread for ATM-03, ATM-04, SWX-01, PHY-12 and
/// FIN-01), at most 256.
#[must_use]
pub fn unit_runs(table_id: u32) -> u32 {
    match table_id {
        1_003 => 160,
        _ => 256,
    }
}
