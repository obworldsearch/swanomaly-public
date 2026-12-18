//! Values measured once by research tests and frozen by hand (README.md gives date, seeds and
//! method). They are not part of the generated calibration, which `calibrate` rewrites.

/// Amplitude of the zonal shear component, m s⁻¹, Q32.32 raw. `shear_fit` 2026-12-01: 5.99955 m/s.
pub const SHEAR_AMP_U_RAW: i64 = 25_767_881_477;
/// Amplitude of the meridional shear component, m s⁻¹, Q32.32 raw. `shear_fit` 2026-12-01: 5.99955 m/s.
pub const SHEAR_AMP_V_RAW: i64 = 10_826_038_399;
/// Mean of ½ S² (descriptor 2). `descriptor_constants` 2026-12-01 over the 2^16 golden seeds (52,606 accepted): 1208.92.
pub const MU_Q_RAW: i64 = 5_192_289_501_950;
/// Standard deviation of ½ S²: 850.41.
pub const S_Q_RAW: i64 = 3_652_500_546_729;
/// Mean of the largest 24 h increase of V (descriptor 4): 28.107 m/s.
pub const MU_R_RAW: i64 = 120_718_974_210;
/// Standard deviation of the largest 24 h increase of V: 14.173 m/s.
pub const S_R_RAW: i64 = 60_873_420_866;
