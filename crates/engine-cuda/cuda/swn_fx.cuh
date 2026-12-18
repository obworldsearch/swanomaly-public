// CUDA port of swanomaly-fixmath (Fx64 = Q32.32 in int64) and its transcendental functions, bit for bit with the Rust reference
// (crates/swanomaly-fixmath). Same algorithms, same constants (swn_constants.cuh is generated from the Rust constants), same
// saturation as the release build of the reference. Kernels are NOT consensus: the committee re-executes every hit with the CPU reference.
#pragma once
#include <stdint.h>
#include "swn_constants.cuh"

typedef int64_t fx;
typedef __int128 i128;
typedef unsigned __int128 u128;

#define SWN_HD __host__ __device__ __forceinline__

SWN_HD fx fx_saturate(i128 v) {
    if (v > (i128)INT64_MAX) return INT64_MAX;
    if (v < (i128)INT64_MIN) return INT64_MIN;
    return (fx)v;
}

// floor division of i128 (rounds toward negative infinity); d == 0 saturates like the reference.
SWN_HD i128 fx_floor_div(i128 n, i128 d) {
    if (d == 0) return n >= 0 ? (i128)(((u128)1 << 127) - 1) : -(i128)(((u128)1 << 127) - 1) - 1;
    i128 q = n / d;
    i128 r = n % d;
    if (r != 0 && ((r < 0) != (d < 0))) q -= 1;
    return q;
}

SWN_HD constexpr fx fx_from_int(int n) { return (fx)((int64_t)n * 4294967296LL); }
SWN_HD constexpr fx fx_ratio(int64_t num, int64_t den) {
    // from_ratio: floor((num << 32) / den), den != 0
    i128 n = (i128)num * (i128)4294967296LL;
    i128 q = n / (i128)den;
    i128 r = n % (i128)den;
    if (r != 0 && ((r < 0) != (den < 0))) q -= 1;
    return (fx)q;
}
#define FX_ONE ((fx)4294967296LL)

SWN_HD fx fx_add(fx a, fx b) { return fx_saturate((i128)a + (i128)b); }
SWN_HD fx fx_sub(fx a, fx b) { return fx_saturate((i128)a - (i128)b); }
SWN_HD fx fx_mul(fx a, fx b) { return fx_saturate(((i128)a * (i128)b) >> 32); }
SWN_HD fx fx_div(fx a, fx b) { return fx_saturate(fx_floor_div((i128)a << 32, (i128)b)); }
SWN_HD fx fx_mul_int(fx a, int64_t n) { return fx_saturate((i128)a * (i128)n); }
SWN_HD fx fx_div_int(fx a, int64_t n) { return fx_saturate(fx_floor_div((i128)a, (i128)n)); }
SWN_HD fx fx_neg(fx a) { return fx_saturate(-(i128)a); }
SWN_HD fx fx_abs(fx a) { return a < 0 ? fx_neg(a) : a; }
SWN_HD fx fx_min(fx a, fx b) { return a <= b ? a : b; }
SWN_HD fx fx_max(fx a, fx b) { return a >= b ? a : b; }
SWN_HD fx fx_clamp(fx a, fx lo, fx hi) { return fx_min(fx_max(a, lo), hi); }

// ---- transcendental functions (swanomaly-fixmath::trans) ----

SWN_HD fx fx_log2(fx x) {
    if (x <= 0) return INT64_MIN;
    uint64_t ux = (uint64_t)x;
    #ifdef __CUDA_ARCH__
    int64_t n = 63 - (int64_t)__clzll((long long)ux);
#else
    int64_t n = 63 - (int64_t)__builtin_clzll(ux);
#endif
    int64_t y = (n - 32) << 32;
    u128 z = (u128)ux << (unsigned)(62 - n);
    int64_t bit = (int64_t)1 << 31;
    for (int i = 0; i < 32; i++) {
        z = (z * z) >> 62;
        if (z >= ((u128)1 << 63)) {
            z >>= 1;
            y += bit;
        }
        bit >>= 1;
    }
    return y;
}

SWN_HD fx fx_ln(fx x) { return fx_mul(fx_log2(x), SWN_LN2_Q32); }

