//! Thin, safe wrappers over the entry points of the CUDA driver API that the engine libraries and mined training use (`cuda.h`; the `_v2` names are the exported ones).

use std::ffi::{CStr, c_char, c_void};
use std::sync::Arc;

#[cfg(windows)]
const DRIVER: &str = "nvcuda.dll";
#[cfg(not(windows))]
const DRIVER: &str = "libcuda.so.1";

/// `LoadLibraryExW` flags for the driver on Windows: `LOAD_LIBRARY_SEARCH_SYSTEM32` only (0x0800). The bare name `nvcuda.dll` is then looked
/// for in the system directory and nowhere else: not next to the program, not in the current directory, not on `PATH`, where a planted
/// file would be loaded in place of the driver (review 2026-12-19, L-2). Plain numbers, so that they can be checked on every platform; on
/// Windows a compile-time check below ties them to the names `libloading` gives them.
pub const WINDOWS_DRIVER_LOAD_FLAGS: u32 = 0x0000_0800;

#[cfg(windows)]
const _: () = assert!(WINDOWS_DRIVER_LOAD_FLAGS == libloading::os::windows::LOAD_LIBRARY_SEARCH_SYSTEM32);

/// Opens the driver library: the system directory only on Windows, the loader's normal rules elsewhere (`libcuda.so.1` comes from the
/// driver package through the system's library path).
fn open_driver() -> Result<libloading::Library, libloading::Error> {
    #[cfg(windows)]
    {
        // SAFETY: loading runs the driver library's initialisers; it is the NVIDIA driver installed in the system directory.
        unsafe { libloading::os::windows::Library::load_with_flags(DRIVER, WINDOWS_DRIVER_LOAD_FLAGS) }.map(Into::into)
    }
    #[cfg(not(windows))]
    {
        // SAFETY: loading runs the driver library's initialisers; it is the NVIDIA driver installed on this machine.
        unsafe { libloading::Library::new(DRIVER) }
    }
}

type CuResult = i32;
type Handle = *mut c_void;

/// A device pointer.
pub type CuPtr = u64;

