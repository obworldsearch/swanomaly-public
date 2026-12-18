//! Table Registry entry rules (§6.16, §9.10, §9.11, B.4, ADR 0010).

use swanomaly_primitives::catalog::rankable_cal_max;
use swanomaly_primitives::family::{CostClass, TableCode};
use swanomaly_primitives::params::{CAL_STEP, WORK_OFFSET_MAX};
use swanomaly_primitives::transaction::{PUBLIC_NAME_MAX, TableEntry};

use crate::error::ConsensusError;

/// Checks the structural rules of a `TableEntry` carried by `RegistryUpdate` Add or Upgrade.
/// Governance rules (activation delay, SRB record, safety class P) are checked by the registry
/// tooling and the state transition, not here.
pub fn validate_entry(entry: &TableEntry) -> Result<(), ConsensusError> {
    let code_str = core::str::from_utf8(&entry.code).map_err(|_| ConsensusError::InvalidTableEntry)?;
    let code = TableCode::parse(code_str).map_err(|_| ConsensusError::InvalidTableEntry)?;
    let ok = code.table_id() == entry.table_id
        && code.family.code_bytes() == entry.family
        && entry.version >= 1
        && !entry.public_name.is_empty()
        && entry.public_name.len() <= PUBLIC_NAME_MAX
        && CostClass::from_u8(entry.cost_class).is_some()
        // A base weight of 0 is a training-only table (ADR 0127): registered, never drawn for the lottery.
        && entry.alpha_q16 > 0
        && entry.alpha_q16 <= 1 << 16
        && entry.cal_min >= 0
        && entry.cal_min < entry.cal_max
        && entry.cal_min % CAL_STEP == 0
        && entry.cal_max % CAL_STEP == 0
        && entry.work_offset % CAL_STEP == 0
        && entry.work_offset.abs() <= WORK_OFFSET_MAX
        // A capped table version is never asked for more than its calibration can rank (ADR 0103).
        && rankable_cal_max(entry.table_id, entry.version).is_none_or(|cap| entry.cal_max <= cap);
    if ok { Ok(()) } else { Err(ConsensusError::InvalidTableEntry) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use swanomaly_primitives::catalog::CATALOG;
    use swanomaly_primitives::params::BIT_UNIT;

    fn entry() -> TableEntry {
        CATALOG[10].genesis_entry(8 * BIT_UNIT, 40 * BIT_UNIT).unwrap()
    }

    #[test]
    fn every_catalog_genesis_entry_is_valid() {
        for row in &CATALOG {
            validate_entry(&row.genesis_entry(8 * BIT_UNIT, 40 * BIT_UNIT).unwrap()).unwrap();
        }
    }

    #[test]
    fn a_training_only_entry_with_weight_zero_is_valid() {
        let mut e = entry();
        e.base_weight = 0;
        validate_entry(&e).unwrap();
    }

    #[test]
    fn broken_entries_are_rejected() {
        let cases: [fn(&mut TableEntry); 8] = [
            |e| e.work_offset = 4_097,
            |e| e.work_offset = WORK_OFFSET_MAX + CAL_STEP,
            |e| e.table_id = 1012,
            |e| e.family = *b"CLI",
            |e| e.cal_min = 8 * BIT_UNIT + 1,
            |e| e.cal_max = e.cal_min,
            |e| e.public_name = "x".repeat(49),
            |e| e.alpha_q16 = 0,
        ];
        for (i, mutate) in cases.iter().enumerate() {
            let mut e = entry();
            mutate(&mut e);
            assert_eq!(validate_entry(&e), Err(ConsensusError::InvalidTableEntry), "case {i}");
        }
    }

    #[test]
    fn a_capped_table_version_cannot_be_registered_above_its_cap() {
        let row = CATALOG.iter().find(|r| r.code == "TRN-06").unwrap();
        let mut e = row.genesis_entry(8 * BIT_UNIT, 40 * BIT_UNIT).unwrap();
        assert_eq!(e.cal_max, 16 * BIT_UNIT);
        validate_entry(&e).unwrap();
        e.cal_max = 16 * BIT_UNIT + CAL_STEP;
        assert_eq!(validate_entry(&e), Err(ConsensusError::InvalidTableEntry));
        e.cal_max = 15 * BIT_UNIT;
        validate_entry(&e).unwrap();
        // A new version brings its own calibration and is not held to the v1 cap.
        e.version = 2;
        e.cal_max = 40 * BIT_UNIT;
        validate_entry(&e).unwrap();
    }

}
