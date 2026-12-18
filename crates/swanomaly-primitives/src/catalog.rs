//! The public table catalog of §10 plus HYD-11 (founder request, 2026-11-24): 228 public-safe (class P) tables in 29 families. A genesis registers, and activates, only the launch set
//! (ADR 0112 §3, ADR 0131); the other rows enter later through the registry. Only public fields live here (§7.2): code, public name, family, cost
//! class, build batch and the committee-only marker. Models, S, descriptors and calibration are
//! private and live in the restricted `tables/` repository.

use crate::family::{CostClass, Family, TableCode};
use crate::params::{ALPHA_DEFAULT_Q16, BIT_UNIT};
use crate::transaction::TableEntry;

/// One public catalog row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CatalogRow {
    /// Code such as `ATM-01`.
    pub code: &'static str,
    /// Short, generic public name (≤ 48 bytes).
    pub name: &'static str,
    /// Cost class.
    pub class: CostClass,
    /// Build batch 1, 2 or 3 (§24.1).
    pub batch: u8,
    /// Committee-only table ("CA" in §10).
    pub ca_only: bool,
}

const fn r(code: &'static str, name: &'static str, class: CostClass, batch: u8) -> CatalogRow {
    CatalogRow { code, name, class, batch, ca_only: false }
}

const fn ca(code: &'static str, name: &'static str, class: CostClass, batch: u8) -> CatalogRow {
    CatalogRow { code, name, class, batch, ca_only: true }
}

use CostClass::{L, M, S};

/// Genesis weight multiplier of a family in percent (§9.11, ADR 0017). With class defaults the
/// three smallest families fall under 2% of total base weight; these minimal multipliers lift
/// them to 2.05% (CYB), 2.05% (CHE) and 2.10% (ALF) of the genesis total of 21,622 (228 tables), and leave
/// every other table at its class default.
#[must_use]
pub const fn genesis_family_percent(family: Family) -> u32 {
    match family {
        Family::Cyb => 150,
        Family::Che => 125,
        Family::Alf => 110,
        _ => 100,
    }
}

