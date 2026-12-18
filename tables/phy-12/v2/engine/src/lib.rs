//! # PHY-12 v2 engine library
//!
//! The PHY-12 v2 reference simulator behind the engine C ABI v1 (Appendix B.8), built with `engine-export`: it spreads a batch over every core,
//! embeds the table's calibration curve and returns only D and the two rarity verdicts (S and the thresholds never cross the interface, section 12.5).

#![allow(clippy::doc_markdown, reason = "doc comments use the table names")]

use table_phy_12_v2::{CHECKPOINTS, Phy12, calibration};

#[cfg(not(feature = "cuda"))]
engine_export::export_engine!(Phy12, CHECKPOINTS, calibration);

#[cfg(feature = "cuda")]
mod cuda {
    engine_export::cuda_driver_backend!("phy12");
}

#[cfg(feature = "cuda")]
engine_export::export_engine!(Phy12, CHECKPOINTS, calibration, gpu = (cuda::swn_cuda_device_count, cuda::swn_cuda_run));

#[cfg(test)]
mod tests {
    use super::*;
    use engine_abi::{AurResult, AurSeed, status};
    use swanomaly_tsf::Simulator;

    /// 12 bits, inside every launch table's calibration curve (cal_min 8, curve from 4 bits).
    const RARITY: i64 = 12 * 65_536;

    #[test]
    fn the_abi_reproduces_the_golden_vectors_of_the_table() {
        assert_eq!(aur_engine_abi_version(), 1);
        let (id, v) = (<Phy12 as Simulator<CHECKPOINTS>>::TABLE_ID, <Phy12 as Simulator<CHECKPOINTS>>::VERSION);
        assert_eq!(aur_engine_init(id + 1, v, RARITY, 0), status::WRONG_TABLE);
        #[cfg(not(feature = "cuda"))]
        assert_eq!(aur_engine_init(id, v, RARITY, 1), status::NO_DEVICE);
        assert_eq!(aur_engine_init(id, v, RARITY, 99), status::NO_DEVICE);
        assert_eq!(aur_engine_init(id, v, 900 * 65_536, 0), status::UNSUPPORTED_RARITY);
        assert_eq!(aur_engine_init(id, v, RARITY, 0), status::OK);
        let run = |seeds: &[AurSeed], out: &mut [AurResult]| {
            // SAFETY: both buffers hold `seeds.len()` elements and do not overlap.
            unsafe { aur_engine_run_batch(seeds.as_ptr(), u32::try_from(seeds.len()).unwrap_or(0), out.as_mut_ptr()) }
        };
        let (ok, n) = engine_export::testing::golden_matches(table_phy_12_v2::GOLDEN_V2, 40, run);
        assert_eq!((ok, n), (40, 40), "the ABI must reproduce the golden trace digests bit for bit");
        // SAFETY: null pointers are refused before any access.
        assert_eq!(unsafe { aur_engine_run_batch(std::ptr::null(), 1, std::ptr::null_mut()) }, status::BAD_ARGUMENT);
        aur_engine_shutdown();
        #[cfg(feature = "cuda")]
        gpu_matches_the_cpu(id, v);
        let seeds = [AurSeed { seed: [1; 32] }];
        let mut out = [AurResult::default()];
        assert_eq!(run(&seeds, &mut out), status::NOT_INITIALISED);
    }

    /// On a machine with a CUDA device: the golden vectors through device 1 (the startup self-test and the CPU recheck of hits run inside).
    #[cfg(feature = "cuda")]
    fn gpu_matches_the_cpu(id: u32, v: u32) {
        let run = |seeds: &[AurSeed], out: &mut [AurResult]| {
            // SAFETY: both buffers hold `seeds.len()` elements and do not overlap.
            unsafe { aur_engine_run_batch(seeds.as_ptr(), u32::try_from(seeds.len()).unwrap_or(0), out.as_mut_ptr()) }
        };
        if aur_engine_init(id, v, RARITY, 1) == status::NO_DEVICE {
            return; // no CUDA device here: nothing to compare
        }
        let (ok, n) = engine_export::testing::golden_matches(table_phy_12_v2::GOLDEN_V2, 1_000, run);
        assert_eq!((ok, n), (1_000, 1_000), "the GPU must reproduce the golden trace digests bit for bit");
        println!("{ok} of {n} golden vectors reproduced bit for bit on CUDA device 1");
        aur_engine_shutdown();
    }
}
