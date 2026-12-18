//! Domain families, cost classes and table ids (§9.11, §10, §16.3, Appendix B.1).
//!
//! `table_id` = family ordinal × 1,000 + table number, with family ordinals in the order of §10
//! (ATM = 1, …, ALF = 29). ATM-01 is 1001 and ALF-05 is 29005.

use core::fmt;

use crate::error::PrimitivesError;
use crate::params::{
    BASE_WEIGHT_L, BASE_WEIGHT_M, BASE_WEIGHT_S, COST_CLASS_L_CYCLES, COST_CLASS_M_CYCLES, COST_CLASS_S_CYCLES,
};

/// Wax colour groups for seals and sigils (§16.3). Never used for body text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum WaxGroup {
    /// ATM, CLI, CRY, GEO, FIR — Vermilion #9E2B25.
    EarthAndClimate,
    /// HYD, OCE — Prussian #1F4E79.
    WaterAndOcean,
    /// SPA, SWX — Violet #5B3F8C.
    Space,
    /// INF, TRN, URB, LOG, TEL, CYB — Copper #A4552C.
    InfrastructureAndMobility,
    /// ENE, IND, MAT, CHE — Amber #B8741A.
    EnergyAndIndustry,
    /// FIN, SOC, INS — Emerald #2E6B4F.
    EconomyAndSociety,
    /// HEA, BIO, AGR — Rose #8E3B5B.
    LifeAndHealth,
    /// PHY, MTH, ALF, AIS — Graphite #4A4E57.
    ScienceAndEmergence,
}

impl WaxGroup {
    /// Wax colour as an sRGB hex string (§16.3).
    #[must_use]
    pub const fn wax_hex(self) -> &'static str {
        match self {
            WaxGroup::EarthAndClimate => "#9E2B25",
            WaxGroup::WaterAndOcean => "#1F4E79",
            WaxGroup::Space => "#5B3F8C",
            WaxGroup::InfrastructureAndMobility => "#A4552C",
            WaxGroup::EnergyAndIndustry => "#B8741A",
            WaxGroup::EconomyAndSociety => "#2E6B4F",
            WaxGroup::LifeAndHealth => "#8E3B5B",
            WaxGroup::ScienceAndEmergence => "#4A4E57",
        }
    }

    /// Wax name (§16.3).
    #[must_use]
    pub const fn wax_name(self) -> &'static str {
        match self {
            WaxGroup::EarthAndClimate => "Vermilion",
            WaxGroup::WaterAndOcean => "Prussian",
            WaxGroup::Space => "Violet",
            WaxGroup::InfrastructureAndMobility => "Copper",
            WaxGroup::EnergyAndIndustry => "Amber",
            WaxGroup::EconomyAndSociety => "Emerald",
            WaxGroup::LifeAndHealth => "Rose",
            WaxGroup::ScienceAndEmergence => "Graphite",
        }
    }
}

macro_rules! families {
    ($( $variant:ident = $ord:literal, $code:literal, $name:literal, $wax:ident; )+) => {
        /// The 29 domain families of §10, in specification order.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
        #[repr(u8)]
        pub enum Family {
            $(
                #[doc = $name]
                $variant = $ord,
            )+
        }

        impl Family {
            /// All families in ordinal order.
            pub const ALL: [Family; 29] = [$(Family::$variant,)+];

            /// Ordinal used in table ids (ATM = 1 … ALF = 29).
            #[must_use]
            pub const fn ordinal(self) -> u32 {
                self as u32
            }

            /// Three-letter family code.
            #[must_use]
            pub const fn code(self) -> &'static str {
                match self { $(Family::$variant => $code,)+ }
            }

            /// Public family name.
            #[must_use]
            pub const fn name(self) -> &'static str {
                match self { $(Family::$variant => $name,)+ }
            }

            /// Wax colour group (§16.3).
            #[must_use]
            pub const fn wax_group(self) -> WaxGroup {
                match self { $(Family::$variant => WaxGroup::$wax,)+ }
            }

            /// Family from its three-letter code.
            #[must_use]
            pub fn from_code(code: &str) -> Option<Family> {
                match code { $($code => Some(Family::$variant),)+ _ => None }
            }

            /// Family from its ordinal.
            #[must_use]
            pub const fn from_ordinal(ordinal: u32) -> Option<Family> {
                match ordinal { $($ord => Some(Family::$variant),)+ _ => None }
            }

            /// Code as the 3-byte array stored in `TableEntry::family`.
            #[must_use]
            pub fn code_bytes(self) -> [u8; 3] {
                let b = self.code().as_bytes();
                [b[0], b[1], b[2]]
            }
        }
    };
}

