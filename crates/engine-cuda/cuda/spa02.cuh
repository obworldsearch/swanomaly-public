// SPA-02 v1 on the GPU: orbital-debris cascade (Kessler), Poisson collisions per shell and event type on 36 shells over 2,048 steps (tables/spa-02/v1), bit for bit with the
// Rust reference. Computes the trace digest D and S = collisions + min(N(T)/N(0), 65,535)/65,536. Time-sum and quarter statistics (descriptor only) are not computed.
#pragma once
#include "swn_prng.cuh"
#include "swn_blake3.cuh"
#include "spa02_constants.cuh"
#include "spa02_initial.cuh"

namespace spa02 {

constexpr int SHELLS = 36, STEPS = 2048, CHECKPOINTS = 64, CHECKPOINT_EVERY = STEPS / CHECKPOINTS, EVENTS = 8, POISSON_CAP = 15;
__device__ __constant__ int EVENT_PAIR[EVENTS] = {0, 1, 1, 2, 2, 3, 4, 5};
__device__ __constant__ bool EVENT_CATASTROPHIC[EVENTS] = {true, true, false, true, false, true, true, true};
constexpr int64_t ONE = (int64_t)1 << 32;
constexpr u128 MEAN_CAP = (u128)UINT64_MAX;

// e^(-mean) for mean in Q0.64 below 1, as Q0.64 (alternating series, early exit when a term vanishes).
__device__ u128 exp_neg(u128 mean) {
    u128 one = (u128)1 << 64;
    i128 sum = (i128)one;
    u128 term = one;
    u128 i = 1;
    while (term > 0 && i < 40) {
        term = ((term * mean) >> 64) / i;
        if (i % 2 == 0) sum += (i128)term; else sum -= (i128)term;
        i++;
    }
    return sum > 0 ? (u128)sum : 0;
}

__device__ uint32_t poisson(u128 mean, SwnPrng* prng) {
    u128 hi = swn_next_u32(prng);
    u128 lo = swn_next_u32(prng);
    u128 u = (hi << 32) | lo;
    u128 p = exp_neg(mean);
    u128 cum = p;
    uint32_t k = 0;
    while (u >= cum && k < POISSON_CAP) {
        k++;
        p = ((p * mean) >> 64) / (u128)k;
        cum += p;
    }
    return k;
}

// coeff x Q_i x Q_j, Q in Q32.32 raw, as Q0.64 capped at 2^64 - 1 (exact overflow check of the 128-bit product).
__device__ u128 mean_q64(uint64_t coeff, int64_t qi_, int64_t qj_) {
    u128 qi = qi_ > 0 ? (u128)(uint64_t)qi_ : 0, qj = qj_ > 0 ? (u128)(uint64_t)qj_ : 0;
    u128 a = ((u128)coeff * qi) >> 32;
    u128 ah = a >> 64, al = a & (u128)UINT64_MAX;
    u128 hp = ah * qj;  // < 2^126
    if ((hp >> 64) != 0) return MEAN_CAP;
    u128 lp = al * qj;
    u128 p = (hp << 64) + lp;
    if (p < lp) return MEAN_CAP;
    u128 r = p >> 32;
    return r < MEAN_CAP ? r : MEAN_CAP;
}

SWN_HD int64_t mul_q32(int64_t v, uint64_t f) { return (int64_t)(((i128)v * (i128)f) >> 32); }

SWN_HD uint32_t whole(int64_t v) {
    int64_t w = v >> 32;
    return (w < 0 || w > (int64_t)UINT32_MAX) ? UINT32_MAX : (uint32_t)w;
}

SWN_HD void put32(uint8_t* b, int& o, uint32_t v) { for (int i = 0; i < 4; i++) b[o++] = (uint8_t)(v >> (8 * i)); }

__device__ void run(const uint8_t* seed, const SwnKeys& keys, uint8_t* digest, int64_t* s_out, uint8_t* scratch) {
    SwnPrng prng;
    swn_prng_init(&prng, seed, 1);
    int64_t pop[SHELLS][3];
    for (int h = 0; h < SHELLS; h++)
        for (int c = 0; c < 3; c++) pop[h][c] = SPA02_INITIAL[h * SPA02_INITIAL_COLS + c];
    int64_t debris_start = 0;
    for (int h = 0; h < SHELLS; h++) debris_start += pop[h][2];
    int64_t debris_end = debris_start;
    uint32_t catastrophic = 0, disabling = 0;
    uint16_t per_shell[SHELLS];
    for (int h = 0; h < SHELLS; h++) per_shell[h] = 0;
    B3Hasher hh;
    b3_init(&hh, keys.trace, B3_DERIVE_KEY_MATERIAL);
    for (int step = 0; step < STEPS; step++) {
        int64_t start[SHELLS][3];
        int64_t delta[SHELLS][3];
        for (int h = 0; h < SHELLS; h++)
            for (int c = 0; c < 3; c++) { start[h][c] = pop[h][c]; delta[h][c] = 0; }
        for (int h = 0; h < SHELLS; h++) {
            int64_t s = start[h][0], d = start[h][1], n = start[h][2];
            int64_t qa[EVENTS] = {s, s, s, s, s, d, d, n};
            int64_t qb[EVENTS] = {s - ONE > 0 ? s - ONE : 0, d, d, n, n, d - ONE > 0 ? d - ONE : 0, n, n - ONE > 0 ? n - ONE : 0};
            for (int e = 0; e < EVENTS; e++) {
                uint32_t k = poisson(mean_q64(SPA02_EVENT_COEFF_Q64[h * SPA02_EVENT_COEFF_Q64_COLS + e], qa[e], qb[e]), &prng);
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
                uint32_t ps = (uint32_t)per_shell[h] + k;
                per_shell[h] = ps > 65535 ? 65535 : (uint16_t)ps;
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
        int64_t debris = 0;
        for (int h = 0; h < SHELLS; h++) debris += pop[h][2];
        debris_end = debris;
        int done = step + 1;
        if (done % CHECKPOINT_EVERY == 0) {
            int busy = 0;
            for (int h = 1; h < SHELLS; h++) if (per_shell[h] > per_shell[busy]) busy = h;
            int64_t t0 = 0, t1 = 0, t2 = 0;
            for (int h = 0; h < SHELLS; h++) { t0 += pop[h][0]; t1 += pop[h][1]; t2 += pop[h][2]; }
            uint8_t cp[24];
            int o = 0;
            cp[o++] = (uint8_t)(done / CHECKPOINT_EVERY - 1);
            cp[o++] = (uint8_t)done; cp[o++] = (uint8_t)((uint16_t)done >> 8);
            put32(cp, o, whole(t0));
            put32(cp, o, whole(t1));
            put32(cp, o, whole(t2));
            uint16_t cat16 = catastrophic > 65535 ? 65535 : (uint16_t)catastrophic;
            uint16_t dis16 = disabling > 65535 ? 65535 : (uint16_t)disabling;
            cp[o++] = (uint8_t)cat16; cp[o++] = (uint8_t)(cat16 >> 8);
            cp[o++] = (uint8_t)dis16; cp[o++] = (uint8_t)(dis16 >> 8);
            cp[o++] = (uint8_t)busy;
            put32(cp, o, whole(pop[busy][2]));
            b3_update(&hh, cp, 24);
        }
    }
    b3_finalize(&hh, digest);
    fx growth = debris_start <= 0 ? 0 : fx_div(debris_end, debris_start);
    fx frac = fx_div_int(fx_min(growth, fx_from_int(65535)), 65536);
    *s_out = (((int64_t)(catastrophic + disabling)) << 32) + frac;
}

}  // namespace spa02
