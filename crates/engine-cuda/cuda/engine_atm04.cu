// ATM04 CUDA backend of the table engine library (the table's engine crate, feature "cuda"): see swn_launch.cuh.
#include "atm04.cuh"
#include "swn_launch.cuh"

struct Atm04Sim {
    static constexpr size_t SCRATCH_BYTES = 0;
    static constexpr size_t MAX_THREADS = 1u << 20;
    static constexpr const char* AUX_TAG = nullptr;
    __device__ static void run(const uint8_t* seed, const SwnKeys& keys, uint8_t* digest, int64_t* s, uint8_t* scratch) { atm04::run(seed, keys, digest, s, scratch); }
};
SWN_CUDA_TABLE(Atm04Sim)