families! {
    Atm = 1, "ATM", "Atmosphere and weather", EarthAndClimate;
    Cli = 2, "CLI", "Climate system and tipping points", EarthAndClimate;
    Hyd = 3, "HYD", "Hydrology and water", WaterAndOcean;
    Oce = 4, "OCE", "Ocean and coasts", WaterAndOcean;
    Cry = 5, "CRY", "Cryosphere", EarthAndClimate;
    Geo = 6, "GEO", "Solid Earth and geohazards", EarthAndClimate;
    Fir = 7, "FIR", "Wildfire", EarthAndClimate;
    Spa = 8, "SPA", "Space and astronomy", Space;
    Swx = 9, "SWX", "Space weather", Space;
    Ene = 10, "ENE", "Energy systems", EnergyAndIndustry;
    Inf = 11, "INF", "Infrastructure and structures", InfrastructureAndMobility;
    Trn = 12, "TRN", "Transport and mobility", InfrastructureAndMobility;
    Tel = 13, "TEL", "Telecom and internet (synthetic networks)", InfrastructureAndMobility;
    Cyb = 14, "CYB", "Cyber resilience (abstract models only)", InfrastructureAndMobility;
    Fin = 15, "FIN", "Finance and economy", EconomyAndSociety;
    Soc = 16, "SOC", "Society, crowds and services", EconomyAndSociety;
    Hea = 17, "HEA", "Public health (spread and capacity only)", LifeAndHealth;
    Bio = 18, "BIO", "Life sciences and ecology", LifeAndHealth;
    Agr = 19, "AGR", "Agriculture and food", LifeAndHealth;
    Ind = 20, "IND", "Industrial and process safety (generic designs)", EnergyAndIndustry;
    Mat = 21, "MAT", "Materials and batteries", EnergyAndIndustry;
    Che = 22, "CHE", "Chemistry (benign systems only)", EnergyAndIndustry;
    Phy = 23, "PHY", "Physics and complex systems", ScienceAndEmergence;
    Mth = 24, "MTH", "Mathematics and records", ScienceAndEmergence;
    Ais = 25, "AIS", "AI and autonomous-system safety", ScienceAndEmergence;
    Ins = 26, "INS", "Insurance (synthetic portfolios)", EconomyAndSociety;
    Log = 27, "LOG", "Logistics and supply chains", InfrastructureAndMobility;
    Urb = 28, "URB", "Urban systems", InfrastructureAndMobility;
    Alf = 29, "ALF", "Artificial life and emergence (novelty-first)", ScienceAndEmergence;
}

impl fmt::Display for Family {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

/// Cost class of a table (§8.2, §9.11). Encoded as 0 = S, 1 = M, 2 = L in `TableEntry`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum CostClass {
    /// ≤ 2×10^7 cycles.
    S,
    /// ≤ 1×10^8 cycles.
    M,
    /// ≤ 5×10^8 cycles; stays CA-only until benchmarks allow ZK.
    L,
}

impl CostClass {
    /// Wire value in `TableEntry::cost_class`.
    #[must_use]
    pub const fn to_u8(self) -> u8 {
        match self {
            CostClass::S => 0,
            CostClass::M => 1,
            CostClass::L => 2,
        }
    }

    /// From the wire value.
    #[must_use]
    pub const fn from_u8(v: u8) -> Option<CostClass> {
        match v {
            0 => Some(CostClass::S),
            1 => Some(CostClass::M),
            2 => Some(CostClass::L),
            _ => None,
        }
    }

    /// Default base draw weight (§9.11).
    #[must_use]
    pub const fn default_base_weight(self) -> u32 {
        match self {
            CostClass::S => BASE_WEIGHT_S,
            CostClass::M => BASE_WEIGHT_M,
            CostClass::L => BASE_WEIGHT_L,
        }
    }

    /// Cycle budget (§9.4).
    #[must_use]
    pub const fn cycle_budget(self) -> u64 {
        match self {
            CostClass::S => COST_CLASS_S_CYCLES,
            CostClass::M => COST_CLASS_M_CYCLES,
            CostClass::L => COST_CLASS_L_CYCLES,
        }
    }

    /// Block certification p95 target in seconds (§8.2).
    #[must_use]
    pub const fn block_certification_slo_s(self) -> u32 {
        match self {
            CostClass::S => 5,
            CostClass::M => 15,
            CostClass::L => 60,
        }
    }

    /// Share certification p95 target in seconds (§8.2).
    #[must_use]
    pub const fn share_certification_slo_s(self) -> u32 {
        match self {
            CostClass::S => 60,
            CostClass::M => 120,
            CostClass::L => 300,
        }
    }
}

/// A table code such as `ATM-01`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TableCode {
    /// Domain family.
    pub family: Family,
    /// Table number within the family, 1..=999.
    pub number: u16,
}

impl TableCode {
    /// Builds a code, checking the number range.
    pub fn new(family: Family, number: u16) -> Result<TableCode, PrimitivesError> {
        if number == 0 || number > 999 {
            return Err(PrimitivesError::InvalidTableCode);
        }
        Ok(TableCode { family, number })
    }

