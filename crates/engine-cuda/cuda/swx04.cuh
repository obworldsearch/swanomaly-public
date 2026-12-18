// SWX-04 v1 on the GPU: D-RAP flare absorption over a 32-day window (tables/swx-04/v1), bit for bit with the Rust reference.
// Mirrors simulate: ArrivalSlots over a ConstantRate (substream 1), one truncated-Pareto peak-flux uniform per slot (substream 2),
// flare (L, cap fraction, D-RAP recovery time, exposure) and the 64 checkpoints of 23 bytes. Only the unperturbed run (the digest and S).
#pragma once
#include "swn_prng.cuh"
#include "swn_blake3.cuh"

namespace swx04 {

constexpr int SLOTS = 64, CHECKPOINTS = 64, WINDOW_DAYS = 32;

struct Flare {
    int64_t t, l, a, d, e;
};

__device__ fx haf(fx l) { return fx_add(fx_mul_int(l, 10), fx_from_int(65)); }

__device__ fx cos_chi_max(fx l) {
    return fx_exp(fx_mul(fx_ln(fx_div(fx_from_int(10), haf(l))), fx_ratio(4, 3)));
}

__device__ fx recovery_minutes(fx l) {
    if (l <= fx_ratio(-33, 10)) {
        return fx_add(fx_add(fx_mul(fx_ratio(3219, 100), fx_mul(l, l)), fx_mul(fx_ratio(32345, 100), l)), fx_ratio(8372, 10));
    }
    return fx_add(fx_mul_int(l, 100), fx_from_int(450));
}

__device__ Flare flare(fx t, fx x) {
    fx l = fx_add(fx_from_int(-5), fx_div(fx_ln(x), fx_ln(fx_from_int(10))));
    fx a = fx_max(fx_div_int(fx_sub(FX_ONE, cos_chi_max(l)), 2), 0);
    fx d = recovery_minutes(l);
    Flare f;
    f.t = t; f.l = l; f.a = a; f.d = d; f.e = fx_mul(a, d);
    return f;
}

__device__ int32_t to_fx32(fx v) {
    int64_t r = v >> 16;
    if (r > 2147483647LL) r = 2147483647LL;
    if (r < -2147483648LL) r = -2147483648LL;
    return (int32_t)r;
}

__device__ void run(const uint8_t* seed, const SwnKeys& keys, uint8_t* digest, int64_t* s_out, uint8_t* scratch) {
    SwnPrng s1, s2;
    swn_prng_init(&s1, seed, 1);
    swn_prng_init(&s2, seed, 2);
    const fx rate = fx_ratio(8000, 16071);
    const fx total = fx_mul(rate, fx_from_int(WINDOW_DAYS));
    // TruncatedPareto::new(1, 239, 111/100)
    const fx alpha = fx_ratio(111, 100);
    const fx r = fx_exp(fx_mul(alpha, fx_ln(fx_div(FX_ONE, fx_from_int(239)))));
    const fx one_minus_r = fx_sub(FX_ONE, r);
    Flare flares[SLOTS];
    int count = 0;
    fx cum_s = 0;
    for (int k = 0; k < SLOTS; k++) {
        // ArrivalSlots::next_slot: one word of substream 1, then the flux word of substream 2 (drawn even for a masked slot)
        fx e = fx_neg(fx_ln((fx)((int64_t)swn_next_u32(&s1) + 1)));
        cum_s = fx_add(cum_s, e);
        fx u = (fx)(int64_t)swn_next_u32(&s2);
        if (cum_s < total) {
            fx t = fx_div(cum_s, rate);
            fx y = fx_sub(FX_ONE, fx_mul(u, one_minus_r));
            fx x = fx_mul(FX_ONE, fx_exp(fx_neg(fx_div(fx_ln(y), alpha))));
            flares[count++] = flare(t, x);
        }
    }
    int64_t sum_s = 0;
    uint32_t nflares = 0, large = 0;
    Flare top;
    top.t = 0; top.l = 0; top.a = 0; top.d = 0; top.e = 0;
    int next = 0;
    B3Hasher h;
    b3_init(&h, keys.trace, B3_DERIVE_KEY_MATERIAL);
    const int64_t minus4 = fx_from_int(-4);
    for (int k = 0; k < CHECKPOINTS; k++) {
        fx until = fx_ratio((int64_t)k + 1, 2);
        while (next < count && flares[next].t < until) {
            const Flare& f = flares[next];
            sum_s += f.e;
            nflares++;
            large += (f.l >= minus4) ? 1 : 0;
            if (f.e > top.e) top = f;
            next++;
        }
        int64_t minutes = fx_mul_int(top.t, 1440) >> 32;
        uint8_t cp[23];
        int o = 0;
        cp[o++] = (uint8_t)k;
        cp[o++] = (uint8_t)(nflares > 255 ? 255 : nflares);
        for (int i = 0; i < 8; i++) cp[o++] = (uint8_t)((uint64_t)sum_s >> (8 * i));
        uint32_t te = (uint32_t)to_fx32(top.e);
        for (int i = 0; i < 4; i++) cp[o++] = (uint8_t)(te >> (8 * i));
        uint32_t mn = (minutes < 0 || minutes > 4294967295LL) ? 0u : (uint32_t)minutes;
        for (int i = 0; i < 4; i++) cp[o++] = (uint8_t)(mn >> (8 * i));
        uint32_t tl = (uint32_t)to_fx32(top.l);
        for (int i = 0; i < 4; i++) cp[o++] = (uint8_t)(tl >> (8 * i));
        cp[o++] = (uint8_t)(large > 255 ? 255 : large);
        b3_update(&h, cp, 23);
    }
    b3_finalize(&h, digest);
    *s_out = sum_s;
}

}  // namespace swx04
