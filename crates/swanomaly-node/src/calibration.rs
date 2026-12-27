//! The calibration commitment of a table version (ADR 0019): `H("swanomaly/v1/calibration", borsh(curve))` of the public calibration curve
//! compiled into this build. It is the value a genesis records in the table's registry entry, so a node can check that the curve it replays
//! with is the one the chain committed to. A table whose curve is not calibrated has none.

use swanomaly_primitives::hash::Hash;
use swanomaly_tsf::{CalibrationCurve, Simulator};

macro_rules! curves {
    ($(($krate:ident, $sim:ident)),+ $(,)?) => {
        /// The commitment of the compiled calibration curve of a table version, if the build has one and it is calibrated.
        #[must_use]
        pub fn reference_commitment(table_id: u32, version: u32) -> Option<Hash> {
            $(
                {
                    use $krate::{CHECKPOINTS, calibration as c, $sim};
                    if (table_id, version) == (<$sim as Simulator<CHECKPOINTS>>::TABLE_ID, <$sim as Simulator<CHECKPOINTS>>::VERSION) {
                        if !c::CALIBRATED {
                            return None;
                        }
                        let curve = CalibrationCurve { cal_min: c::CURVE_MIN, cal_max: c::CURVE_MAX, thresholds: c::CURVE.to_vec() };
                        return curve.commitment().ok();
                    }
                }
            )+
            None
        }

        /// The last rarity level (bit units) of the compiled calibration curve of a table version, if the build has one and it is
        /// calibrated. A registry ceiling above it asks miners for a rarity no engine can answer (ADR 0150 point 4).
        #[must_use]
        pub fn reference_curve_max(table_id: u32, version: u32) -> Option<i64> {
            $(
                {
                    use $krate::{CHECKPOINTS, calibration as c, $sim};
                    if (table_id, version) == (<$sim as Simulator<CHECKPOINTS>>::TABLE_ID, <$sim as Simulator<CHECKPOINTS>>::VERSION) {
                        return c::CALIBRATED.then_some(c::CURVE_MAX);
                    }
                }
            )+
            None
        }
    };
}

/// ADR 0167 (options A and B): what is wrong between one registry entry and this build, in plain words, or `None` when the entry commits to the
/// curve this build replays with. A build with another curve for the same table version, or with none, would replay differently from the other nodes
/// and ban honest peers: this is how it is caught before the first block. The commitment covers the curve only, not the simulator code.
#[must_use]
pub fn entry_problem(table_id: u32, version: u32, code: &str, committed: &Hash) -> Option<String> {
    match reference_commitment(table_id, version) {
        None => Some(format!("table {code} v{version}: this build has no calibrated curve for it")),
        Some(own) if own != *committed => Some(format!(
            "table {code} v{version}: the registry commits to curve {} but this build's curve is {}",
            hex::encode(committed),
            hex::encode(own)
        )),
        Some(_) => None,
    }
}

/// The problems of every Active table of a registry against this build. A table with a base weight of 0 is left out (ADR 0127, ADR
/// 0172): it is never drawn, so nothing is ever replayed for it.
#[must_use]
pub fn registry_problems(tables: &[swanomaly_primitives::state::TableState]) -> Vec<String> {
    tables
        .iter()
        .filter(|t| t.status == swanomaly_primitives::state::TABLE_ACTIVE && t.entry.base_weight > 0)
        .filter_map(|t| {
            let code = String::from_utf8_lossy(&t.entry.code).trim_end_matches('\0').to_string();
            entry_problem(t.entry.table_id, t.entry.version, &code, &t.entry.calibration_commitment)
        })
        .collect()
}

// The same tables as `replay::ReferenceReplay`; the test below fails if one has a replay engine and no commitment.
curves!(
    (table_atm_11_v1, Atm11),
    (table_atm_03_v1, Atm03),
    (table_atm_03_v2, Atm03),
    (table_atm_04_v1, Atm04),
    (table_swx_01_v1, Swx01),
    (table_swx_01_v2, Swx01),
    (table_spa_06_v1, Spa06),
    (table_swx_04_v1, Swx04),
    (table_fin_01_v1, Fin01),
    (table_fin_01_v2, Fin01),
    (table_phy_12_v1, Phy12),
    (table_phy_12_v2, Phy12),
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_reference_table_has_a_distinct_commitment() {
        let mut seen = std::collections::BTreeSet::new();
        for (id, v) in [
            (1011, 1),
            (1003, 1),
            (1003, 2),
            (1004, 1),
            (9001, 1),
            (9001, 2),
            (8006, 1),
            (9004, 1),
            (15001, 1),
            (15001, 2),
            (23012, 1),
            (23012, 2),
        ] {
            let c = reference_commitment(id, v).unwrap_or_else(|| panic!("table {id} v{v} has no commitment"));
            assert!(seen.insert(c), "table {id} v{v} shares a commitment");
        }
        assert!(reference_commitment(1, 1).is_none());
    }

    /// ADR 0157 and ADR 0166: a node must be able to replay, and to check the calibration of, each of the seven tables of the mainnet launch set.
    #[test]
    fn the_seven_mainnet_launch_tables_have_a_commitment_and_a_curve_end() {
        for (id, v) in [(1003, 2), (1004, 1), (9001, 2), (8006, 1), (9004, 1), (15001, 2), (23012, 2)] {
            assert!(reference_commitment(id, v).is_some(), "table {id} v{v}: no commitment");
            assert!(reference_curve_max(id, v).is_some_and(|end| end > 0), "table {id} v{v}: no curve end");
        }
    }

    #[test]
    fn every_calibrated_table_has_a_curve_end_and_an_unknown_one_has_none() {
        for (id, v) in [(1011, 1), (9001, 1), (15001, 1), (23012, 2)] {
            let end = reference_curve_max(id, v).unwrap_or_else(|| panic!("table {id} v{v} has no curve end"));
            assert!(end > 0, "table {id} v{v}: the curve end is {end}");
        }
        assert!(reference_curve_max(1, 1).is_none());
    }
}
