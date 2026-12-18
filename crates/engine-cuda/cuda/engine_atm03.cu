// ATM03 CUDA backend of the table engine library (the table engine crate, feature "cuda"): see swn_launch.cuh.
// Block-per-attempt: 64 cooperating threads per attempt, 512 attempts in flight (an internal working paper).
#include "atm03.cuh"
#include "swn_launch.cuh"

struct Atm03Sim {
    static constexpr size_t SCRATCH_BYTES = atm03::BLOCK_SCRATCH / atm03::NT;
    static constexpr size_t MAX_THREADS = 512 * atm03::NT;
    static constexpr const char* AUX_TAG = nullptr;
    __device__ static void run_block(const uint8_t* seed, const SwnKeys& keys, uint8_t* digest, int64_t* s, uint8_t* scratch) { atm03::run_block(seed, keys, digest, s, scratch); }
};
SWN_CUDA_TABLE_BLOCK(Atm03Sim)
