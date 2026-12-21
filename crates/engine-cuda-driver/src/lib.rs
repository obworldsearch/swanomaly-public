//! # engine-cuda-driver
//!
//! The NVIDIA **driver** API, loaded at run time (`nvcuda.dll` on Windows, `libcuda.so.1` on Linux), and what is built on it. Nothing here needs the CUDA toolkit
//! on the build or the run machine: the device code is a fat binary produced elsewhere (`nvcc -fatbin`, `tools/build-cuda-fatbins.sh`, `tools/build-train-gpu.sh`) and
//! loaded with `cuModuleLoadData`, so one file serves both systems and a miner needs only the NVIDIA driver. No driver means no device, never a crash.
//!
//! - [`Driver`] and [`Module`]: the driver library, and a fat binary loaded on one device (primary context, functions, globals, buffers, copies, launches). Used by
//!   mined training (`engine-loader`, `train_gpu`).
//! - [`TableBackend`]: the generic runner of a table's engine library (the ABI of `crates/engine-cuda/cuda/swn_launch.cuh`), exposed as the two C functions of
//!   `engine_export::GpuBackend` by the `cuda_driver_backend!` macro of `engine-export`.

mod driver;
mod table;

pub use driver::{CuPtr, Driver, DriverError, Function, Module, WINDOWS_DRIVER_LOAD_FLAGS};
pub use table::TableBackend;