    /// Consensus table id (B.1).
    #[must_use]
    pub fn table_id(self) -> u32 {
        self.family.ordinal() * 1_000 + u32::from(self.number)
    }

    /// Inverse of [`TableCode::table_id`].
    pub fn from_table_id(table_id: u32) -> Result<TableCode, PrimitivesError> {
        let family = Family::from_ordinal(table_id / 1_000).ok_or(PrimitivesError::InvalidTableCode)?;
        let number = u16::try_from(table_id % 1_000).map_err(|_| PrimitivesError::InvalidTableCode)?;
        TableCode::new(family, number)
    }

    /// Parses `FAM-NN` (two or three digits).
    pub fn parse(code: &str) -> Result<TableCode, PrimitivesError> {
        let (fam, num) = code.split_once('-').ok_or(PrimitivesError::InvalidTableCode)?;
        let family = Family::from_code(fam).ok_or(PrimitivesError::InvalidTableCode)?;
        if num.len() < 2 || num.len() > 3 || !num.bytes().all(|b| b.is_ascii_digit()) {
            return Err(PrimitivesError::InvalidTableCode);
        }
        let number: u16 = num.parse().map_err(|_| PrimitivesError::InvalidTableCode)?;
        TableCode::new(family, number)
    }

    /// The 6-byte code stored in `TableEntry::code` (two-digit numbers only, e.g. `ATM-01`).
    pub fn code_bytes(self) -> Result<[u8; 6], PrimitivesError> {
        if self.number > 99 {
            return Err(PrimitivesError::InvalidTableCode);
        }
        let f = self.family.code().as_bytes();
        let tens = u8::try_from(self.number / 10).map_err(|_| PrimitivesError::InvalidTableCode)?;
        let units = u8::try_from(self.number % 10).map_err(|_| PrimitivesError::InvalidTableCode)?;
        Ok([f[0], f[1], f[2], b'-', b'0' + tens, b'0' + units])
    }
}

impl fmt::Display for TableCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}-{:02}", self.family.code(), self.number)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spec_examples() {
        assert_eq!(TableCode::parse("ATM-01").unwrap().table_id(), 1001);
        assert_eq!(TableCode::parse("ALF-05").unwrap().table_id(), 29005);
        assert_eq!(TableCode::parse("ATM-11").unwrap().table_id(), 1011);
        assert_eq!(TableCode::from_table_id(1011).unwrap().to_string(), "ATM-11");
        assert_eq!(&TableCode::parse("ATM-11").unwrap().code_bytes().unwrap(), b"ATM-11");
    }

    #[test]
    fn twenty_nine_families_in_order() {
        assert_eq!(Family::ALL.len(), 29);
        for (i, f) in Family::ALL.iter().enumerate() {
            assert_eq!(f.ordinal() as usize, i + 1);
            assert_eq!(Family::from_code(f.code()), Some(*f));
        }
        assert_eq!(Family::Atm.ordinal(), 1);
        assert_eq!(Family::Alf.ordinal(), 29);
    }

    #[test]
    fn wax_groups_match_section_16_3() {
        use WaxGroup::*;
        let expect: [(&str, WaxGroup); 29] = [
            ("ATM", EarthAndClimate),
            ("CLI", EarthAndClimate),
            ("CRY", EarthAndClimate),
            ("GEO", EarthAndClimate),
            ("FIR", EarthAndClimate),
            ("HYD", WaterAndOcean),
            ("OCE", WaterAndOcean),
            ("SPA", Space),
            ("SWX", Space),
            ("INF", InfrastructureAndMobility),
            ("TRN", InfrastructureAndMobility),
            ("URB", InfrastructureAndMobility),
            ("LOG", InfrastructureAndMobility),
            ("TEL", InfrastructureAndMobility),
            ("CYB", InfrastructureAndMobility),
            ("ENE", EnergyAndIndustry),
            ("IND", EnergyAndIndustry),
            ("MAT", EnergyAndIndustry),
            ("CHE", EnergyAndIndustry),
            ("FIN", EconomyAndSociety),
            ("SOC", EconomyAndSociety),
            ("INS", EconomyAndSociety),
            ("HEA", LifeAndHealth),
            ("BIO", LifeAndHealth),
            ("AGR", LifeAndHealth),
            ("PHY", ScienceAndEmergence),
            ("MTH", ScienceAndEmergence),
            ("ALF", ScienceAndEmergence),
            ("AIS", ScienceAndEmergence),
        ];
        for (code, group) in expect {
            assert_eq!(Family::from_code(code).unwrap().wax_group(), group, "{code}");
        }
    }

    #[test]
    fn invalid_codes_are_rejected() {
        for bad in ["ATM01", "XXX-01", "ATM-0", "ATM-1000", "ATM-00", "ATM-a1", "atm-01"] {
            assert!(TableCode::parse(bad).is_err(), "{bad}");
        }
    }
}
