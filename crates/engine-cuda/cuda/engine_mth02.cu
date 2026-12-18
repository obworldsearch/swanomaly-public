// MTH02 CUDA backend of the table engine library (the table's engine crate, feature "cuda"): see swn_launch.cuh.
#include "mth02.cuh"
#include "swn_launch.cuh"

struct Mth02Sim {
    static constexpr size_t SCRATCH_BYTES = 0;
    static constexpr size_t MAX_THREADS = 1u << 20;
    static constexpr const char* AUX_TAG = "swanomaly/mth-02/v1/state";
    __device__ static void run(const uint8_t* seed, const SwnKeys& keys, uint8_t* digest, int64_t* s, uint8_t* scratch) { mth02::run(seed, keys, digest, s, scratch); }
};
SWN_CUDA_TABLE(Mth02Sim)
