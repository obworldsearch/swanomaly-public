// The GPU side of mined training for SPA-02 (ADR 0129): ONE kernel, compiled to a fat binary (`tools/build-train-gpu.sh`) that the miner loads through
// the CUDA *driver* API (nvcuda.dll on Windows, libcuda.so on Linux). It contains device code only: no CUDA toolkit and no compiler is needed on the miner's
// machine, only the NVIDIA driver, and the same file serves Windows and Linux (SASS for sm_75..120 plus PTX that the driver compiles for newer cards).
//
//   swn_train_spa02_kernel(seeds: 32 bytes x n, n, features: n x 8 int32 (Q16), labels: n bytes (0 or 1))      one thread per run
//
// Nothing else is computed here: the gradient and the leaf are built on the CPU from these numbers, exactly as the committee members recompute them.
#include <stdint.h>
#include "train_spa02.cuh"

extern "C" __global__ void swn_train_spa02_kernel(const uint8_t* seeds, uint32_t n, int32_t* features, uint8_t* labels) {
    uint32_t tid = blockIdx.x * blockDim.x + threadIdx.x;
    uint32_t stride = gridDim.x * blockDim.x;
    for (uint32_t i = tid; i < n; i += stride)
        spa02_train::example(seeds + 32ull * i, features + (size_t)spa02_train::DIM * i, labels + i);
}
