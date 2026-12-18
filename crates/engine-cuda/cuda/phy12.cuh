// PHY-12 v2 on the GPU: the 300-bin Poisson scan of tables/phy-12/v2 (CMS open data fit), bit for bit with the Rust reference.
// Computes what the engine returns: the trace digest D and S (the largest local significance, Q16.16 truncated). Mirrors Core::draw, Core::advance,
// Core::checkpoint, Core::run_to and Core::conclude. The 64 checkpoints are streamed into the BLAKE3 hasher as they are produced.
#pragma once
#include "swn_prng.cuh"
#include "swn_blake3.cuh"
#include "phy12_constants.cuh"

namespace phy12 {

constexpr int BINS = 300, W_MIN = 3, W_MAX = 20, CHECKPOINTS = 64, CHECKPOINT_EVERY = 5, MAX_STEPS = 4000;
constexpr const char* COUNTS_TAG = "swanomaly/v2/phy-12/counts";

// D = 2 (n ln(n/mu) - (n - mu)) when n > mu, else 0.
SWN_HD fx deviance(uint32_t n, fx mu) {
    fx nn = fx_from_int((int)n);
    if (nn <= mu) return 0;
    fx l = fx_ln(fx_div(nn, mu));
    return fx_mul_int(fx_sub(fx_mul(nn, l), fx_sub(nn, mu)), 2);
}

struct Best {
    bool some;
    fx d;
    uint16_t start;
    uint8_t width;
};

// Poisson count of bin i by inversion of a 64-bit uniform, walking from the mode (convention 1).
__device__ uint16_t draw(int i, SwnPrng* prng) {
    uint64_t hi = swn_next_u32(prng);
    uint64_t lo = swn_next_u32(prng);
    u128 u = (u128)((hi << 32) | lo);
    u128 mu = (u128)PHY12_MU[i];
    u128 k = (u128)PHY12_MODE[i];
    u128 p = (u128)PHY12_P_MODE[i];
    u128 cum = (u128)PHY12_F_MODE[i];
    if (u < cum) {
        while (k > 0) {
            u128 below = cum >= p ? cum - p : 0;  // saturating_sub
            if (u >= below) break;
            cum = below;
            p = ((p * k) << 32) / mu;
            k -= 1;
        }
    } else {
        for (int s = 0; s < MAX_STEPS; s++) {
            p = ((p * mu) >> 32) / (k + 1);
            if (p == 0) break;
            k += 1;
            cum += p;
            if (u < cum) break;
        }
    }
    return k > 65535 ? (uint16_t)65535 : (uint16_t)k;
}

__device__ void run(const uint8_t* seed, const SwnKeys& keys, uint8_t* digest, int64_t* s_out, uint8_t* scratch) {
    SwnPrng prng;
    swn_prng_init(&prng, seed, 1);
    uint16_t counts[BINS];
    uint32_t prefix[BINS + 1];
    prefix[0] = 0;
    Best best;
    best.some = false;
    best.d = 0;
    best.start = 0;
    best.width = 0;
    B3Hasher h;
    b3_init(&h, keys.trace, B3_DERIVE_KEY_MATERIAL);
    int bins = 0;

    uint8_t cp[47];
    auto emit_checkpoint = [&]() {
        // counts hash over the little-endian counts so far (one derive_key hash of 2 * bins bytes)
        uint8_t bytes[2 * BINS];
        for (int i = 0; i < bins; i++) { bytes[2 * i] = (uint8_t)counts[i]; bytes[2 * i + 1] = (uint8_t)(counts[i] >> 8); }
        B3Hasher ch;
        b3_init(&ch, keys.aux, B3_DERIVE_KEY_MATERIAL);
        b3_update(&ch, bytes, (uint32_t)(2 * bins));
        uint8_t counts_hash[32];
        b3_finalize(&ch, counts_hash);
        int o = 0;
        uint32_t total = prefix[bins];
        uint16_t t16 = total > 65535 ? (uint16_t)65535 : (uint16_t)total;
        fx z = best.some ? fx_sqrt(best.d) : 0;
        cp[o++] = (uint8_t)bins; cp[o++] = (uint8_t)((uint16_t)bins >> 8);
        cp[o++] = (uint8_t)t16; cp[o++] = (uint8_t)(t16 >> 8);
        for (int i = 0; i < 8; i++) cp[o++] = (uint8_t)((uint64_t)z >> (8 * i));
        uint16_t start = best.some ? best.start : 0;
        uint8_t width = best.some ? best.width : 0;
        cp[o++] = (uint8_t)start; cp[o++] = (uint8_t)(start >> 8);
        cp[o++] = width;
        for (int i = 0; i < 32; i++) cp[o++] = counts_hash[i];
    };

    while (bins < BINS) {
        int i = bins;
        uint16_t c = draw(i, &prng);
        counts[i] = c;
        prefix[i + 1] = prefix[i] + (uint32_t)c;
        bins = i + 1;
        int end = bins;
        for (int w = W_MIN; w <= W_MAX; w++) {
            if (end < w) break;
            int start = end - w;
            uint32_t n = prefix[end] - prefix[start];
            fx mu = (fx)(int64_t)(PHY12_MU_PREFIX[end] - PHY12_MU_PREFIX[start]);
            fx d = deviance(n, mu);
            bool better = !best.some || d > best.d || (d == best.d && (w < (int)best.width || (w == (int)best.width && start < (int)best.start)));
            if (better) {
                best.some = true;
                best.d = d;
                best.start = (uint16_t)start;
                best.width = (uint8_t)w;
            }
        }
        if (bins % CHECKPOINT_EVERY == 0) {
            emit_checkpoint();
            b3_update(&h, cp, 47);
        }
    }
    // Slots 60 ... 63 repeat the final state (convention 4).
    emit_checkpoint();
    for (int slot = BINS / CHECKPOINT_EVERY; slot < CHECKPOINTS; slot++) b3_update(&h, cp, 47);
    b3_finalize(&h, digest);
    *s_out = fx_sqrt(best.d) & ~(int64_t)0xFFFF;
}

}  // namespace phy12
