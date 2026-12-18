// GEO08 CUDA backend of the table engine library (the table's engine crate, feature "cuda"): see swn_launch.cuh.
#include "geo08.cuh"
#include "swn_launch.cuh"

struct Geo08Sim {
    static constexpr size_t SCRATCH_BYTES = 65536;
    static constexpr size_t MAX_THREADS = 16384;
    static constexpr const char* AUX_TAG = nullptr;
    __device__ static void run(const uint8_t* seed, const SwnKeys& keys, uint8_t* digest, int64_t* s, uint8_t* scratch) { geo08::run(seed, keys, digest, s, scratch); }
};
SWN_CUDA_TABLE(Geo08Sim)