/// Why the card could not be used.
#[derive(Debug, thiserror::Error)]
pub enum DriverError {
    /// The NVIDIA driver library could not be loaded or an entry point is missing.
    #[error("cannot load the NVIDIA driver: {0}")]
    Library(#[from] libloading::Error),
    /// The driver sees no CUDA device, or not this one.
    #[error("no CUDA device {0}")]
    NoDevice(u32),
    /// A driver call failed (its `CUresult`).
    #[error("the CUDA driver refused a call (status {0})")]
    Driver(i32),
}

fn check(rc: CuResult) -> Result<(), DriverError> {
    if rc == 0 { Ok(()) } else { Err(DriverError::Driver(rc)) }
}

/// The driver entry points used.
struct Api {
    device_get_count: unsafe extern "C" fn(*mut i32) -> CuResult,
    device_get: unsafe extern "C" fn(*mut i32, i32) -> CuResult,
    primary_retain: unsafe extern "C" fn(*mut Handle, i32) -> CuResult,
    primary_release: unsafe extern "C" fn(i32) -> CuResult,
    ctx_set_current: unsafe extern "C" fn(Handle) -> CuResult,
    ctx_synchronize: unsafe extern "C" fn() -> CuResult,
    module_load_data: unsafe extern "C" fn(*mut Handle, *const c_void) -> CuResult,
    module_unload: unsafe extern "C" fn(Handle) -> CuResult,
    module_get_function: unsafe extern "C" fn(*mut Handle, Handle, *const c_char) -> CuResult,
    module_get_global: unsafe extern "C" fn(*mut CuPtr, *mut usize, Handle, *const c_char) -> CuResult,
    mem_alloc: unsafe extern "C" fn(*mut CuPtr, usize) -> CuResult,
    mem_free: unsafe extern "C" fn(CuPtr) -> CuResult,
    memcpy_htod: unsafe extern "C" fn(CuPtr, *const c_void, usize) -> CuResult,
    memcpy_dtoh: unsafe extern "C" fn(*mut c_void, CuPtr, usize) -> CuResult,
    launch: unsafe extern "C" fn(
        Handle,
        u32,
        u32,
        u32,
        u32,
        u32,
        u32,
        u32,
        Handle,
        *mut *mut c_void,
        *mut *mut c_void,
    ) -> CuResult,
}

/// Reads one entry point of the driver library as a function pointer of type `F`.
///
/// # Safety
/// `F` must be the exact signature of the exported symbol `name`.
unsafe fn symbol<F: Copy>(library: &libloading::Library, name: &[u8]) -> Result<F, libloading::Error> {
    // SAFETY: the caller guarantees the signature; the pointer is copied out and stays valid while `library` is loaded (it outlives the `Api`).
    Ok(unsafe { *library.get::<F>(name)? })
}

/// The loaded NVIDIA driver library, initialised (`cuInit`).
pub struct Driver {
    api: Api,
    // Last field: the entry points above stay valid as long as the driver exists.
    _library: libloading::Library,
}

// SAFETY: the driver API is thread-safe and a `Driver` holds only function pointers into a library that stays loaded.
unsafe impl Send for Driver {}
// SAFETY: as above; every method takes `&self` and the struct has no mutable state.
unsafe impl Sync for Driver {}

impl Driver {
    /// Loads the driver library and initialises it. Fails (it never aborts) when there is no NVIDIA driver, an entry point is missing or `cuInit` refuses.
    ///
    /// # Errors
    /// [`DriverError`] if the driver does not load or does not initialise.
    pub fn load() -> Result<Arc<Driver>, DriverError> {
        let library = open_driver()?;
        // SAFETY: every signature below is the one of the driver API in `cuda.h`.
        let api = unsafe {
            Api {
                device_get_count: symbol(&library, b"cuDeviceGetCount")?,
                device_get: symbol(&library, b"cuDeviceGet")?,
                primary_retain: symbol(&library, b"cuDevicePrimaryCtxRetain")?,
                primary_release: symbol(&library, b"cuDevicePrimaryCtxRelease_v2")?,
                ctx_set_current: symbol(&library, b"cuCtxSetCurrent")?,
                ctx_synchronize: symbol(&library, b"cuCtxSynchronize")?,
                module_load_data: symbol(&library, b"cuModuleLoadData")?,
                module_unload: symbol(&library, b"cuModuleUnload")?,
                module_get_function: symbol(&library, b"cuModuleGetFunction")?,
                module_get_global: symbol(&library, b"cuModuleGetGlobal_v2")?,
                mem_alloc: symbol(&library, b"cuMemAlloc_v2")?,
                mem_free: symbol(&library, b"cuMemFree_v2")?,
                memcpy_htod: symbol(&library, b"cuMemcpyHtoD_v2")?,
                memcpy_dtoh: symbol(&library, b"cuMemcpyDtoH_v2")?,
                launch: symbol(&library, b"cuLaunchKernel")?,
            }
        };
        let init: unsafe extern "C" fn(u32) -> CuResult =
            // SAFETY: `cuInit` takes the flags (0) and returns a status.
            unsafe { symbol(&library, b"cuInit")? };
        // SAFETY: `cuInit(0)` is the documented first call of the driver API.
        check(unsafe { init(0) })?;
        Ok(Arc::new(Driver { api, _library: library }))
    }

    /// The number of CUDA devices.
    ///
    /// # Errors
    /// [`DriverError::Driver`] if the driver refuses the call.
    pub fn device_count(&self) -> Result<u32, DriverError> {
        let mut count = 0i32;
        // SAFETY: `count` is a valid out pointer.
        check(unsafe { (self.api.device_get_count)(&raw mut count) })?;
        Ok(u32::try_from(count).unwrap_or(0))
    }
}

/// A function (kernel) of a loaded [`Module`].
#[derive(Clone, Copy, Debug)]
pub struct Function(Handle);

// SAFETY: a `CUfunction` is an opaque driver handle that may be used from any thread (the launch binds the context).
unsafe impl Send for Function {}
// SAFETY: as above.
unsafe impl Sync for Function {}

/// A fat binary loaded on one CUDA device, with the (primary, shared) context of that device. Methods that touch device memory or launch work need the context bound to the
/// calling thread: call [`Module::bind`] first (a [`Module`] is `Send + Sync`; threads are not tied to a context).
pub struct Module {
    driver: Arc<Driver>,
    device: i32,
    context: Handle,
    binary: Handle,
}

// SAFETY: the handles are opaque driver objects; the driver API is thread-safe and the caller binds the context to its thread before use.
unsafe impl Send for Module {}
// SAFETY: as above; the methods take `&self` and keep no mutable state.
unsafe impl Sync for Module {}

impl std::fmt::Debug for Module {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Module").field("device", &self.device).finish_non_exhaustive()
    }
}

