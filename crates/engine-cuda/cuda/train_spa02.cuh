// Mined training on the GPU (ADR 0129): the learning example of SPA-02 for one seed. The same simulation as spa02.cuh (nothing is hashed here, the trace
// digest is the mining engine's job), stopped at step 1,024 to read the eight features and run on to step 2,048 for the label. Bit for bit with the Rust task
// `swanomaly-mined-train/src/spa02_task.rs` (features, Q16 integers) and with `table_spa_02_v1` (the state): the miner's leaf is built on the CPU from
// these numbers, and the two committee members recompute it on the CPU, so any difference is a rejected unit.
#pragma once
#include "spa02.cuh"

namespace spa02_train {

using namespace spa02;

constexpr int AT_STEP = 1024, DIM = 8;
constexpr uint32_t LEVEL = 24;
constexpr int64_t Q16 = 1 << 16;

// i32::try_from(v).unwrap_or(0)
SWN_HD int32_t i32_or_zero(i128 v) { return (v > (i128)INT32_MAX || v < (i128)INT32_MIN) ? 0 : (int32_t)v; }

// (raw / (norm * 2^16)) clamped to the i32 range; raw is Q32.32, truncating division toward zero as in Rust.
SWN_HD int32_t q16_ratio(i128 raw, int64_t norm) {
    i128 v = raw / ((i128)norm * (i128)65536);
    if (v > (i128)INT32_MAX) v = INT32_MAX;
    if (v < (i128)INT32_MIN) v = INT32_MIN;
    return (int32_t)v;
}

// One step of the cascade: Poisson collisions with the populations at the start of the step, then the Euler terms (spa02.cuh, without the trace).
__device__ void advance(int64_t (&pop)[SHELLS][3], uint32_t& catastrophic, uint32_t& disabling, SwnPrng* prng) {
    int64_t start[SHELLS][3];
    int64_t delta[SHELLS][3];
    for (int h = 0; h < SHELLS; h++)
        for (int c = 0; c < 3; c++) { start[h][c] = pop[h][c]; delta[h][c] = 0; }
    for (int h = 0; h < SHELLS; h++) {
        int64_t s = start[h][0], d = start[h][1], n = start[h][2];
        int64_t qa[EVENTS] = {s, s, s, s, s, d, d, n};
        int64_t qb[EVENTS] = {s - ONE > 0 ? s - ONE : 0, d, d, n, n, d - ONE > 0 ? d - ONE : 0, n, n - ONE > 0 ? n - ONE : 0};
        for (int e = 0; e < EVENTS; e++) {
            uint32_t k = poisson(mean_q64(SPA02_EVENT_COEFF_Q64[h * SPA02_EVENT_COEFF_Q64_COLS + e], qa[e], qb[e]), prng);
            if (k == 0) continue;
            int64_t kq = (int64_t)k << 32;
            int64_t frag = (int64_t)SPA02_FRAGMENTS[EVENT_PAIR[e]] * kq;
            switch (e) {
                case 0: delta[h][0] -= 2 * kq; delta[h][2] += frag; break;
                case 1: case 3: delta[h][0] -= kq; delta[h][2] += frag; break;
                case 2: case 4: delta[h][0] -= kq; delta[h][1] += kq; break;
                case 5: delta[h][1] -= 2 * kq; delta[h][2] += frag; break;
                case 6: delta[h][1] -= kq; delta[h][2] += frag; break;
                default: delta[h][2] += frag; break;
            }
            if (EVENT_CATASTROPHIC[e]) catastrophic += k; else disabling += k;
        }
    }
    for (int h = 0; h < SHELLS; h++)
        for (int c = 0; c < 3; c++) { int64_t v = pop[h][c] + delta[h][c]; pop[h][c] = v > 0 ? v : 0; }
    for (int h = 0; h < SHELLS; h++) {
        int64_t retire = mul_q32(pop[h][0], SPA02_RETIRE_Q32);
        pop[h][0] -= retire;
        pop[h][1] += mul_q32(retire, SPA02_FAIL_Q32);
    }
    for (int c = 1; c < 3; c++) {
        int col = (c == 2) ? 1 : 0;
        int64_t out[SHELLS];
        for (int h = 0; h < SHELLS; h++) out[h] = mul_q32(pop[h][c], SPA02_DRAG_Q32[h * SPA02_DRAG_Q32_COLS + col]);
        for (int h = 0; h < SHELLS; h++) {
            int64_t inflow = (h + 1 < SHELLS) ? out[h + 1] : 0;
            pop[h][c] = pop[h][c] - out[h] + inflow;
        }
    }
}

// The eight features at the checkpoint, as the Rust `features` of spa02_task.rs.
__device__ void features_at(const int64_t (&pop)[SHELLS][3], uint32_t collisions, uint32_t catastrophic, int32_t* f) {
    i128 debris = 0, satellites = 0, derelicts = 0, band = 0;
    for (int h = 0; h < SHELLS; h++) {
        satellites += (i128)pop[h][0];
        derelicts += (i128)pop[h][1];
        debris += (i128)pop[h][2];
    }
    for (int h = 14; h <= 15; h++) band += (i128)pop[h][2];
    f[0] = i32_or_zero((i128)((int64_t)AT_STEP * Q16 / 2048));
    f[1] = i32_or_zero((i128)((int64_t)collisions * Q16 / 30));
    f[2] = q16_ratio(debris, 22722);
    f[3] = q16_ratio(satellites, 9820);
    f[4] = q16_ratio(derelicts, 1383);
    f[5] = debris > 0 ? i32_or_zero(band * (i128)Q16 / debris) : 0;
    f[6] = i32_or_zero((i128)((int64_t)catastrophic * Q16 / 15));
    f[7] = (int32_t)Q16;
}

// The example of `seed`: eight features (Q16) read at step 1,024 and the label (the run ends with at least LEVEL collisions).
__device__ void example(const uint8_t* seed, int32_t* features, uint8_t* label) {
    SwnPrng prng;
    swn_prng_init(&prng, seed, 1);
    int64_t pop[SHELLS][3];
    for (int h = 0; h < SHELLS; h++)
        for (int c = 0; c < 3; c++) pop[h][c] = SPA02_INITIAL[h * SPA02_INITIAL_COLS + c];
    uint32_t catastrophic = 0, disabling = 0;
    for (int step = 0; step < STEPS; step++) {
        advance(pop, catastrophic, disabling, &prng);
        if (step + 1 == AT_STEP) features_at(pop, catastrophic + disabling, catastrophic, features);
    }
    *label = (catastrophic + disabling) >= LEVEL ? 1 : 0;
}

}  // namespace spa02_train
