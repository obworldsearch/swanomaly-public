//! The generic runner of a table's engine library over its device-only fat binary (`crates/engine-cuda/cuda/swn_launch.cuh`, built by `tools/build-cuda-fatbins.sh`).
//!
//! The ABI of the binary: `swn_kernel(seeds, n, digests, s_out, keys, scratch)` (grid-stride, 64 threads per block; `keys` is a 64-byte struct passed by value), `swn_keys_kernel(keys*)`
//! (the two BLAKE3 context keys, computed on the device once per module and read back) and the `u64` globals `swn_scratch_bytes` (per thread) and `swn_max_threads`. This is the same logic as the CUDA runtime launcher it
//! replaces: device buffers kept between calls and grown on demand, one call at a time per device.

use std::ffi::c_void;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use crate::driver::{CuPtr, Driver, DriverError, Function, Module};

/// Threads per block of the main kernel.
const THREADS_PER_BLOCK: u32 = 64;
/// `SwnKeys`: two keys of eight `u32`.
const KEYS_WORDS: usize = 16;

// The status codes of the C function `swn_cuda_run`.
const BAD_DEVICE: i32 = 1;
const ALLOC: i32 = 2;
const COPY_IN: i32 = 3;
const KERNEL: i32 = 4;
const COPY_OUT: i32 = 5;

/// What one device holds: the module, its constants, and the buffers kept between calls.
struct DeviceState {
    module: Module,
    kernel: Function,
    /// The context keys, computed by `swn_keys_kernel`.
    keys: [u32; KEYS_WORDS],
    max_threads: u64,
    scratch_per_thread: u64,
    seeds: CuPtr,
    digests: CuPtr,
    s: CuPtr,
    capacity: u32,
    scratch: CuPtr,
    scratch_bytes: usize,
}

impl DeviceState {
    /// Loads the binary on `device`, reads its constants and computes the keys on the device. Leaves the context bound to the calling thread.
    fn open(driver: &Arc<Driver>, device: u32, image: &[u8]) -> Result<DeviceState, DriverError> {
        let module = Module::load(driver, device, image)?;
        module.bind()?;
        let kernel = module.function(c"swn_kernel")?;
        let keys_kernel = module.function(c"swn_keys_kernel")?;
        let scratch_per_thread = module.global_u64(c"swn_scratch_bytes")?;
        let max_threads = module.global_u64(c"swn_max_threads")?;
        let keys_dev = module.alloc(4 * KEYS_WORDS)?;
        let mut p_keys = keys_dev;
        let mut params: [*mut c_void; 1] = [(&raw mut p_keys).cast()];
        // SAFETY: `swn_keys_kernel(SwnKeys* out)` takes one device pointer to the 64 bytes allocated above; `params` outlives the synchronisation just below.
        let computed = unsafe { module.launch(keys_kernel, 1, 1, &mut params) }.and_then(|()| module.synchronize());
        let mut bytes = [0u8; 4 * KEYS_WORDS];
        let read = computed.and_then(|()| module.copy_to_host(&mut bytes, keys_dev));
        module.free(keys_dev);
        read?;
        let mut keys = [0u32; KEYS_WORDS];
        for (word, chunk) in keys.iter_mut().zip(bytes.as_chunks::<4>().0) {
            *word = u32::from_ne_bytes(*chunk);
        }
        Ok(DeviceState {
            module,
            kernel,
            keys,
            max_threads,
            scratch_per_thread,
            seeds: 0,
            digests: 0,
            s: 0,
            capacity: 0,
            scratch: 0,
            scratch_bytes: 0,
        })
    }

    /// Makes the three per-attempt buffers hold `n` attempts.
    fn reserve(&mut self, n: u32) -> Result<(), i32> {
        if self.capacity >= n {
            return Ok(());
        }
        self.release_batch();
        let n = n as usize;
        let alloc = |bytes: usize| self.module.alloc(bytes).map_err(|_| ALLOC);
        let seeds = alloc(32 * n)?;
        let digests = match alloc(32 * n) {
            Ok(p) => p,
            Err(e) => {
                self.module.free(seeds);
                return Err(e);
            }
        };
        let s = match alloc(8 * n) {
            Ok(p) => p,
            Err(e) => {
                self.module.free(seeds);
                self.module.free(digests);
                return Err(e);
            }
        };
        (self.seeds, self.digests, self.s, self.capacity) = (seeds, digests, s, u32::try_from(n).map_err(|_| ALLOC)?);
        Ok(())
    }

    fn release_batch(&mut self) {
        for p in [self.seeds, self.digests, self.s] {
            self.module.free(p);
        }
        (self.seeds, self.digests, self.s, self.capacity) = (0, 0, 0, 0);
    }

    /// Makes the scratch buffer hold `need` bytes.
    fn reserve_scratch(&mut self, need: usize) -> Result<(), i32> {
        if self.scratch_bytes >= need {
            return Ok(());
        }
        self.module.free(self.scratch);
        (self.scratch, self.scratch_bytes) = (0, 0);
        self.scratch = self.module.alloc(need).map_err(|_| ALLOC)?;
        self.scratch_bytes = need;
        Ok(())
    }