impl Module {
    /// Retains the primary context of CUDA device `device` (0-based), binds it to the calling thread and loads the fat binary `image` onto it.
    ///
    /// # Errors
    /// [`DriverError`] if the device is absent or the driver refuses the context or the binary.
    pub fn load(driver: &Arc<Driver>, device: u32, image: &[u8]) -> Result<Module, DriverError> {
        let api = &driver.api;
        let wanted = i32::try_from(device).map_err(|_| DriverError::NoDevice(device))?;
        if device >= driver.device_count()? {
            return Err(DriverError::NoDevice(device));
        }
        let mut ordinal = 0i32;
        // SAFETY: `ordinal` is a valid out pointer and `wanted` is below the device count.
        check(unsafe { (api.device_get)(&raw mut ordinal, wanted) })?;
        let mut context: Handle = std::ptr::null_mut();
        // SAFETY: `context` is a valid out pointer; the primary context is shared with the other users of the card in this process.
        check(unsafe { (api.primary_retain)(&raw mut context, ordinal) })?;
        // SAFETY: `context` was just returned by the driver.
        if let Err(e) = check(unsafe { (api.ctx_set_current)(context) }) {
            // SAFETY: releases the context retained above.
            unsafe { (api.primary_release)(ordinal) };
            return Err(e);
        }
        // The driver wants the image 8-byte aligned (an embedded `&[u8]` is not) and, for a PTX text, NUL-terminated.
        let mut aligned = vec![0u64; image.len() / 8 + 2];
        // SAFETY: `aligned` has at least `image.len() + 1` bytes (a `u64` buffer is read and written as bytes), and it does not overlap `image`.
        unsafe { std::ptr::copy_nonoverlapping(image.as_ptr(), aligned.as_mut_ptr().cast::<u8>(), image.len()) };
        let mut binary: Handle = std::ptr::null_mut();
        // SAFETY: `aligned` holds a fat binary produced by nvcc and lives through the call; `module` is a valid out pointer.
        let loaded = check(unsafe { (api.module_load_data)(&raw mut binary, aligned.as_ptr().cast()) });
        if let Err(e) = loaded {
            // SAFETY: releases the context retained above.
            unsafe { (api.primary_release)(ordinal) };
            return Err(e);
        }
        Ok(Module { driver: Arc::clone(driver), device: ordinal, context, binary })
    }

    /// Binds the context of this module's device to the calling thread.
    ///
    /// # Errors
    /// [`DriverError::Driver`] if the driver refuses.
    pub fn bind(&self) -> Result<(), DriverError> {
        // SAFETY: `context` is the primary context retained in `load`, still held.
        check(unsafe { (self.driver.api.ctx_set_current)(self.context) })
    }

    /// The function `name` of the binary.
    ///
    /// # Errors
    /// [`DriverError::Driver`] if the binary has no such function.
    pub fn function(&self, name: &CStr) -> Result<Function, DriverError> {
        let mut function: Handle = std::ptr::null_mut();
        // SAFETY: `binary` holds the loaded binary, `name` is NUL-terminated and `function` is a valid out pointer.
        check(unsafe { (self.driver.api.module_get_function)(&raw mut function, self.binary, name.as_ptr()) })?;
        Ok(Function(function))
    }

    /// The value of the `__device__` global `name` (a `u64`) of the binary, read from the device. Needs the context bound ([`Module::bind`]).
    ///
    /// # Errors
    /// [`DriverError::Driver`] if the binary has no such global, or if it is smaller than 8 bytes.
    pub fn global_u64(&self, name: &CStr) -> Result<u64, DriverError> {
        let (mut address, mut size): (CuPtr, usize) = (0, 0);
        // SAFETY: `binary` holds the loaded binary, `name` is NUL-terminated and both out pointers are valid.
        check(unsafe {
            (self.driver.api.module_get_global)(&raw mut address, &raw mut size, self.binary, name.as_ptr())
        })?;
        if size < 8 {
            return Err(DriverError::Driver(-1));
        }
        let mut bytes = [0u8; 8];
        self.copy_to_host(&mut bytes, address)?;
        Ok(u64::from_ne_bytes(bytes))
    }

