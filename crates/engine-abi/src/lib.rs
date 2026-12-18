//! # engine-abi
//!
//! The stable C interface of table engines, version 1 (Appendix B.8). An engine library exports
//! four functions; `miner-core` loads it and never sees S or a threshold:
//!
//! ```c
//! int32_t aur_engine_abi_version(void);                                   /* returns 1 */
//! int32_t aur_engine_init(uint32_t table_id, uint32_t version,
//!                         int64_t rarity_bits, uint32_t device_index);
//! int32_t aur_engine_run_batch(const aur_seed_t *seeds, uint32_t count, aur_result_t *out);
//! void    aur_engine_shutdown(void);
//! ```
//!
//! The engine keeps its state per process: `init` selects the table and the rarity (and may be
//! called again when b changes), `run_batch` runs `count` attempts and may use every core or
//! the device, `shutdown` releases everything. Return codes are [`status`] values.

#![no_std]
#![forbid(unsafe_code)]

/// ABI version implemented here.
pub const ABI_VERSION: i32 = 1;

/// One attempt seed (`aur_seed_t`).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AurSeed {
    /// The 32-byte attempt seed.
    pub seed: [u8; 32],
}

/// One attempt result (`aur_result_t`): the trace digest and the two rarity verdicts.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AurResult {
    /// D.
    pub trace_digest: [u8; 32],
    /// 1 when S ≥ `Cal_t(b)`.
    pub meets_block_rarity: u8,
    /// 1 when S ≥ `Cal_t(b − 4 bits)`.
    pub meets_share_rarity: u8,
}

/// Return codes.
pub mod status {
    /// Success.
    pub const OK: i32 = 0;
    /// `run_batch` before `init`.
    pub const NOT_INITIALISED: i32 = -1;
    /// The library does not implement this table version.
    pub const WRONG_TABLE: i32 = -2;
    /// The rarity is outside the embedded calibration.
    pub const UNSUPPORTED_RARITY: i32 = -3;
    /// No such device.
    pub const NO_DEVICE: i32 = -4;
    /// Null pointer or bad count.
    pub const BAD_ARGUMENT: i32 = -5;
    /// Internal failure (the simulator refused the attempt).
    pub const FAILED: i32 = -6;
}

/// Exported symbol names (NUL-terminated for dynamic loaders).
pub mod symbols {
    /// `aur_engine_abi_version`.
    pub const ABI_VERSION: &[u8] = b"aur_engine_abi_version\0";
    /// `aur_engine_init`.
    pub const INIT: &[u8] = b"aur_engine_init\0";
    /// `aur_engine_run_batch`.
    pub const RUN_BATCH: &[u8] = b"aur_engine_run_batch\0";
    /// `aur_engine_shutdown`.
    pub const SHUTDOWN: &[u8] = b"aur_engine_shutdown\0";
    /// `aur_engine_set_threads` (optional, ABI version 1 unchanged): `void aur_engine_set_threads(int32_t threads)` caps the worker threads an engine
    /// starts inside one batch (0 = all cores). An engine built before it existed has no such symbol and keeps using every core.
    pub const SET_THREADS: &[u8] = b"aur_engine_set_threads\0";
}

/// Engine file names this host can run, best first (B.8 layout, `engines/<name>`): optimised
/// CPU levels before the portable build.
#[must_use]
pub fn host_candidates(avx512: bool, avx2: bool) -> &'static [&'static str] {
    let os = if cfg!(target_os = "linux") {
        "linux"
    } else if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        ""
    };
    let arch = if cfg!(target_arch = "x86_64") {
        "x86_64"
    } else if cfg!(target_arch = "aarch64") {
        "aarch64"
    } else {
        ""
    };
    match (os, arch) {
        ("linux", "x86_64") if avx512 => &["linux-x86_64-avx512.so", "linux-x86_64-avx2.so", "linux-x86_64.so"],
        ("linux", "x86_64") if avx2 => &["linux-x86_64-avx2.so", "linux-x86_64.so"],
        ("linux", "x86_64") => &["linux-x86_64.so"],
        ("linux", "aarch64") => &["linux-aarch64-neon.so", "linux-aarch64.so"],
        ("windows", "x86_64") if avx2 => &["windows-x86_64-avx2.dll", "windows-x86_64.dll"],
        ("windows", "x86_64") => &["windows-x86_64.dll"],
        ("macos", "aarch64") => &["macos-arm64.dylib"],
        ("macos", "x86_64") => &["macos-x86_64.dylib"],
        _ => &[],
    }
}

/// Engine file names of this host's GPU engines (CUDA), best first. A package carries them next to its CPU engines (B.8 layout, `engines/<name>`): the library serves
/// device indices 1 and above, index `k` being GPU `k - 1`, and refuses a device whose startup self-test against the CPU reference fails.
#[must_use]
pub fn gpu_candidates() -> &'static [&'static str] {
    if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        &["linux-x86_64-cuda.so"]
    } else if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
        &["windows-x86_64-cuda.dll"]
    } else {
        &[]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_matches_the_c_header() {
        assert_eq!(core::mem::size_of::<AurSeed>(), 32);
        assert_eq!(core::mem::size_of::<AurResult>(), 34);
        assert_eq!(core::mem::align_of::<AurResult>(), 1);
        assert!(symbols::RUN_BATCH.ends_with(&[0]));
    }

    #[test]
    fn hosts_have_a_portable_fallback() {
        if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
            assert_eq!(host_candidates(true, true).first(), Some(&"linux-x86_64-avx512.so"));
            assert_eq!(host_candidates(false, false), &["linux-x86_64.so"]);
        }
    }
}
