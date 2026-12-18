// SPA-06 v1 on the GPU: free magnetic energy of one star with power-law flares by thinning (tables/spa-06/v1), bit for bit with the Rust reference.
// Mirrors simulate / Store::candidate / Store::apply / History::record / checkpoint: three substreams (gaps, acceptances, sizes), 8,192 candidate
// slots, 64 checkpoints of 31 bytes, S = log10 of the largest flare in erg floored to Q16.16. Only the unperturbed run (the digest and S).
#pragma once
#include "swn_prng.cuh"
#include "swn_blake3.cuh"

namespace spa06 {

constexpr int SLOTS = 8192, CHECKPOINTS = 64;
constexpr int64_t YEARS = 1000, LOG10_EC = 30;
constexpr int64_t RUN_TIME_RAW = 399980243685872LL;
constexpr int64_t LOG10_2_RAW = 1292913986LL;
constexpr int64_t ONE_MINUS_GAMMA_RAW = -3435973837LL;
constexpr int64_t EXPONENT_RAW = -5368709120LL;  // -5 << 30

struct Jump {
    fx time, before, size;
};

__device__ fx tail(fx e) { return fx_exp(fx_mul(ONE_MINUS_GAMMA_RAW, fx_ln(e))); }

__device__ fx acceptance(fx e) { return e < FX_ONE ? 0 : fx_sub(FX_ONE, tail(e)); }

__device__ fx jump_size(fx e, fx u) {
    fx base = fx_sub(FX_ONE, fx_mul(u, fx_sub(FX_ONE, tail(e))));
    return fx_min(fx_exp(fx_mul(EXPONENT_RAW, fx_ln(base))), e);
}

__device__ fx log10_erg(fx size) {
    if (size <= 0) return 0;
    fx v = fx_add(fx_from_int((int)LOG10_EC), fx_mul(fx_log2(size), LOG10_2_RAW));
    return (fx)(((int64_t)v >> 16) << 16);
}

__device__ int32_t to_fx32(fx v) {
    int64_t r = v >> 16;
    if (r > 2147483647LL) r = 2147483647LL;
    if (r < -2147483648LL) r = -2147483648LL;
    return (int32_t)r;
}

__device__ void put_u64(uint8_t* cp, int& o, uint64_t v) {
    for (int i = 0; i < 8; i++) cp[o++] = (uint8_t)(v >> (8 * i));
}
__device__ void put_u32(uint8_t* cp, int& o, uint32_t v) {
    for (int i = 0; i < 4; i++) cp[o++] = (uint8_t)(v >> (8 * i));
}

struct Hist {
    fx store_time, store_energy;
    uint32_t flares;
    Jump largest;
    fx second;
};

__device__ void emit_checkpoint(B3Hasher* h, int index, const Hist& hs, fx at, fx run) {
    // Time of the largest flare in hours: its share of T times 1,000 years of 8,766 hours.
    int64_t hours = 0;
    if (run > 0) hours = fx_mul_int(fx_div(hs.largest.time, run), YEARS * 8766) >> 32;
    uint32_t hrs = hours < 0 ? 0u : (hours > 4294967295LL ? 4294967295u : (uint32_t)hours);
    uint8_t cp[31];
    int o = 0;
    cp[o++] = (uint8_t)index;
    put_u64(cp, o, (uint64_t)fx_add(hs.store_energy, fx_sub(at, hs.store_time)));
    uint32_t fl = hs.flares > 65535 ? 65535u : hs.flares;
    cp[o++] = (uint8_t)fl; cp[o++] = (uint8_t)(fl >> 8);
    put_u32(cp, o, (uint32_t)to_fx32(log10_erg(hs.largest.size)));
    put_u32(cp, o, hrs);
    put_u32(cp, o, (uint32_t)to_fx32(log10_erg(hs.second)));
    put_u64(cp, o, (uint64_t)hs.largest.before);
    b3_update(h, cp, 31);
}

__device__ void run(const uint8_t* seed, const SwnKeys& keys, uint8_t* digest, int64_t* s_out, uint8_t* scratch) {
    SwnPrng g, a, z;
    swn_prng_init(&g, seed, 1);
    swn_prng_init(&a, seed, 2);
    swn_prng_init(&z, seed, 3);
    const fx run_t = RUN_TIME_RAW;
    const fx mean_gap = fx_from_int(40);
    Hist hs;
    hs.store_time = 0;
    hs.store_energy = fx_from_int(100000);
    hs.flares = 0;
    hs.largest.time = 0; hs.largest.before = 0; hs.largest.size = 0;
    hs.second = 0;
    B3Hasher h;
    b3_init(&h, keys.trace, B3_DERIVE_KEY_MATERIAL);
    int next = 0;
    for (int slot = 0; slot < SLOTS; slot++) {
        // Store::candidate: the gap from one word of substream 1, then the acceptance and size words, drawn whatever happens
        fx e = fx_neg(fx_ln((fx)((int64_t)swn_next_u32(&g) + 1)));
        fx gap = fx_mul(mean_gap, e);
        fx accept = (fx)(int64_t)swn_next_u32(&a);
        fx u = (fx)(int64_t)swn_next_u32(&z);
        fx ctime = fx_add(hs.store_time, gap);
        // Checkpoints that fall before this candidate.
        while (next < CHECKPOINTS && ctime > fx_div_int(fx_mul_int(run_t, (int64_t)next + 1), CHECKPOINTS)) {
            emit_checkpoint(&h, next, hs, fx_div_int(fx_mul_int(run_t, (int64_t)next + 1), CHECKPOINTS), run_t);
            next++;
        }
        // Candidates beyond T are drawn and masked (the store does not move).
        if (ctime <= run_t) {
            fx before = fx_add(hs.store_energy, fx_sub(ctime, hs.store_time));
            hs.store_time = ctime;
            hs.store_energy = before;
            if (accept < acceptance(before)) {
                fx size = jump_size(before, u);
                hs.store_energy = fx_sub(before, size);
                hs.flares++;
                if (size > hs.largest.size) {
                    hs.second = hs.largest.size;
                    hs.largest.time = ctime; hs.largest.before = before; hs.largest.size = size;
                } else if (size > hs.second) {
                    hs.second = size;
                }
            }
        }
    }
    // (the Rust reference returns ModelAnomaly if the slots did not cover the run: with 8,192 candidates of mean gap 40 for a run of about 93,127 units it cannot)
    while (next < CHECKPOINTS) {
        emit_checkpoint(&h, next, hs, fx_div_int(fx_mul_int(run_t, (int64_t)next + 1), CHECKPOINTS), run_t);
        next++;
    }
    b3_finalize(&h, digest);
    *s_out = log10_erg(hs.largest.size);
}

}  // namespace spa06