/// The 228 tables in specification order (§10, HYD-11 and PHY-12).
pub const CATALOG: [CatalogRow; 228] = [
    // ATM — Atmosphere and weather
    r("ATM-01", "Mid-latitude heatwave", M, 1),
    r("ATM-02", "Cold wave", M, 2),
    r("ATM-03", "Extreme rainfall", S, 1),
    r("ATM-04", "Tropical cyclone intensity", M, 1),
    r("ATM-05", "Cyclone track and landfall", S, 2),
    r("ATM-06", "Extratropical windstorm", M, 2),
    r("ATM-07", "Derecho", M, 3),
    r("ATM-08", "Atmospheric river", S, 2),
    r("ATM-09", "Persistent blocking", M, 2),
    r("ATM-10", "Compound heat-drought", S, 1),
    r("ATM-11", "Lorenz-96 extremes (reference)", S, 1),
    r("ATM-12", "Hailstorm", S, 3),
    r("ATM-13", "Dust storm", S, 3),
    // CLI — Climate system and tipping points
    r("CLI-01", "Atlantic overturning collapse (box)", S, 1),
    ca("CLI-02", "Atlantic overturning collapse (intermediate)", L, 3),
    r("CLI-03", "Amazon dieback", S, 2),
    r("CLI-04", "Ice-sheet tipping", S, 2),
    r("CLI-05", "Monsoon failure", S, 2),
    r("CLI-06", "Permafrost runaway", S, 3),
    r("CLI-07", "Cascading tipping", S, 2),
    r("CLI-08", "Extreme El Niño", S, 1),
    r("CLI-09", "Sudden stratospheric warming", S, 3),
    r("CLI-10", "Abrupt sea-ice loss", S, 2),
    // HYD — Hydrology and water
    r("HYD-01", "River flood", S, 1),
    r("HYD-02", "Flash flood", S, 2),
    r("HYD-03", "Multi-year drought", S, 1),
    r("HYD-04", "Aquifer collapse", S, 3),
    r("HYD-05", "Urban pluvial flood", M, 2),
    r("HYD-06", "Generic dam break", S, 2),
    r("HYD-07", "Rain-on-snow flood", S, 3),
    r("HYD-08", "Glacial lake outburst", S, 3),
    r("HYD-09", "Water network failure", S, 2),
    r("HYD-10", "Compound coastal–river flood", S, 2),
    // Founder request of 2026-11-24 (TDD an internal working paper): class and batch provisional until its manifest measurement.
    r("HYD-11", "Synchronised lake blooms", S, 3),
    // OCE — Ocean and coasts
    r("OCE-01", "Rogue waves", S, 1),
    r("OCE-02", "Storm surge", M, 2),
    r("OCE-03", "Marine heatwave", S, 1),
    r("OCE-04", "Tsunami run-up", M, 2),
    r("OCE-05", "Extreme coastal erosion", S, 3),
    r("OCE-06", "Harmful algal bloom", S, 3),
    r("OCE-07", "Deoxygenation event", S, 3),
    r("OCE-08", "Total water level extreme", S, 2),
    // CRY — Cryosphere
    r("CRY-01", "Ice-shelf collapse", S, 2),
    r("CRY-02", "Avalanche", S, 2),
    r("CRY-03", "Glacier surge", S, 3),
    r("CRY-04", "Sea-ice breakup", M, 3),
    r("CRY-05", "Thaw slump", S, 3),
    // GEO — Solid Earth and geohazards
    r("GEO-01", "Earthquake", S, 1),
    r("GEO-02", "Aftershock storm", S, 1),
    r("GEO-03", "Multi-fault rupture", M, 2),
    r("GEO-04", "Landslide", S, 2),
    r("GEO-05", "Volcanic eruption", S, 2),
    r("GEO-06", "Lahar", S, 3),
    r("GEO-07", "Sinkhole collapse", S, 3),
    r("GEO-08", "Induced seismicity", S, 3),
    r("GEO-09", "Liquefaction", S, 3),
    r("GEO-10", "Geomagnetic excursion", S, 3),
    // FIR — Wildfire
    r("FIR-01", "Wildfire spread", S, 1),
    r("FIR-02", "Fire-weather extreme", S, 2),
    r("FIR-03", "Pyrocumulonimbus", M, 3),
    r("FIR-04", "Wildland–urban interface", S, 2),
    r("FIR-05", "Peat fire", M, 3),
    r("FIR-06", "Long-range spotting", S, 3),
    // SPA — Space and astronomy
    r("SPA-01", "Asteroid impact", M, 1),
    r("SPA-02", "Debris cascade", M, 2),
    r("SPA-03", "Conjunction storm", S, 2),
    r("SPA-04", "Meteor outburst", S, 3),
    r("SPA-05", "Planetary instability", M, 3),
    r("SPA-06", "Superflare", S, 2),
    r("SPA-07", "Re-entry debris footprint", S, 3),
    // SWX — Space weather
    r("SWX-01", "Geomagnetic superstorm", S, 1),
    r("SWX-02", "Grid geomagnetic currents", S, 2),
    r("SWX-03", "Radiation storm", S, 2),
    r("SWX-04", "Ionospheric blackout", S, 3),
    r("SWX-05", "Thermospheric drag storm", S, 3),
    // ENE — Energy systems
    r("ENE-01", "Cascading blackout", S, 1),
    r("ENE-02", "Frequency collapse", S, 1),
    r("ENE-03", "Renewable drought", S, 1),
    r("ENE-04", "Gas network shortfall", S, 2),
    r("ENE-05", "Heat-driven supply crisis", S, 2),
    r("ENE-06", "Battery storage fire cascade", S, 2),
    r("ENE-07", "Power price spike", S, 2),
    r("ENE-08", "Wind turbine extreme load", S, 3),
    r("ENE-09", "Generic reactor transient", S, 3),
    r("ENE-10", "Spent-fuel pool heat-up", S, 3),
    // INF — Infrastructure and structures
    r("INF-01", "Bridge overload", S, 2),
    r("INF-02", "Seismic building collapse", S, 1),
    r("INF-03", "Progressive collapse", S, 2),
    r("INF-04", "Tall-structure wind failure", S, 3),
    r("INF-05", "Tunnel collapse", S, 3),
    r("INF-06", "Water hammer rupture", S, 2),
    r("INF-07", "Levee breach", S, 2),
    r("INF-08", "Interdependent city cascade", M, 2),
    r("INF-09", "Port disruption", S, 3),
    // TRN — Transport and mobility
    r("TRN-01", "Autonomous-vehicle crash", M, 1),
    r("TRN-02", "Traffic gridlock", S, 1),
    r("TRN-03", "Air-traffic delay cascade", S, 2),
    r("TRN-04", "Aircraft failure chain", S, 2),
    r("TRN-05", "Rail derailment", S, 3),
    r("TRN-06", "Ship parametric roll", S, 2),
    r("TRN-07", "Rail network delay cascade", S, 2),
    r("TRN-08", "Drone swarm collision", S, 3),
    r("TRN-09", "Evacuation gridlock", S, 2),
    r("TRN-10", "EV charging overload", S, 3),
    // TEL — Telecom and internet (synthetic networks)
    r("TEL-01", "Routing cascade", S, 2),
    r("TEL-02", "Data-centre thermal cascade", S, 2),
    r("TEL-03", "Submarine cable cuts", S, 3),
    r("TEL-04", "Mobile network overload", S, 3),
    r("TEL-05", "Constellation outage", S, 3),
    r("TEL-06", "Cloud dependency cascade", S, 2),
    // CYB — Cyber resilience (abstract models only)
    r("CYB-01", "Malware epidemic", S, 2),
    r("CYB-02", "Supply-chain compromise spread", S, 3),
    r("CYB-03", "Traffic flood cascade", S, 3),
    // FIN — Finance and economy
    r("FIN-01", "Market crash", S, 1),
    r("FIN-02", "Flash crash", M, 1),
    r("FIN-03", "Bank run", S, 2),
    r("FIN-04", "Interbank contagion", S, 1),
    r("FIN-05", "Sovereign debt spiral", S, 2),
    r("FIN-06", "Hyperinflation", S, 3),
    r("FIN-07", "Stablecoin depeg", S, 2),
    r("FIN-08", "Liquidation cascade", S, 2),
    ca("FIN-09", "Insurer insolvency cascade", L, 2),
    r("FIN-10", "Supply-shock recession", S, 2),
    r("FIN-11", "Commodity price spike", S, 3),
    r("FIN-12", "Pension funding crash", S, 3),
    // SOC — Society, crowds and services
    r("SOC-01", "Crowd crush", S, 1),
    r("SOC-02", "Stadium evacuation", M, 2),
    r("SOC-03", "Misinformation cascade", S, 2),
    r("SOC-04", "Panic buying", S, 2),
    r("SOC-05", "Emergency department overload", S, 2),
    r("SOC-06", "Outage social impact", S, 3),
    r("SOC-07", "Polarisation tipping", M, 3),
    // HEA — Public health (spread and capacity only)
    r("HEA-01", "Pandemic spread", S, 1),
    r("HEA-02", "Hospital capacity collapse", S, 1),
    r("HEA-03", "Resurgence with waning immunity", S, 2),
    r("HEA-04", "Vector-borne outbreak", S, 2),
    r("HEA-05", "Foodborne outbreak", S, 3),
    r("HEA-06", "Heat-health surge", S, 2),
    r("HEA-07", "Resistant infection spread in hospitals", S, 3),
    r("HEA-08", "Medicine shortage", S, 3),
    // BIO — Life sciences and ecology
    r("BIO-01", "Protein aggregation", M, 2),
    r("BIO-02", "Rare conformational transition", S, 2),
    r("BIO-03", "Extinction cascade", M, 1),
    r("BIO-04", "Mass coral bleaching", S, 2),
    r("BIO-05", "Pollinator collapse", S, 2),
    r("BIO-06", "Invasive species spread", S, 3),
    r("BIO-07", "Fishery collapse", S, 2),
    r("BIO-08", "Forest pest outbreak", S, 3),
    r("BIO-09", "Cardiac arrhythmia onset", M, 3),
    r("BIO-10", "Seizure-like synchrony", S, 3),
    r("BIO-11", "Gene-circuit switching", S, 3),
    // AGR — Agriculture and food
    r("AGR-01", "Multiple breadbasket failure", S, 1),
    r("AGR-02", "Crop disease epidemic", M, 2),
    r("AGR-03", "Locust outbreak", S, 2),
    r("AGR-04", "Livestock heat stress", S, 3),
    r("AGR-05", "Food price crisis", S, 2),
    r("AGR-06", "Extreme soil erosion", S, 3),
    r("AGR-07", "Irrigation failure", S, 3),
    // IND — Industrial and process safety (generic designs)
    r("IND-01", "Reactor thermal runaway", S, 2),
    r("IND-02", "Tank-farm domino effect", S, 3),
    r("IND-03", "Production line cascade", S, 3),
    r("IND-04", "Mine collapse", S, 3),
    r("IND-05", "Offshore platform extreme load", S, 3),
    r("IND-06", "Cooling loss", S, 3),
    // MAT — Materials and batteries
    r("MAT-01", "Battery pack runaway", S, 1),
    r("MAT-02", "Fatigue failure", S, 2),
    r("MAT-03", "Brittle fracture avalanche", S, 2),
    r("MAT-04", "Creep rupture", S, 3),
    r("MAT-05", "Corrosion pitting", S, 3),
    ca("MAT-06", "Lithium dendrite short", L, 2),
    r("MAT-07", "Superconducting magnet quench", S, 3),
    r("MAT-08", "Concrete degradation", S, 3),
    r("MAT-09", "Polycrystal failure", S, 3),
    // CHE — Chemistry (benign systems only)
    r("CHE-01", "Oscillating reaction extreme", S, 3),
    r("CHE-02", "Nucleation burst", S, 3),
    r("CHE-03", "Ozone smog episode", S, 2),
    r("CHE-04", "Crystal growth forms", M, 3),
    // PHY — Physics and complex systems
    r("PHY-01", "Metastable nucleation", S, 1),
    r("PHY-02", "Interface extremes", S, 2),
    r("PHY-03", "Turbulent burst", S, 1),
    r("PHY-04", "Sandpile avalanche", S, 1),
    r("PHY-05", "Plasma disruption", S, 3),
    r("PHY-06", "Synchronisation collapse", S, 2),
    r("PHY-07", "Multistable transitions", S, 2),
    r("PHY-08", "Percolation jump", S, 2),
    r("PHY-09", "Network cascade", S, 2),
    ca("PHY-10", "Convection plume", L, 3),
    r("PHY-11", "Three-body escape", S, 2),
    // Founder request 2026-12-02 (ADR 0120): the dimuon table of the launch set, fitted to public open data.
    r("PHY-12", "Dimuon bump search", S, 1),
    // MTH — Mathematics and records
    r("MTH-01", "Ramsey colourings", S, 2),
    r("MTH-02", "Cap sets", S, 2),
    r("MTH-03", "Packings", S, 3),
    r("MTH-04", "Golomb rulers", S, 3),
    r("MTH-05", "Sidon sets", S, 3),
    r("MTH-06", "Graph conjecture counterexamples", S, 1),
    r("MTH-07", "Combinatorial designs", S, 3),
    r("MTH-08", "Collatz-type records", S, 3),
    r("MTH-09", "Prime constellations", S, 3),
    r("MTH-10", "Random-matrix extremes", S, 2),
    // AIS — AI and autonomous-system safety
    r("AIS-01", "Reward-hacking discovery", S, 2),
    r("AIS-02", "Collusion emergence", M, 2),
    r("AIS-03", "Robot fall", S, 2),
    r("AIS-04", "Confident classifier failure", S, 2),
    r("AIS-05", "Geofence violation", S, 3),
    r("AIS-06", "Recommender runaway", S, 3),
    r("AIS-07", "Swarm emergent failure", S, 3),
    // INS — Insurance (synthetic portfolios)
    r("INS-01", "Multi-peril annual loss", S, 1),
    r("INS-02", "Clash year", S, 2),
    r("INS-03", "Cyber accumulation", S, 3),
    r("INS-04", "Pandemic business interruption", S, 3),
    r("INS-05", "Parametric basis risk", S, 3),
    // LOG — Logistics and supply chains
    r("LOG-01", "Supply-chain cascade", S, 1),
    r("LOG-02", "Chokepoint closure", S, 2),
    r("LOG-03", "Chip shortage", S, 2),
    r("LOG-04", "Bullwhip extreme", S, 2),
    r("LOG-05", "Cold-chain failure", S, 3),
    r("LOG-06", "Warehouse robot deadlock", S, 3),
    // URB — Urban systems
    r("URB-01", "Urban heat island extreme", S, 1),
    r("URB-02", "Drainage failure", S, 2),
    r("URB-03", "Emergency access failure", S, 2),
    r("URB-04", "District fire spread", S, 2),
    r("URB-05", "Water-main cascade", S, 3),
    r("URB-06", "Air pollution episode", S, 2),
    // ALF — Artificial life and emergence (novelty-first)
    r("ALF-01", "Lenia creatures", M, 2),
    r("ALF-02", "Rule-space exploration", S, 2),
    r("ALF-03", "Autocatalytic sets", S, 3),
    r("ALF-04", "Digital organisms", M, 3),
    r("ALF-05", "Particle life", S, 3),
];

