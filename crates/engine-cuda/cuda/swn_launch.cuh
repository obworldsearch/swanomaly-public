// Device side of a table's engine library (crates/engine-cuda): one thread per attempt; `Sim::run(seed, keys, digest, &s, scratch)` is the table's device simulation.
//
// Each tools/build-cuda-fatbins.sh output (`out/<name>.fatbin`) is DEVICE CODE ONLY, loaded by the engine library through the CUDA *driver* API
// (nvcuda.dll on Windows, libcuda.so.1 on Linux): no CUDA toolkit on the build or run machine, one file for both systems. Its stable ABI, defined by
// SWN_CUDA_TABLE(Sim) below, is read by crates/engine-cuda-driver/src/table.rs:
//
//   extern "C" __global__ void swn_kernel(const uint8_t* seeds, uint32_t n, uint8_t* digests, int64_t* s_out, SwnKeys keys, uint8_t* scratch)
//       the grid-stride kernel; `keys` is a 64-byte struct passed BY VALUE (the driver API copies a struct parameter from the pointer given in kernelParams, and the
//       compiler reads it from the parameter bank: same code and registers as the former runtime-API launcher, whereas a pointer costs ~20 registers on PHY-12);
//       `scratch` is a device pointer, null when the table needs none
//   extern "C" __global__ void swn_keys_kernel(SwnKeys* out)
//       one thread: the two derive_key context keys (trace tag and the table's AUX_TAG), computed once per module on the device (the host reads the 64 bytes back
//       and passes them as `keys`), so that the host does not re-implement BLAKE3
//   extern "C" __device__ uint64_t swn_scratch_bytes, swn_max_threads
//       Sim::SCRATCH_BYTES (per thread) and Sim::MAX_THREADS (attempts in flight at once), read with cuModuleGetGlobal
//
// Grid-stride loop: a table with big per-attempt state (Sim::SCRATCH_BYTES) runs at most Sim::MAX_THREADS attempts at once, each thread owning a slice of the scratch buffer.
// A table whose attempt exceeds its scratch reports it by writing s = INT64_MIN: the engine library then computes that attempt on the CPU.
#pragma once
#include <stdint.h>
#include "swn_blake3.cuh"

template <typename Sim>
__device__ __forceinline__ void swn_grid_loop(const uint8_t* seeds, uint32_t n, uint8_t* digests, int64_t* s_out, const SwnKeys& keys, uint8_t* scratch) {
    uint32_t tid = blockIdx.x * blockDim.x + threadIdx.x;
    uint32_t stride = gridDim.x * blockDim.x;
    uint8_t* mine = scratch ? scratch + (size_t)tid * Sim::SCRATCH_BYTES : nullptr;
    for (uint32_t i = tid; i < n; i += stride) Sim::run(seeds + 32ull * i, keys, digests + 32ull * i, s_out + i, mine);
}

// By-value variant, launched with <<<>>> by the runtime-API test harness (swn_host_launch.cuh).
template <typename Sim>
__global__ void swn_kernel_tpl(const uint8_t* seeds, uint32_t n, uint8_t* digests, int64_t* s_out, SwnKeys keys, uint8_t* scratch) {
    swn_grid_loop<Sim>(seeds, n, digests, s_out, keys, scratch);
}

template <typename Sim>
__device__ __forceinline__ void swn_compute_keys(SwnKeys* out) {
    b3_context_key("swanomaly/v1/trace", out->trace);
    for (int i = 0; i < 8; i++) out->aux[i] = 0;
    if (Sim::AUX_TAG != nullptr) b3_context_key(Sim::AUX_TAG, out->aux);
}

// The stable entry points of a table's fat binary (see the header comment).
#define SWN_CUDA_TABLE(SIM)                                                                                                                    \
    extern "C" __global__ void swn_kernel(const uint8_t* seeds, uint32_t n, uint8_t* digests, int64_t* s_out, SwnKeys keys, uint8_t* scratch) { \
        swn_grid_loop<SIM>(seeds, n, digests, s_out, keys, scratch);                                                                           \
    }                                                                                                                                          \
    extern "C" __global__ void swn_keys_kernel(SwnKeys* out) { swn_compute_keys<SIM>(out); }                                                   \
    extern "C" {                                                                                                                               \
    __device__ uint64_t swn_scratch_bytes = SIM::SCRATCH_BYTES;                                                                                \
    __device__ uint64_t swn_max_threads = SIM::MAX_THREADS;                                                                                    \
    }

// Block-per-attempt variant (ATM-03): the same stable ABI, but block b of the grid runs attempts b, b + gridDim.x, ... with ALL its threads cooperating in
// `Sim::run_block(seed, keys, digest, s_out, block_scratch)` (the host launches 64 threads per block). Each block owns the contiguous scratch of its 64 "threads"
// (64 x Sim::SCRATCH_BYTES), and `Sim::MAX_THREADS` is 64 times the number of attempts in flight. A launch whose block size is not 64 is reported as failed
// (s = INT64_MIN) by `run_block`, so that the engine library computes the attempts on the CPU.
#define SWN_CUDA_TABLE_BLOCK(SIM)                                                                                                              \
    extern "C" __global__ void swn_kernel(const uint8_t* seeds, uint32_t n, uint8_t* digests, int64_t* s_out, SwnKeys keys, uint8_t* scratch) { \
        uint8_t* mine = scratch + (size_t)blockIdx.x * blockDim.x * SIM::SCRATCH_BYTES;                                                        \
        for (uint32_t i = blockIdx.x; i < n; i += gridDim.x) {                                                                                 \
            SIM::run_block(seeds + 32ull * i, keys, digests + 32ull * i, s_out + i, mine);                                                     \
            __syncthreads();                                                                                                                   \
        }                                                                                                                                      \
    }                                                                                                                                          \
    extern "C" __global__ void swn_keys_kernel(SwnKeys* out) { swn_compute_keys<SIM>(out); }                                                   \
    extern "C" {                                                                                                                               \
    __device__ uint64_t swn_scratch_bytes = SIM::SCRATCH_BYTES;                                                                                \
    __device__ uint64_t swn_max_threads = SIM::MAX_THREADS;                                                                                    \
    }
