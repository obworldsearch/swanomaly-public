//! # swanomaly-crypto
//!
//! Cryptographic glue of Swanomaly (§6.2, §7, §20.4). Every primitive comes from an audited
//! or formally verified library; this crate only composes them:
//!
//! | Use | Primitive | Library |
//! | --- | --- | --- |
//! | User signatures | Ed25519, strict verification | `ed25519-dalek` |
//! | Post-quantum half of the hybrid signature (ADR 0134) | ML-DSA-65, FIPS 204 | `libcrux-ml-dsa` |
//!
//! Secrets are held in heap allocations that are overwritten with zeros on drop and are never printed. What the underlying libraries
//! copy internally (stack temporaries, by-value seeds) is not wiped; `mldsa` says exactly what is and is not.

#![forbid(unsafe_code)]
#![cfg_attr(test, allow(clippy::indexing_slicing, clippy::arithmetic_side_effects))]

extern crate alloc;

pub mod auth;
pub mod ed25519;
pub mod error;
pub mod mldsa;

pub use error::CryptoError;