/// Table versions whose calibration cannot rank events up to the usual range, with the highest
/// whole bit each may be asked for: above it the curve sits on a cap of S, repeats its levels or
/// is only extrapolated, so a rarer requested level would not be as rare as asked (their READMEs;
/// founder decisions of 2026-11-27, ADR 0103; IND-06 under ADR 0109; SPA-06 under ADR 0155, the bound of its tail fit being about 19.1 bits; SWX-04 under its TDD amendment A1, the ceiling of the other launch curves). Consensus refuses a registry entry above the cap
/// ([`rankable_cal_max`]); the difficulty above goes to the hash bits (§6.8). A later version, with
/// its own signed TDD and calibration, is not capped here.
pub const RANKABLE_CAL_MAX_BITS: [(&str, u32, i64); 7] = [
    ("GEO-10", 1, 17),
    ("TRN-06", 1, 16),
    ("IND-01", 1, 22),
    ("AGR-03", 1, 17),
    ("IND-06", 1, 16),
    ("SPA-06", 1, 18),
    ("SWX-04", 1, 20),
];

/// The rarity cap of a table version in bit units, if it has one.
#[must_use]
pub fn rankable_cal_max(table_id: u32, version: u32) -> Option<i64> {
    RANKABLE_CAL_MAX_BITS
        .iter()
        .find(|(code, v, _)| *v == version && TableCode::parse(code).is_ok_and(|c| c.table_id() == table_id))
        .map(|(_, _, bits)| bits * BIT_UNIT)
}

