// ATM-04 v1 on the GPU: tropical-cyclone rapid intensification, a leap-frog (V, m) model forced by synthetic wind-shear series (tables/atm-04/v1), bit for bit with the Rust
// reference. Computes the trace digest D and S (the largest V; 0 when genesis is rejected). The 24 h history and descriptor statistics are not needed and not computed.
#pragma once
#include "swn_prng.cuh"
#include "swn_blake3.cuh"
#include "atm04_constants.cuh"

namespace atm04 {

constexpr int STEPS = 5376, CHECKPOINTS = 64, CHECKPOINT_EVERY = STEPS / CHECKPOINTS, WIND_EVERY = 8, COMPONENTS = 15;

struct Env {
    fx vp, hm, ut;
    fx phase[4][COMPONENTS];
};

__device__ fx series(const fx* phase, int j, fx norm) {
    fx acc = 0;
    for (int k = 0; k < COMPONENTS; k++) {
        int n = k + 1;
        fx frac = fx_ratio((int64_t)(n * j % 675), 675);
        fx arg = fx_add(frac, phase[k]);
        if (arg >= FX_ONE) arg = fx_sub(arg, FX_ONE);
        fx s, c;
        fx_sin_cos(fx_mul(SWN_TWO_PI_Q32, arg), &s, &c);
        fx nf = fx_from_int(n);
        acc = fx_add(acc, fx_div(s, fx_mul(nf, fx_sqrt(nf))));
    }
    return fx_mul(acc, norm);
}

__device__ fx alpha_of(const Env& e, fx gamma_factor, fx v) {
    fx z = fx_min(fx_div(fx_mul(fx_mul(fx_mul(fx_mul(fx_ratio(1, 100), gamma_factor), e.hm), e.ut), e.vp), fx_max(v, FX_ONE)), fx_from_int(32));
    return fx_sub(FX_ONE, fx_mul(fx_ratio(87, 100), fx_exp(fx_neg(z))));
}

SWN_HD int32_t to_fx32(fx v) {
    int64_t r = v >> 16;
    if (r > INT32_MAX) return INT32_MAX;
    if (r < INT32_MIN) return INT32_MIN;
    return (int32_t)r;
}

SWN_HD void put32(uint8_t* b, int& o, int32_t v) { for (int i = 0; i < 4; i++) b[o++] = (uint8_t)((uint32_t)v >> (8 * i)); }

__device__ void run(const uint8_t* seed, const SwnKeys& keys, uint8_t* digest, int64_t* s_out, uint8_t* scratch) {
    Env e;
    SwnPrng ps;
    swn_prng_init(&ps, seed, 0);
    e.vp = fx_add(fx_from_int(40), fx_mul_int((fx)(int64_t)swn_next_u32(&ps), 60));
    e.hm = fx_add(fx_from_int(20), fx_mul_int((fx)(int64_t)swn_next_u32(&ps), 60));
    e.ut = fx_add(fx_from_int(4), fx_mul_int((fx)(int64_t)swn_next_u32(&ps), 6));
    SwnPrng ph;
    swn_prng_init(&ph, seed, 1);
    for (int s = 0; s < 4; s++)
        for (int k = 0; k < COMPONENTS; k++) e.phase[s][k] = (fx)(int64_t)swn_next_u32(&ph);
    // constants of the wind series
    fx sum_inv3 = 0;
    for (int n = 1; n <= COMPONENTS; n++) {
        fx nn = fx_from_int(n);
        sum_inv3 = fx_add(sum_inv3, fx_div(FX_ONE, fx_mul(fx_mul(nn, nn), nn)));
    }
    fx norm = fx_sqrt(fx_div(fx_from_int(2), sum_inv3));
    const fx amp_u = ATM04_SHEAR_AMP_U_RAW, amp_v = ATM04_SHEAR_AMP_V_RAW;
    const fx gamma_factor = fx_exp(fx_mul(fx_ln(fx_from_int(8)), fx_ratio(-4, 10)));
    const fx kd = fx_ratio(144, 1400000), nu = fx_ratio(1, 10);
    const fx eps_m = fx_ratio(33, 100), kappa = fx_ratio(1, 10);
    const fx beta = fx_sub(fx_sub(FX_ONE, eps_m), kappa);

    fx su = fx_mul(amp_u, fx_sub(series(e.phase[2], 0, norm), series(e.phase[0], 0, norm)));
    fx sv = fx_mul(amp_v, fx_sub(series(e.phase[3], 0, norm), series(e.phase[1], 0, norm)));
    fx smag = fx_sqrt(fx_add(fx_mul(su, su), fx_mul(sv, sv)));
    bool rejected = smag > fx_from_int(12);
    fx v0 = rejected ? 0 : fx_from_int(12);
    fx v = v0, m = rejected ? 0 : FX_ONE, v_prev = v0, m_prev = m;
    fx s = v0;
    fx alpha_now = 0;
    B3Hasher h;
    b3_init(&h, keys.trace, B3_DERIVE_KEY_MATERIAL);
    for (int n = 0; n < STEPS; n++) {
        if (n % WIND_EVERY == 0) {
            int j = n / WIND_EVERY;
            su = fx_mul(amp_u, fx_sub(series(e.phase[2], j, norm), series(e.phase[0], j, norm)));
            sv = fx_mul(amp_v, fx_sub(series(e.phase[3], j, norm), series(e.phase[1], j, norm)));
            smag = fx_sqrt(fx_add(fx_mul(su, su), fx_mul(sv, sv)));
        }
        if (!rejected) {
            fx a = alpha_of(e, gamma_factor, v);
            fx gamma = fx_add(eps_m, fx_mul(a, kappa));
            fx m3 = fx_mul(fx_mul(m, m), m);
            fx vp2 = fx_mul(e.vp, e.vp);
            fx gv = fx_sub(fx_mul(fx_mul(fx_mul(a, beta), vp2), m3), fx_mul(fx_sub(FX_ONE, fx_mul(gamma, m3)), fx_mul(v, v)));
            fx gm = fx_sub(fx_mul(fx_sub(FX_ONE, m), v), fx_mul(fx_mul(fx_ratio(22, 10), smag), m));
            fx v_next, m_next;
            if (n == 0) {
                v_next = fx_add(v, fx_mul(kd, gv));
                m_next = fx_add(m, fx_mul(kd, gm));
            } else {
                v_next = fx_add(v_prev, fx_mul_int(fx_mul(kd, gv), 2));
                m_next = fx_add(m_prev, fx_mul_int(fx_mul(kd, gm), 2));
            }
            v_next = fx_max(v_next, 0);
            m_next = fx_clamp(m_next, 0, FX_ONE);
            fx v_filtered = fx_add(v, fx_mul(nu, fx_add(fx_sub(v_prev, fx_mul_int(v, 2)), v_next)));
            fx m_filtered = fx_add(m, fx_mul(nu, fx_add(fx_sub(m_prev, fx_mul_int(m, 2)), m_next)));
            v_prev = v_filtered;
            m_prev = fx_clamp(m_filtered, 0, FX_ONE);
            v = v_next;
            m = m_next;
        }
        int done = n + 1;
        alpha_now = alpha_of(e, gamma_factor, v);
        if (v > s) s = v;
        if (done % CHECKPOINT_EVERY == 0) {
            uint8_t cp[32];
            int o = 0;
            put32(cp, o, done);
            for (int i = 0; i < 8; i++) cp[o++] = (uint8_t)((uint64_t)s >> (8 * i));
            put32(cp, o, to_fx32(v));
            put32(cp, o, to_fx32(m));
            put32(cp, o, to_fx32(e.vp));
            put32(cp, o, to_fx32(smag));
            put32(cp, o, to_fx32(alpha_now));
            b3_update(&h, cp, 32);
        }
    }
    b3_finalize(&h, digest);
    *s_out = rejected ? 0 : s;
}

}  // namespace atm04
