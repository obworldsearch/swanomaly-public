//! Compute threads run below everything else on the machine, mining included.

/// Lowers the priority of the calling thread. On macOS nothing is done (`nice` there lowers the whole process, the miner too): the
/// thread limit alone protects mining.
pub fn lower_this_thread() {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetCurrentThread() -> *mut core::ffi::c_void;
            fn SetThreadPriority(thread: *mut core::ffi::c_void, priority: i32) -> i32;
        }
        const THREAD_PRIORITY_IDLE: i32 = -15;
        // SAFETY: both functions take no pointer of ours; the pseudo handle of the current thread is always valid.
        unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_IDLE) };
    }
    #[cfg(target_os = "linux")]
    {
        unsafe extern "C" {
            fn nice(increment: core::ffi::c_int) -> core::ffi::c_int;
        }
        // SAFETY: no pointer is involved; on Linux the niceness is per thread.
        unsafe { nice(19) };
    }
}
