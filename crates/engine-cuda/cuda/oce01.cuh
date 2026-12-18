// OCE-01 v1 on the GPU: rogue waves from a pseudo-spectral NLS (Lawson RK4, 41 modes on a 128-point grid; tables/oce-01/v1), bit for bit with the Rust reference.
// Computes what the engine returns: the trace digest D and S (largest crest-to-H_s ratio). The kurtosis sums and descriptor statistics are not needed and not computed.
#pragma once
#include "swn_prng.cuh"
#include "swn_blake3.cuh"

namespace oce01 {

constexpr int MODES = 41, GRID = 128, STEPS = 600, HALF = STEPS / 2, CHECKPOINTS = 64;

struct Cx { fx re, im; };

SWN_HD Cx cx_new(fx re, fx im) { Cx c; c.re = re; c.im = im; return c; }
SWN_HD Cx cx_add(Cx a, Cx b) { return cx_new(fx_add(a.re, b.re), fx_add(a.im, b.im)); }
SWN_HD Cx cx_sub(Cx a, Cx b) { return cx_new(fx_sub(a.re, b.re), fx_sub(a.im, b.im)); }
SWN_HD Cx cx_mul(Cx a, Cx b) { return cx_new(fx_sub(fx_mul(a.re, b.re), fx_mul(a.im, b.im)), fx_add(fx_mul(a.re, b.im), fx_mul(a.im, b.re))); }
SWN_HD Cx cx_scale(Cx a, fx k) { return cx_new(fx_mul(a.re, k), fx_mul(a.im, k)); }
SWN_HD Cx cx_div_int(Cx a, int64_t n) { return cx_new(fx_div_int(a.re, n), fx_div_int(a.im, n)); }
SWN_HD Cx cx_conj(Cx a) { return cx_new(a.re, fx_neg(a.im)); }
SWN_HD fx cx_norm_sq(Cx a) { return fx_add(fx_mul(a.re, a.re), fx_mul(a.im, a.im)); }
SWN_HD Cx cx_unit(fx theta) { fx s, c; fx_sin_cos(theta, &s, &c); return cx_new(c, s); }

struct Tables {
    Cx twiddle[GRID / 2];
    Cx half[MODES], full[MODES];
};

SWN_HD fx dk() { return fx_ratio(1, 15); }
SWN_HD fx p_of(int i) { return fx_mul_int(dk(), (int64_t)i - 20); }
SWN_HD int bin_of(int i) { return (i + GRID - 20) % GRID; }
SWN_HD fx dt() { return fx_ratio(5, 8); }

__device__ void make_tables(Tables* t) {
    for (int k = 0; k < GRID / 2; k++) {
        fx angle = fx_div_int(fx_mul_int(SWN_TWO_PI_Q32, k), GRID);
        t->twiddle[k] = cx_conj(cx_unit(angle));
    }
    for (int i = 0; i < MODES; i++) {
        fx p = p_of(i);
        fx angle = fx_div_int(fx_mul(fx_div_int(fx_mul(p, p), 8), dt()), 2);
        t->half[i] = cx_unit(angle);
        t->full[i] = cx_unit(fx_mul_int(angle, 2));
    }
}

__device__ void fft(const Tables& t, Cx* x, bool inverse) {
    // bit reversal for N = 128 (7 bits)
    for (int i = 0; i < GRID; i++) {
        int j = (int)(__brev((unsigned)i) >> (32 - 7));
        if (j > i) { Cx tmp = x[i]; x[i] = x[j]; x[j] = tmp; }
    }
    for (int len = 2; len <= GRID; len *= 2) {
        int step = GRID / len;
        for (int start = 0; start < GRID; start += len) {
            for (int k = 0; k < len / 2; k++) {
                Cx w = inverse ? cx_conj(t.twiddle[k * step]) : t.twiddle[k * step];
                Cx a = x[start + k];
                Cx b = cx_mul(x[start + k + len / 2], w);
                x[start + k] = cx_add(a, b);
                x[start + k + len / 2] = cx_sub(a, b);
            }
        }
    }
}

__device__ void envelope(const Tables& t, const Cx* a, Cx* g) {
    for (int i = 0; i < GRID; i++) g[i] = cx_new(0, 0);
    for (int i = 0; i < MODES; i++) g[bin_of(i)] = a[i];
    fft(t, g, true);
}

__device__ void nonlinear(const Tables& t, fx lambda, const Cx* a, Cx* out) {
    Cx g[GRID];
    envelope(t, a, g);
    for (int i = 0; i < GRID; i++) g[i] = cx_scale(g[i], cx_norm_sq(g[i]));
    fft(t, g, false);
    for (int i = 0; i < MODES; i++) {
        Cx c = cx_scale(cx_div_int(g[bin_of(i)], 128), lambda);
        out[i] = cx_new(c.im, fx_neg(c.re));
    }
}

__device__ void rk_step(const Tables& t, fx lambda, Cx* u) {
    fx h = dt();
    fx half_h = fx_div_int(h, 2);
    Cx k1[MODES], k2[MODES], k3[MODES], k4[MODES], v[MODES];
    nonlinear(t, lambda, u, k1);
    for (int i = 0; i < MODES; i++) v[i] = cx_mul(t.half[i], cx_add(u[i], cx_scale(k1[i], half_h)));
    nonlinear(t, lambda, v, k2);
    for (int i = 0; i < MODES; i++) v[i] = cx_add(cx_mul(t.half[i], u[i]), cx_scale(k2[i], half_h));
    nonlinear(t, lambda, v, k3);
    for (int i = 0; i < MODES; i++) v[i] = cx_add(cx_mul(t.full[i], u[i]), cx_scale(cx_mul(t.half[i], k3[i]), h));
    nonlinear(t, lambda, v, k4);
    fx sixth = fx_div_int(h, 6);
    for (int i = 0; i < MODES; i++) {
        Cx slope = cx_add(cx_add(cx_mul(t.full[i], k1[i]), cx_scale(cx_mul(t.half[i], cx_add(k2[i], k3[i])), fx_from_int(2))), k4[i]);
        u[i] = cx_add(cx_mul(t.full[i], u[i]), cx_scale(slope, sixth));
    }
}

SWN_HD uint16_t quantise(fx v) {
    int64_t q = fx_mul_int(v, 32768) >> 32;
    if (q < -32768) q = -32768;
    if (q > 32767) q = 32767;
    return (uint16_t)(int16_t)q;
}

__device__ void run(const uint8_t* seed, const SwnKeys& keys, uint8_t* digest, int64_t* s_out, uint8_t* scratch) {
    Tables t;
    make_tables(&t);
    SwnPrng p0;
    swn_prng_init(&p0, seed, 0);
    fx bfi = fx_add(fx_ratio(2, 5), fx_mul((fx)(int64_t)swn_next_u32(&p0), fx_ratio(8, 5)));
    fx lambda = fx_div_int(fx_mul(bfi, bfi), 200);
    // amplitudes
    fx amp[MODES];
    fx two_pi_sqrt = fx_sqrt(SWN_TWO_PI_Q32);
    fx sk = fx_ratio(1, 5);
    fx sum = 0;
    for (int i = 0; i < MODES; i++) {
        fx p = p_of(i);
        fx gauss = fx_exp(fx_neg(fx_div(fx_mul(p, p), fx_mul_int(fx_mul(sk, sk), 2))));
        fx n = fx_div(fx_mul(dk(), gauss), fx_mul(sk, two_pi_sqrt));
        amp[i] = fx_sqrt(n);
        sum = fx_add(sum, n);
    }
    fx norm = fx_sqrt(sum);
    for (int i = 0; i < MODES; i++) amp[i] = fx_div(amp[i], norm);
    SwnPrng ph;
    swn_prng_init(&ph, seed, 1);
    Cx a[MODES];
    for (int i = 0; i < MODES; i++) {
        fx theta = fx_mul(SWN_TWO_PI_Q32, (fx)(int64_t)swn_next_u32(&ph));
        a[i] = cx_scale(cx_unit(theta), amp[i]);
    }
    fx s = 0;
    int best_step = 0;
    int next_cp = 0;
    fx sqrt2 = fx_sqrt(fx_from_int(2));
    B3Hasher h;
    b3_init(&h, keys.trace, B3_DERIVE_KEY_MATERIAL);
    for (int n = 0; n < STEPS; n++) {
        rk_step(t, lambda, a);
        int done = n + 1;
        if (n >= HALF) {
            Cx g[GRID];
            envelope(t, a, g);
            fx max_sq = 0;
            for (int j = 0; j < GRID; j++) max_sq = fx_max(max_sq, cx_norm_sq(g[j]));
            fx sv = fx_div_int(fx_mul(fx_sqrt(max_sq), sqrt2), 4);
            if (sv > s) { s = sv; best_step = done; }
        }
        while (next_cp < CHECKPOINTS && done == STEPS * (next_cp + 1) / CHECKPOINTS) {
            uint8_t cp[180];
            int o = 0;
            uint32_t d32 = (uint32_t)done;
            for (int i = 0; i < 4; i++) cp[o++] = (uint8_t)(d32 >> (8 * i));
            for (int i = 0; i < MODES; i++) {
                uint16_t qr = quantise(a[i].re), qi = quantise(a[i].im);
                cp[o++] = (uint8_t)qr; cp[o++] = (uint8_t)(qr >> 8);
                cp[o++] = (uint8_t)qi; cp[o++] = (uint8_t)(qi >> 8);
            }
            for (int i = 0; i < 8; i++) cp[o++] = (uint8_t)((uint64_t)s >> (8 * i));
            uint32_t bs = (uint32_t)best_step;
            for (int i = 0; i < 4; i++) cp[o++] = (uint8_t)(bs >> (8 * i));
            b3_update(&h, cp, 180);
            next_cp++;
        }
    }
    b3_finalize(&h, digest);
    *s_out = s;
}

}  // namespace oce01
