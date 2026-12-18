// MTH-02 v1 on the GPU: cap sets in F_3^8 by one greedy pass over a Fisher-Yates order (tables/mth-02/v1), bit for bit with the Rust reference.
// The independent triple re-verification of the cap (a ModelAnomaly guard of the reference) is not repeated here: every hit is re-executed on the CPU.
#pragma once
#include "swn_prng.cuh"
#include "swn_blake3.cuh"
#include "mth02_constants.cuh"

namespace mth02 {

constexpr int SIZE = 6561, CHECKPOINTS = 64, CHECKPOINT_EVERY = 103, MAX_CAP = 1024, BITMAP_BYTES = (SIZE + 7) / 8;
constexpr const char* STATE_TAG = "swanomaly/mth-02/v1/state";

__device__ uint32_t below(SwnPrng* p, uint32_t n) {
    if (n == 0) return 0;
    uint32_t zone = UINT32_MAX - (UINT32_MAX - n + 1) % n;
    for (;;) {
        uint32_t w = swn_next_u32(p);
        if (w <= zone) return w % n;
    }
}

__device__ void masks_of(int p, uint8_t* m1, uint8_t* m2) {
    uint8_t a = 0, b = 0;
    int x = p;
    for (int i = 0; i < 8; i++) {
        int d = x % 3;
        if (d == 1) a |= (uint8_t)(1 << i);
        else if (d == 2) b |= (uint8_t)(1 << i);
        x /= 3;
    }
    *m1 = a;
    *m2 = b;
}

__device__ int third(uint8_t x1, uint8_t x2, uint8_t y1, uint8_t y2) {
    const uint8_t full = 0xFF;
    uint8_t x0 = full & ~(x1 | x2), y0 = full & ~(y1 | y2);
    uint8_t same = (x0 & y0) | (x1 & y1) | (x2 & y2);
    uint8_t z1 = (same & x1) | (full & ~same & ~x1 & ~y1);
    uint8_t z2 = (same & x2) | (full & ~same & ~x2 & ~y2);
    return (int)MTH02_WEIGHT[z1] + 2 * (int)MTH02_WEIGHT[z2];
}

__device__ void run(const uint8_t* seed, const SwnKeys& keys, uint8_t* digest, int64_t* s_out, uint8_t* scratch) {
    SwnPrng prng;
    swn_prng_init(&prng, seed, 1);
    uint16_t order[SIZE];
    for (int i = 0; i < SIZE; i++) order[i] = (uint16_t)i;
    for (int i = SIZE - 1; i >= 1; i--) {
        int j = (int)below(&prng, (uint32_t)(i + 1));
        uint16_t t = order[i]; order[i] = order[j]; order[j] = t;
    }
    uint8_t blocked[BITMAP_BYTES];
    for (int i = 0; i < BITMAP_BYTES; i++) blocked[i] = 0;
    uint16_t cap[MAX_CAP];
    uint8_t cap_m1[MAX_CAP], cap_m2[MAX_CAP];
    int cap_len = 0;
    B3Hasher h;
    b3_init(&h, keys.trace, B3_DERIVE_KEY_MATERIAL);
    for (int i = 0; i < SIZE; i++) {
        int p = order[i];
        bool is_blocked = (blocked[p >> 3] >> (p & 7)) & 1;
        if (!is_blocked) {
            uint8_t p1, p2;
            masks_of(p, &p1, &p2);
            for (int k = 0; k < cap_len; k++) {
                int z = third(p1, p2, cap_m1[k], cap_m2[k]);
                blocked[z >> 3] |= (uint8_t)(1 << (z & 7));
            }
            if (cap_len < MAX_CAP) {
                cap[cap_len] = (uint16_t)p;
                cap_m1[cap_len] = p1;
                cap_m2[cap_len] = p2;
            }
            cap_len++;
        }
        int position = i + 1;
        if (position % CHECKPOINT_EVERY == 0 || position == SIZE) {
            // state hash = derive_key(STATE_TAG, cap bytes || blocked bitmap)
            B3Hasher sh;
            b3_init(&sh, keys.aux, B3_DERIVE_KEY_MATERIAL);
            uint8_t cb[2];
            for (int k = 0; k < cap_len; k++) {
                cb[0] = (uint8_t)cap[k];
                cb[1] = (uint8_t)(cap[k] >> 8);
                b3_update(&sh, cb, 2);
            }
            b3_update(&sh, blocked, BITMAP_BYTES);
            uint8_t state_hash[32];
            b3_finalize(&sh, state_hash);
            uint8_t cp[36];
            cp[0] = (uint8_t)position; cp[1] = (uint8_t)((uint16_t)position >> 8);
            cp[2] = (uint8_t)cap_len; cp[3] = (uint8_t)((uint16_t)cap_len >> 8);
            for (int k = 0; k < 32; k++) cp[4 + k] = state_hash[k];
            b3_update(&h, cp, 36);
        }
    }
    b3_finalize(&h, digest);
    *s_out = fx_from_int(cap_len);
}

}  // namespace mth02