    /// Allocates `bytes` of device memory. Needs the context bound.
    ///
    /// # Errors
    /// [`DriverError::Driver`] if the card is out of memory.
    pub fn alloc(&self, bytes: usize) -> Result<CuPtr, DriverError> {
        let mut ptr: CuPtr = 0;
        // SAFETY: `ptr` is a valid out pointer.
        check(unsafe { (self.driver.api.mem_alloc)(&raw mut ptr, bytes) })?;
        Ok(ptr)
    }

    /// Frees a device buffer from [`Module::alloc`] (a null pointer is ignored). Needs the context bound.
    pub fn free(&self, ptr: CuPtr) {
        if ptr != 0 {
            // SAFETY: the pointer was returned by `alloc` and the caller frees it once; the driver reports a bad pointer as a status, not as undefined behaviour.
            unsafe { (self.driver.api.mem_free)(ptr) };
        }
    }

    /// Copies `src` to the device buffer at `dst` (the driver checks the range). Needs the context bound.
    ///
    /// # Errors
    /// [`DriverError::Driver`] if the driver refuses the copy.
    pub fn copy_to_device(&self, dst: CuPtr, src: &[u8]) -> Result<(), DriverError> {
        // SAFETY: `src` is a live host buffer of `src.len()` bytes; the device range is checked by the driver.
        check(unsafe { (self.driver.api.memcpy_htod)(dst, src.as_ptr().cast(), src.len()) })
    }

    /// Fills `dst` from the device buffer at `src` (the driver checks the range). Needs the context bound.
    ///
    /// # Errors
    /// [`DriverError::Driver`] if the driver refuses the copy.
    pub fn copy_to_host(&self, dst: &mut [u8], src: CuPtr) -> Result<(), DriverError> {
        // SAFETY: `dst` is a live host buffer of `dst.len()` bytes; the device range is checked by the driver.
        check(unsafe { (self.driver.api.memcpy_dtoh)(dst.as_mut_ptr().cast(), src, dst.len()) })
    }

    /// Launches `function` on a grid of `blocks` blocks of `threads` threads (one dimension), asynchronously. Needs the context bound; wait with [`Module::synchronize`].
    ///
    /// # Safety
    /// `params` must hold one pointer per kernel parameter, each to a value of the parameter's exact type, alive until the kernel has finished
    /// ([`Module::synchronize`]), and the pointer parameters must be device pointers valid for what the kernel does with them.
    pub unsafe fn launch(
        &self,
        function: Function,
        blocks: u32,
        threads: u32,
        params: &mut [*mut c_void],
    ) -> Result<(), DriverError> {
        // SAFETY: the caller guarantees the parameters; the extra (null) options are unused.
        check(unsafe {
            (self.driver.api.launch)(
                function.0,
                blocks,
                1,
                1,
                threads,
                1,
                1,
                0,
                std::ptr::null_mut(),
                params.as_mut_ptr(),
                std::ptr::null_mut(),
            )
        })
    }

    /// Waits for the work queued on the context bound to the calling thread.
    ///
    /// # Errors
    /// [`DriverError::Driver`] if a kernel failed.
    pub fn synchronize(&self) -> Result<(), DriverError> {
        // SAFETY: waits for the kernel on the context bound to this thread by the caller.
        check(unsafe { (self.driver.api.ctx_synchronize)() })
    }
}

impl Drop for Module {
    fn drop(&mut self) {
        let api = &self.driver.api;
        // SAFETY: the handles were obtained in `load` and are released once; the driver library is still loaded (`driver` is dropped after this body).
        unsafe {
            (api.ctx_set_current)(self.context);
            (api.module_unload)(self.binary);
            (api.primary_release)(self.device);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Review 2026-12-19, L-2: on Windows the driver is looked for in the system directory only (`LOAD_LIBRARY_SEARCH_SYSTEM32`): not in
    /// the current directory, not next to the program, not on `PATH`. Flags 0 would be the default search order.
    #[test]
    fn the_windows_driver_is_loaded_from_the_system_directory_only() {
        assert_eq!(WINDOWS_DRIVER_LOAD_FLAGS, 0x0000_0800);
    }

    /// A machine without the NVIDIA driver is an error to report, never a crash.
    #[test]
    fn a_missing_driver_is_an_error() {
        if open_driver().is_err() {
            assert!(Driver::load().is_err());
        }
    }
}