// 2^y, y in Q32.32 held in an i128 (POW2_FRAC_Q62 is the generated 32-entry table, kept in constant memory on the device).
#ifdef __CUDA_ARCH__
#define SWN_POW2_TAB POW2_FRAC_Q62_64
#else
#define SWN_POW2_TAB POW2_FRAC_Q62_HOST
#endif

SWN_HD fx fx_pow2_q32(i128 y) {
    if (y >= ((i128)31 << 32)) return INT64_MAX;
    if (y < -((i128)33 << 32)) return 0;
    int64_t n = (int64_t)(y >> 32);
    uint64_t f = (uint64_t)((u128)y & 0xFFFFFFFFULL);
    i128 acc = (i128)1 << 62;
    for (int k = 0; k < 32; k++) {
        if ((f >> (31 - k)) & 1) acc = (acc * (i128)SWN_POW2_TAB[k]) >> 62;
    }
    unsigned shift = (unsigned)(30 - n);
    return fx_saturate(acc >> shift);
}

SWN_HD fx fx_exp(fx x) { return fx_pow2_q32(((i128)x * (i128)SWN_LOG2_E_Q32) >> 32); }

SWN_HD u128 fx_isqrt_u128(u128 n) {
    u128 rem = n, res = 0, bit = (u128)1 << 126;
    for (int i = 0; i < 64; i++) {
        if (rem >= res + bit) {
            rem -= res + bit;
            res = (res >> 1) + bit;
        } else {
            res >>= 1;
        }
        bit >>= 2;
    }
    return res;
}

SWN_HD fx fx_sqrt(fx x) {
    if (x <= 0) return 0;
    u128 v = (u128)(uint64_t)x << 32;
    return (fx)(int64_t)(uint64_t)fx_isqrt_u128(v);
}

#ifdef __CUDA_ARCH__
#define SWN_SIN_TAB SIN_COEFFS_Q62_64
#define SWN_COS_TAB COS_COEFFS_Q62_64
#else
#define SWN_SIN_TAB SIN_COEFFS_Q62_HOST
#define SWN_COS_TAB COS_COEFFS_Q62_HOST
#endif

SWN_HD i128 fx_sin_poly(i128 u) {
    i128 u2 = (u * u) >> 62;
    i128 acc = (i128)SWN_SIN_TAB[8];
    for (int i = 7; i >= 0; i--) acc = (i128)SWN_SIN_TAB[i] + ((acc * u2) >> 62);
    return (acc * u) >> 62;
}

SWN_HD i128 fx_cos_poly(i128 u) {
    i128 u2 = (u * u) >> 62;
    i128 acc = (i128)SWN_COS_TAB[9];
    for (int i = 8; i >= 0; i--) acc = (i128)SWN_COS_TAB[i] + ((acc * u2) >> 62);
    return acc;
}

SWN_HD fx fx_q62_to_fx(i128 v) { return (fx)(int64_t)(uint64_t)(u128)(v >> 30); }

SWN_HD void fx_sin_cos(fx x, fx* sin_out, fx* cos_out) {
    int64_t m = SWN_TWO_PI_Q32;
    int64_t r = x % m;
    if (r < 0) r += m; // rem_euclid
    int64_t q = r / SWN_HALF_PI_Q32;
    if (q > 3) q = 3;
    int64_t t = r - q * SWN_HALF_PI_Q32;
    i128 t62 = (i128)t << 30;
    i128 s, c;
    if (t62 <= SWN_QUARTER_PI_Q62) {
        s = fx_sin_poly(t62);
        c = fx_cos_poly(t62);
    } else {
        i128 u = SWN_HALF_PI_Q62 - t62;
        s = fx_cos_poly(u);
        c = fx_sin_poly(u);
    }
    i128 sn, cs;
    switch (q) {
        case 0: sn = s; cs = c; break;
        case 1: sn = c; cs = -s; break;
        case 2: sn = -s; cs = -c; break;
        default: sn = -c; cs = s; break;
    }
    *sin_out = fx_q62_to_fx(sn);
    *cos_out = fx_q62_to_fx(cs);
}

SWN_HD fx fx_tanh(fx x) {
    bool negative = x < 0;
    fx a = fx_min(fx_abs(x), fx_from_int(32));
    fx m = fx_exp(fx_mul_int(a, -2));
    fx t = fx_div(fx_sub(FX_ONE, m), fx_add(FX_ONE, m));
    return negative ? fx_neg(t) : t;
}