impl CatalogRow {
    /// Parsed code.
    pub fn table_code(&self) -> Result<TableCode, crate::PrimitivesError> {
        TableCode::parse(self.code)
    }

    /// Family of the row.
    pub fn family(&self) -> Result<Family, crate::PrimitivesError> {
        Ok(self.table_code()?.family)
    }

    /// Genesis base weight (§9.11, ADR 0017): the class default (S 100, M 60, L 25) times the
    /// family's genesis multiplier, which lifts the three families that would fall under the
    /// 2% band with default weights.
    pub fn genesis_base_weight(&self) -> Result<u32, crate::PrimitivesError> {
        Ok(self.class.default_base_weight() * genesis_family_percent(self.family()?) / 100)
    }

    /// Genesis registry entry with default parameters (§6.21, §9.11, B.4). Manifest, package
    /// and calibration hashes are filled by the genesis tooling once each table's package and
    /// calibration exist; until then they are zero and the table cannot pass genesis checks.
    pub fn genesis_entry(&self, cal_min: i64, cal_max: i64) -> Result<TableEntry, crate::PrimitivesError> {
        let code = self.table_code()?;
        Ok(TableEntry {
            table_id: code.table_id(),
            version: 1,
            code: code.code_bytes()?,
            public_name: alloc::string::String::from(self.name),
            family: code.family.code_bytes(),
            sigil: code.number,
            cost_class: self.class.to_u8(),
            base_weight: self.genesis_base_weight()?,
            alpha_q16: ALPHA_DEFAULT_Q16,
            cal_min,
            cal_max: rankable_cal_max(code.table_id(), 1).map_or(cal_max, |cap| cap.min(cal_max)),
            // Measured work offset (ADR 0118): set by the registry tooling from `swanomaly-conformance table <ID> cycles`.
            work_offset: 0,
            manifest_hash: [0; 32],
            package_hash: [0; 32],
            calibration_commitment: [0; 32],
            activation_height: 0,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transaction::PUBLIC_NAME_MAX;
    use alloc::collections::BTreeMap;
    use alloc::vec::Vec;

    #[test]
    fn counts_match_the_specification() {
        assert_eq!(CATALOG.len(), 228);
        let mut per_family: BTreeMap<Family, usize> = BTreeMap::new();
        for row in &CATALOG {
            *per_family.entry(row.family().unwrap()).or_default() += 1;
        }
        assert_eq!(per_family.len(), 29);
        let expected =
            [13, 10, 11, 8, 5, 10, 6, 7, 5, 10, 9, 10, 6, 3, 12, 7, 8, 11, 7, 6, 9, 4, 12, 10, 7, 5, 6, 6, 5];
        for (f, n) in Family::ALL.iter().zip(expected) {
            assert_eq!(per_family[f], n, "{f}");
        }
    }

    #[test]
    fn build_batches_match_section_24() {
        let count = |b: u8| CATALOG.iter().filter(|r| r.batch == b).count();
        assert_eq!((count(1), count(2), count(3)), (39, 97, 92));
        let mut batch1_families: Vec<Family> =
            CATALOG.iter().filter(|r| r.batch == 1).map(|r| r.family().unwrap()).collect();
        batch1_families.sort();
        batch1_families.dedup();
        assert_eq!(batch1_families.len(), 22);
    }

    #[test]
    fn codes_are_unique_sequential_and_ordered() {
        let mut prev_id = 0u32;
        let mut prev_family: Option<Family> = None;
        let mut expected_number = 1u16;
        for row in &CATALOG {
            let code = row.table_code().unwrap();
            if prev_family != Some(code.family) {
                expected_number = 1;
                prev_family = Some(code.family);
            }
            assert_eq!(code.number, expected_number, "{}", row.code);
            assert!(code.table_id() > prev_id, "{}", row.code);
            prev_id = code.table_id();
            expected_number += 1;
        }
    }

    #[test]
    fn public_names_are_short() {
        for row in &CATALOG {
            assert!(row.name.len() <= PUBLIC_NAME_MAX, "{} is {} bytes", row.code, row.name.len());
        }
    }

    #[test]
    fn class_l_tables_are_committee_only() {
        let l: Vec<&str> = CATALOG.iter().filter(|r| r.class == CostClass::L).map(|r| r.code).collect();
        assert_eq!(l, ["CLI-02", "FIN-09", "MAT-06", "PHY-10"]);
        assert!(CATALOG.iter().all(|r| r.ca_only == (r.class == CostClass::L)));
    }

    #[test]
    fn genesis_entries_encode_spec_examples() {
        let atm11 = CATALOG.iter().find(|r| r.code == "ATM-11").unwrap();
        let e = atm11.genesis_entry(8 * 65_536, 40 * 65_536).unwrap();
        assert_eq!(e.table_id, 1011);
        assert_eq!(&e.code, b"ATM-11");
        assert_eq!(e.base_weight, 100);
        assert_eq!(e.sigil, 11, "B.7 manifest example");
    }

    /// §9.11: each family should keep 2–8% of total base weight. With the default weights
    /// (S 100, M 60, L 25) three families fall below 2% of 21,340 (228 tables, ADR 0053; classes of ADR 0056): CYB (300), CHE (360) and ALF (420). The
    /// Table Council must reweight them at genesis (flagged in ADR 0010). This test records the
    /// measured shares so any change to the catalog or weights is reviewed.
    #[test]
    fn family_weight_band_with_default_weights() {
        let total: u64 = CATALOG.iter().map(|r| u64::from(r.class.default_base_weight())).sum();
        assert_eq!(total, 21_340);
        let mut per_family: BTreeMap<Family, u64> = BTreeMap::new();
        for row in &CATALOG {
            *per_family.entry(row.family().unwrap()).or_default() += u64::from(row.class.default_base_weight());
        }
        let below: Vec<&str> =
            per_family.iter().filter(|(_, w)| **w * 10_000 < total * 200).map(|(f, _)| f.code()).collect();
        let above: Vec<&str> =
            per_family.iter().filter(|(_, w)| **w * 10_000 > total * 800).map(|(f, _)| f.code()).collect();
        assert_eq!(below, ["CYB", "CHE", "ALF"]);
        assert_eq!(above, [] as [&str; 0]);
    }

    /// Genesis weights (ADR 0017) keep every family inside the 2–8% band of §9.11.
    #[test]
    fn genesis_weights_respect_the_family_band() {
        let weight = |r: &CatalogRow| u64::from(r.genesis_base_weight().unwrap());
        let total: u64 = CATALOG.iter().map(weight).sum();
        assert_eq!(total, 21_622);
        let mut per_family: BTreeMap<Family, u64> = BTreeMap::new();
        for row in &CATALOG {
            *per_family.entry(row.family().unwrap()).or_default() += weight(row);
        }
        for (f, w) in &per_family {
            assert!(*w * 10_000 >= total * 200 && *w * 10_000 <= total * 800, "{} holds {w} of {total}", f.code());
        }
        assert_eq!((per_family[&Family::Cyb], per_family[&Family::Che], per_family[&Family::Alf]), (450, 450, 462));
    }
}
