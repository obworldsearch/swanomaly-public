//! The graphics-card side of a unit: the kernel of `cuda/science.cu`, embedded at build time, run through the CUDA driver that the
//! NVIDIA driver installs. Same integers as the processor, so a processor checks any result bit for bit.

/// Bytes of device memory one candidate needs, for records of up to 64 inputs (weights, gradient scratch, job, error).
pub const BYTES_PER_CANDIDATE: u64 = (32 * 64 + 2 * 32 + 1) * 12 + 40;

/// Whether this build carries the kernel.
#[must_use]
pub fn built_in() -> bool {
    cfg!(science_gpu)
}

/// Whether this build carries the kernel and the machine has a card the driver accepts.
#[must_use]
pub fn available() -> bool {
    built_in() && Gpu::open().is_ok()
}

#[cfg(not(science_gpu))]
mod runner {
    use std::time::Duration;

    use crate::unit::{Job, Records, Trained};

    /// No kernel in this build.
    pub struct Gpu;

    impl Gpu {
        /// Always refuses.
        pub fn open() -> Result<Gpu, String> {
            Err("this build has no graphics program for science".into())
        }

        /// Never called: there is no `Gpu` to call it on.
        #[allow(clippy::unused_self, reason = "same signature as the build with the kernel")]
        pub fn run(
            &mut self,
            _: &Records,
            _: &[Job],
            _: u32,
            _: u32,
            _: &mut dyn FnMut(Duration) -> bool,
        ) -> Result<Option<Vec<Trained>>, String> {
            Err("no graphics program".into())
        }
    }
}

#[cfg(science_gpu)]
mod runner {
    use std::ffi::c_void;
    use std::time::{Duration, Instant};

    use engine_cuda_driver::{CuPtr, Driver, Function, Module};

    use crate::unit::{Job, Records, Trained};

    const KERNEL: &[u8] = include_bytes!(env!("SCIENCE_FATBIN_PATH"));
    /// Aimed length of one launch, so that a shared or display card stays usable.
    const SLICE_US: u128 = 100_000;
    const BLOCK: u32 = 64;

    /// The first card of the machine with the science kernel loaded.
    pub struct Gpu {
        module: Module,
        train: Function,
        score: Function,
    }

