// CYB01 CUDA backend of the table engine library (the table engine crate, feature "cuda"): see swn_launch.cuh.
#include "cyb01.cuh"
#include "swn_launch.cuh"

struct Cyb01Sim {
    static constexpr size_t SCRATCH_BYTES = 1048576;
    static constexpr size_t MAX_THREADS = 1024;
    static constexpr const char* AUX_TAG = "swanomaly/v1/cyb-01/state";
    __device__ static void run(const uint8_t* seed, const SwnKeys& keys, uint8_t* digest, int64_t* s, uint8_t* scratch) { cyb01::run(seed, keys, digest, s, scratch); }
};
SWN_CUDA_TABLE(Cyb01Sim)
