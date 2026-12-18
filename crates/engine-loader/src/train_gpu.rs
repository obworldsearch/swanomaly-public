//! The GPU side of mined training (ADR 0129), through the CUDA **driver** API. A fat binary of device code (`tools/build-train-gpu.sh`) is loaded
//! straight into the card with the NVIDIA driver (`nvcuda.dll` on Windows, `libcuda.so.1` on Linux): no CUDA toolkit and no compiler on the miner's
//! machine, one file for both systems. It simulates the learning runs of an AI table and returns, per seed, the features (Q16 integers) and the
//! label. Nothing else crosses the boundary: the gradient and the leaf committed to the miner's Merkle tree are built on the CPU from those numbers,
//! and the two committee members recompute them on the CPU, so a wrong number from the card is a rejected unit, never a wrong model.

use std::ffi::{CStr, c_void};
use std::path::Path;

use engine_cuda_driver::{CuPtr, Driver, DriverError, Function, Module};

/// Features per example of the SPA-02 task.
pub const FEATURES: usize = 8;

const KERNEL: &CStr = c"swn_train_spa02_kernel";
const THREADS: u32 = 64;
const MAX_BLOCKS: u32 = 4_096;

/// Why the card could not be used.
#[derive(Debug, thiserror::Error)]
pub enum GpuTrainError {
    /// The NVIDIA driver library could not be loaded or an entry point is missing.
    #[error("cannot load the NVIDIA driver: {0}")]
    Library(#[from] libloading::Error),
    /// The fat binary could not be read.
    #[error("cannot read the GPU training binary: {0}")]
    Binary(#[from] std::io::Error),
    /// The driver sees no CUDA device, or not this one.
    #[error("no CUDA device {0}")]
    NoDevice(u32),
    /// A driver call failed (its `CUresult`).
    #[error("the CUDA driver refused a call (status {0})")]
    Driver(i32),
}

impl From<DriverError> for GpuTrainError {
    fn from(e: DriverError) -> Self {
        match e {
            DriverError::Library(e) => GpuTrainError::Library(e),
            DriverError::NoDevice(d) => GpuTrainError::NoDevice(d),
            DriverError::Driver(rc) => GpuTrainError::Driver(rc),
        }
    }
}

/// A fat binary loaded on one CUDA device (the driver API itself is `engine-cuda-driver`, shared with the table engine libraries).
#[derive(Debug)]
pub struct GpuTrainer {
    module: Module,
    function: Function,
}

impl GpuTrainer {
    /// Loads the driver, checks that CUDA device `device` exists and loads the fat binary at `path` onto it.
    ///
    /// # Errors
    /// [`GpuTrainError`] if the driver or the file does not load, the device is absent or the driver refuses the binary.
    pub fn load(path: &Path, device: u32) -> Result<GpuTrainer, GpuTrainError> {
        let image = std::fs::read(path)?;
        let driver = Driver::load()?;
        let module = Module::load(&driver, device, &image)?;
        let function = module.function(KERNEL)?;
        Ok(GpuTrainer { module, function })
    }

    /// The examples (features, label) of `seeds`, in order.
    ///
    /// # Errors
    /// [`GpuTrainError::Driver`] if the card or the driver refuses the batch.
    pub fn examples(&self, seeds: &[[u8; 32]]) -> Result<Vec<(Vec<i32>, bool)>, GpuTrainError> {
        let n = u32::try_from(seeds.len()).map_err(|_| GpuTrainError::Driver(-1))?;
        if n == 0 {
            return Ok(Vec::new());
        }
        let flat: Vec<u8> = seeds.iter().flatten().copied().collect();
        let mut features = vec![0u8; seeds.len() * FEATURES * 4];
        let mut labels = vec![0u8; seeds.len()];
        // Binds the context of this trainer to the calling thread.
        self.module.bind()?;
        let mut seeds_dev: CuPtr = 0;
        let mut features_dev: CuPtr = 0;
        let mut labels_dev: CuPtr = 0;
        let outcome =
            self.run_batch(&flat, n, &mut features, &mut labels, (&mut seeds_dev, &mut features_dev, &mut labels_dev));
        for buffer in [seeds_dev, features_dev, labels_dev] {
            self.module.free(buffer);
        }
        outcome?;
        let features = features.as_chunks::<4>().0.iter().map(|b| i32::from_ne_bytes(*b)).collect::<Vec<_>>();
        Ok(features.as_chunks::<FEATURES>().0.iter().zip(&labels).map(|(f, l)| (f.to_vec(), *l == 1)).collect())
    }

    fn run_batch(
        &self,
        flat: &[u8],
        n: u32,
        features: &mut [u8],
        labels: &mut [u8],
        (seeds_dev, features_dev, labels_dev): (&mut CuPtr, &mut CuPtr, &mut CuPtr),
    ) -> Result<(), GpuTrainError> {
        let m = &self.module;
        // Sizes are those of the host buffers (32 * n bytes of seeds, 8 * n i32 of features, n bytes of labels).
        *seeds_dev = m.alloc(flat.len())?;
        *features_dev = m.alloc(features.len())?;
        *labels_dev = m.alloc(labels.len())?;
        m.copy_to_device(*seeds_dev, flat)?;
        let (mut p_seeds, mut p_n, mut p_features, mut p_labels) = (*seeds_dev, n, *features_dev, *labels_dev);
        let mut params: [*mut c_void; 4] = [
            (&raw mut p_seeds).cast(),
            (&raw mut p_n).cast(),
            (&raw mut p_features).cast(),
            (&raw mut p_labels).cast(),
        ];
        let blocks = n.div_ceil(THREADS).clamp(1, MAX_BLOCKS);
        // SAFETY: `function` is the kernel of the module loaded in `load`; its four parameters are (seeds pointer, count, features pointer, labels
        // pointer) as in `kernel_train_spa02.cu`, and `params` points to values that live until the synchronisation just below.
        unsafe { m.launch(self.function, blocks, THREADS, &mut params) }?;
        m.synchronize()?;
        m.copy_to_host(features, *features_dev)?;
        m.copy_to_host(labels, *labels_dev)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_binary_is_reported() {
        assert!(matches!(
            GpuTrainer::load(Path::new("/nonexistent/swn_train_spa02.fatbin"), 0),
            Err(GpuTrainError::Binary(_))
        ));
    }
}