    struct Buffers<'a> {
        module: &'a Module,
        all: Vec<CuPtr>,
    }

    impl Buffers<'_> {
        fn alloc(&mut self, bytes: usize) -> Result<CuPtr, String> {
            let p = self.module.alloc(bytes.max(4)).map_err(text)?;
            self.all.push(p);
            Ok(p)
        }
    }

    impl Drop for Buffers<'_> {
        fn drop(&mut self) {
            for &p in &self.all {
                self.module.free(p);
            }
        }
    }

    fn text(e: impl std::fmt::Display) -> String {
        format!("graphics card: {e}")
    }

    fn pointer<T>(v: &mut T) -> *mut c_void {
        std::ptr::from_mut(v).cast()
    }

    /// The size of the next launch: towards `SLICE_US`, at most four times the last.
    fn next_chunk(last: u32, took: Duration) -> u32 {
        let aimed = u128::from(last) * SLICE_US / took.as_micros().max(100);
        u32::try_from(aimed).unwrap_or(u32::MAX).clamp(1, last.saturating_mul(4).max(1))
    }

    impl Gpu {
        /// Loads the driver and the kernel.
        pub fn open() -> Result<Gpu, String> {
            let driver = Driver::load().map_err(text)?;
            let module = Module::load(&driver, 0, KERNEL).map_err(text)?;
            let train = module.function(c"science_train").map_err(text)?;
            let score = module.function(c"science_score").map_err(text)?;
            Ok(Gpu { module, train, score })
        }

        fn launch(&self, function: Function, n: u32, params: &mut [*mut c_void]) -> Result<Duration, String> {
            let started = Instant::now();
            // SAFETY: each caller passes one pointer per parameter of the kernel, to a value of its exact type (device pointers as u64,
            // counts as u32 or u64) that outlives the `synchronize` below; the device buffers were sized for `n` candidates.
            unsafe { self.module.launch(function, n.div_ceil(BLOCK), BLOCK, params) }.map_err(text)?;
            self.module.synchronize().map_err(text)?;
            Ok(started.elapsed())
        }

        /// Trains and scores `jobs`. `pace` is told how long each launch took and may sleep; `false` from it abandons the unit.
        pub fn run(
            &mut self,
            records: &Records,
            jobs: &[Job],
            batch: u32,
            steps: u32,
            pace: &mut dyn FnMut(Duration) -> bool,
        ) -> Result<Option<Vec<Trained>>, String> {
            self.module.bind().map_err(text)?;
            let mut dim = u32::try_from(records.dim).map_err(text)?;
            let mut count = u32::try_from(jobs.len()).map_err(text)?;
            let n = count;
            if n == 0 || batch == 0 || batch > 16 {
                return Err("graphics card: unit out of bounds".into());
            }
            // Candidates of the same shape side by side.
            let mut order: Vec<usize> = (0..jobs.len()).collect();
            order.sort_by_key(|&i| jobs[i].hidden);
            let size = jobs.len();
            let pmax = jobs.iter().map(|j| j.weights.len()).max().unwrap_or(0);
            let mut weights = vec![0i32; size * pmax];
            let mut table = Vec::with_capacity(size * 32);
            for (slot, &i) in order.iter().enumerate() {
                let job = &jobs[i];
                for (k, &w) in job.weights.iter().enumerate() {
                    weights[k * size + slot] = w;
                }
                table.extend_from_slice(&job.lr.to_le_bytes());
                table.extend_from_slice(&job.clip.to_le_bytes());
                table.extend_from_slice(&job.state.to_le_bytes());
                table.extend_from_slice(&u32::try_from(job.hidden).map_err(text)?.to_le_bytes());
                table.extend_from_slice(&0u32.to_le_bytes());
            }
            let weight_bytes: Vec<u8> = weights.iter().flat_map(|w| w.to_le_bytes()).collect();
            let data: Vec<u8> = records.values.iter().flat_map(|w| w.to_le_bytes()).collect();
            let m = &self.module;
            let mut buffers = Buffers { module: m, all: Vec::new() };
            let mut jp = buffers.alloc(table.len())?;
            let mut wp = buffers.alloc(weight_bytes.len())?;
            let mut gp = buffers.alloc(8 * size * pmax)?;
            let mut ep = buffers.alloc(8 * size)?;
            let mut dp = buffers.alloc(data.len())?;
            m.copy_to_device(jp, &table).map_err(text)?;
            m.copy_to_device(wp, &weight_bytes).map_err(text)?;
            m.copy_to_device(dp, &data).map_err(text)?;
            m.copy_to_device(ep, &vec![0u8; 8 * size]).map_err(text)?;
            let mut batch = batch;
            let mut n_train = records.n_train as u64;
            let (mut done, mut chunk) = (0u32, 4u32);
            while done < steps {
                let mut now = chunk.min(steps - done);
                let params = &mut [
                    pointer(&mut jp),
                    pointer(&mut wp),
                    pointer(&mut gp),
                    pointer(&mut dp),
                    pointer(&mut n_train),
                    pointer(&mut dim),
                    pointer(&mut batch),
                    pointer(&mut now),
                    pointer(&mut count),
                ];
                let took = self.launch(self.train, n, params)?;
                done += now;
                chunk = next_chunk(now, took);
                if !pace(took) {
                    return Ok(None);
                }
            }
            let (mut first, end, mut width) = (n_train, n_train + records.n_score as u64, 128u32);
            while first < end {
                let mut lines = u64::from(width).min(end - first);
                let params = &mut [
                    pointer(&mut jp),
                    pointer(&mut wp),
                    pointer(&mut dp),
                    pointer(&mut first),
                    pointer(&mut lines),
                    pointer(&mut dim),
                    pointer(&mut count),
                    pointer(&mut ep),
                ];
                let took = self.launch(self.score, n, params)?;
                first += lines;
                width = next_chunk(u32::try_from(lines).unwrap_or(16), took).max(16);
                if !pace(took) {
                    return Ok(None);
                }
            }
            let mut got = vec![0u8; weight_bytes.len()];
            let mut errors = vec![0u8; 8 * size];
            m.copy_to_host(&mut got, wp).map_err(text)?;
            m.copy_to_host(&mut errors, ep).map_err(text)?;
            let got: Vec<i32> = got.as_chunks::<4>().0.iter().map(|c| i32::from_le_bytes(*c)).collect();
            let errors: Vec<u64> = errors.as_chunks::<8>().0.iter().map(|c| u64::from_le_bytes(*c)).collect();
            let mut out: Vec<Trained> =
                jobs.iter().map(|j| Trained { hidden: j.hidden, weights: Vec::new(), error: 0 }).collect();
            for (slot, &i) in order.iter().enumerate() {
                out[i].weights = (0..jobs[i].weights.len()).map(|k| got[k * size + slot]).collect();
                out[i].error = errors[slot];
            }
            Ok(Some(out))
        }
    }
}

pub use runner::Gpu;
