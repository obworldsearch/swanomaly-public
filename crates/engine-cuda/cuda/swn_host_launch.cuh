// Host-side launcher through the CUDA *runtime* API, kept for the bit-exactness and speed harness `test_table.cu` only (tools/test-cuda-table.sh).
// The engine libraries do not use it any more: they load the device-only fat binary of the table through the driver API (see swn_launch.cuh).
// Device buffers are kept per device between calls.
#pragma once
#include <cuda_runtime.h>
#include <stdio.h>
#include "swn_launch.cuh"

struct SwnDeviceBuffers {
    uint8_t* seeds = nullptr;
    uint8_t* digests = nullptr;
    int64_t* s = nullptr;
    uint32_t capacity = 0;
    uint8_t* scratch = nullptr;
    size_t scratch_bytes = 0;
};
static SwnDeviceBuffers g_swn_buffers[16];

static inline int swn_device_count() {
    int n = 0;
    if (cudaGetDeviceCount(&n) != cudaSuccess) return 0;
    return n;
}

// Runs a batch on CUDA device `device` (0-based). Returns 0 on success. Digests: 32 bytes per seed; s_out: the extreme S per seed.
template <typename Sim>
int swn_run_batch(int device, const uint8_t* seeds, uint32_t n, uint8_t* digests, int64_t* s_out, int threads_per_block = 64) {
    if (device < 0 || device >= 16) return 1;
    if (cudaSetDevice(device) != cudaSuccess) return 1;
    SwnDeviceBuffers& b = g_swn_buffers[device];
    if (b.capacity < n) {
        cudaFree(b.seeds); cudaFree(b.digests); cudaFree(b.s);
        b.seeds = nullptr; b.digests = nullptr; b.s = nullptr; b.capacity = 0;
        if (cudaMalloc(&b.seeds, 32ull * n) != cudaSuccess || cudaMalloc(&b.digests, 32ull * n) != cudaSuccess || cudaMalloc(&b.s, 8ull * n) != cudaSuccess) return 2;
        b.capacity = n;
    }
    SwnKeys keys;
    b3_context_key("swanomaly/v1/trace", keys.trace);
    for (int i = 0; i < 8; i++) keys.aux[i] = 0;
    if (Sim::AUX_TAG != nullptr) b3_context_key(Sim::AUX_TAG, keys.aux);
    if (cudaMemcpy(b.seeds, seeds, 32ull * n, cudaMemcpyHostToDevice) != cudaSuccess) return 3;
    uint32_t threads = n < Sim::MAX_THREADS ? n : (uint32_t)Sim::MAX_THREADS;
    uint32_t blocks = (threads + threads_per_block - 1) / threads_per_block;
    size_t need = (size_t)blocks * threads_per_block * Sim::SCRATCH_BYTES;
    if (need > 0 && b.scratch_bytes < need) {
        cudaFree(b.scratch);
        b.scratch = nullptr; b.scratch_bytes = 0;
        if (cudaMalloc(&b.scratch, need) != cudaSuccess) return 2;
        b.scratch_bytes = need;
    }
    swn_kernel_tpl<Sim><<<blocks, threads_per_block>>>(b.seeds, n, b.digests, b.s, keys, need > 0 ? b.scratch : nullptr);
    cudaError_t e = cudaGetLastError();
    if (e == cudaSuccess) e = cudaDeviceSynchronize();
    if (e != cudaSuccess) {
        fprintf(stderr, "cuda error: %s\n", cudaGetErrorString(e));
        return 4;
    }
    if (cudaMemcpy(digests, b.digests, 32ull * n, cudaMemcpyDeviceToHost) != cudaSuccess) return 5;
    if (cudaMemcpy(s_out, b.s, 8ull * n, cudaMemcpyDeviceToHost) != cudaSuccess) return 5;
    return 0;
}