    /// One batch. The context must be bound to the calling thread.
    fn run(&mut self, seeds: &[u8], n: u32, digests: &mut [u8], s_out: &mut [u8]) -> Result<(), i32> {
        self.reserve(n)?;
        self.module.copy_to_device(self.seeds, seeds).map_err(|_| COPY_IN)?;
        let threads = u32::try_from(u64::from(n).min(self.max_threads)).map_err(|_| KERNEL)?;
        let blocks = threads.div_ceil(THREADS_PER_BLOCK);
        let need = usize::try_from(u64::from(blocks) * u64::from(THREADS_PER_BLOCK) * self.scratch_per_thread)
            .map_err(|_| ALLOC)?;
        if need > 0 {
            self.reserve_scratch(need)?;
        }
        let (mut p_seeds, mut p_n, mut p_digests, mut p_s, mut p_keys) =
            (self.seeds, n, self.digests, self.s, self.keys);
        let mut p_scratch: CuPtr = if need > 0 { self.scratch } else { 0 };
        let mut params: [*mut c_void; 6] = [
            (&raw mut p_seeds).cast(),
            (&raw mut p_n).cast(),
            (&raw mut p_digests).cast(),
            (&raw mut p_s).cast(),
            (&raw mut p_keys).cast(),
            (&raw mut p_scratch).cast(),
        ];
        // SAFETY: `swn_kernel(const uint8_t* seeds, uint32_t n, uint8_t* digests, int64_t* s_out, SwnKeys keys, uint8_t* scratch)`: the buffers hold `capacity >= n`
        // attempts (32, 32 and 8 bytes each), `keys` is the 64-byte struct (sixteen `u32`) filled by `swn_keys_kernel`, `scratch` covers `blocks * 64` threads (or is null when the table needs none),
        // and `params` outlives the synchronisation just below.
        let launched = unsafe { self.module.launch(self.kernel, blocks, THREADS_PER_BLOCK, &mut params) }
            .and_then(|()| self.module.synchronize());
        if let Err(e) = launched {
            eprintln!("cuda error: {e}");
            return Err(KERNEL);
        }
        self.module.copy_to_host(digests, self.digests).map_err(|_| COPY_OUT)?;
        self.module.copy_to_host(s_out, self.s).map_err(|_| COPY_OUT)?;
        Ok(())
    }
}

impl Drop for DeviceState {
    fn drop(&mut self) {
        if self.module.bind().is_ok() {
            self.release_batch();
            self.module.free(self.scratch);
        }
    }
}

/// A device slot: loaded on first use; a device that failed to load is not retried.
enum Slot {
    Empty,
    Ready(Box<DeviceState>),
    Failed,
}

struct Runtime {
    driver: Arc<Driver>,
    devices: Vec<Mutex<Slot>>,
}

/// The CUDA backend of one table's engine library: the fat binary of the table (embedded with `include_bytes!`) and, once used, the driver and the per-device state.
/// Built by the `cuda_driver_backend!` macro of `engine-export` as a `static`.
pub struct TableBackend {
    image: &'static [u8],
    runtime: OnceLock<Option<Runtime>>,
}

impl TableBackend {
    /// A backend over the fat binary `image`. Nothing is loaded until the first call.
    #[must_use]
    pub const fn new(image: &'static [u8]) -> TableBackend {
        TableBackend { image, runtime: OnceLock::new() }
    }

    fn runtime(&self) -> Option<&Runtime> {
        self.runtime
            .get_or_init(|| {
                let driver = Driver::load().ok()?;
                let count = driver.device_count().ok()?;
                Some(Runtime { driver, devices: (0..count).map(|_| Mutex::new(Slot::Empty)).collect() })
            })
            .as_ref()
    }

    /// The number of CUDA devices; 0 if there is no NVIDIA driver or no card. The driver is loaded on the first call.
    #[must_use]
    pub fn device_count(&self) -> i32 {
        self.runtime().map_or(0, |r| i32::try_from(r.devices.len()).unwrap_or(i32::MAX))
    }

    /// One batch of `n` attempts on CUDA device `device` (0-based): writes 32 bytes of trace digest and one extreme `S` (`i64`, `i64::MIN` meaning "compute this attempt on
    /// the CPU") per seed. Returns 0 on success, 1 for an unusable device, 2 for an allocation failure, 3 for a failed copy to the card, 4 for a failed kernel, 5 for a
    /// failed copy back. One call at a time per device; calls on different devices run in parallel.
    ///
    /// # Safety
    /// `seeds` must point to `32 * n` readable bytes, `digests` to `32 * n` writable bytes and `s_out` to `n` writable `i64`, none overlapping.
    pub unsafe fn run(&self, device: i32, seeds: *const u8, n: u32, digests: *mut u8, s_out: *mut i64) -> i32 {
        let Some(runtime) = self.runtime() else { return BAD_DEVICE };
        let Some(slot) = usize::try_from(device).ok().and_then(|d| runtime.devices.get(d)) else { return BAD_DEVICE };
        if n == 0 {
            return 0;
        }
        // SAFETY: the caller guarantees the three buffers (sizes above); they do not overlap.
        let (seeds, digests, s_out) = unsafe {
            (
                std::slice::from_raw_parts(seeds, 32 * n as usize),
                std::slice::from_raw_parts_mut(digests, 32 * n as usize),
                std::slice::from_raw_parts_mut(s_out.cast::<u8>(), 8 * n as usize),
            )
        };
        let mut slot = slot.lock().unwrap_or_else(PoisonError::into_inner);
        if matches!(*slot, Slot::Empty) {
            let device = u32::try_from(device).unwrap_or(0);
            *slot = match DeviceState::open(&runtime.driver, device, self.image) {
                Ok(state) => Slot::Ready(Box::new(state)),
                Err(_) => Slot::Failed,
            };
        }
        let Slot::Ready(state) = &mut *slot else { return BAD_DEVICE };
        if state.module.bind().is_err() {
            return BAD_DEVICE;
        }
        match state.run(seeds, n, digests, s_out) {
            Ok(()) => 0,
            Err(code) => code,
        }
    }
}
