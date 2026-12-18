// FIN-01 v2 on the GPU: the DCA-HPM attempt of tables/fin-01/v2 (Franke and Westerhoff 2011), bit for bit with the Rust reference.
// Derived from fin01.cuh (v1): the only difference is the day noise, a scale mixture (see `mixed`); the market core is the same.
// Only what the engine returns is computed: the trace digest D and S (the largest one-day fall); no descriptor and no records.
// Mirrors tables/fin-01/v2/src/lib.rs: Core::new, Core::demands, Core::advance, Core::track, Core::checkpoint, Core::run_to, Noise::day.
#pragma once
#include "swn_prng.cuh"
#include "swn_blake3.cuh"

namespace fin01v2 {

constexpr int SPIN_UP = 512, WINDOW = 256, DAYS = SPIN_UP + WINDOW, CHECKPOINTS = 64, CHECKPOINT_EVERY = WINDOW / CHECKPOINTS;

// Scale mixture of the day noise (TDD FIN-01 v2): normal times s = 1/sqrt(1.16) (Q32.32 raw 3,987,777,022), times 3 when a choice word is below round(0.02 * 2^32).
constexpr uint32_t MIX_THRESHOLD = 85899346u;
constexpr int64_t MIX_FACTOR = 3;
constexpr fx MIX_SCALE = (fx)3987777022LL;

SWN_HD fx mixed(fx z, uint32_t w) {
    fx v = fx_mul(z, MIX_SCALE);
    return w < MIX_THRESHOLD ? fx_mul_int(v, MIX_FACTOR) : v;
}

constexpr fx MU = fx_ratio(1, 100);
constexpr fx PHI = fx_ratio(12, 100);
constexpr fx CHI = fx_ratio(150, 100);
constexpr fx ALPHA_0 = fx_ratio(-327, 1000);
constexpr fx ALPHA_N = fx_ratio(179, 100);
constexpr fx ALPHA_P = fx_ratio(1843, 100);
constexpr fx SIGMA_F = fx_ratio(758, 1000);
constexpr fx SIGMA_C = fx_ratio(2087, 1000);

SWN_HD fx share_f(fx a) {
    fx x = fx_clamp(fx_neg(a), fx_from_int(-20), fx_from_int(20));
    return fx_div(FX_ONE, fx_add(FX_ONE, fx_exp(x)));
}

struct Core {
    int day;
    fx p, p_prev, nf, a, df, dc;
    fx min_return;
    uint16_t min_day;
    fx peak, crash_gross;
};

SWN_HD void demands(Core* c, fx zf, fx zc) {
    c->df = fx_add(fx_mul(fx_neg(PHI), c->p), fx_mul(SIGMA_F, zf));
    c->dc = fx_add(fx_mul(CHI, fx_sub(c->p, c->p_prev)), fx_mul(SIGMA_C, zc));
}

SWN_HD void core_init(Core* c) {
    fx nf = share_f(ALPHA_0);
    c->day = 0;
    c->p = 0;
    c->p_prev = 0;
    c->nf = nf;
    c->a = fx_add(fx_mul(ALPHA_N, fx_sub(fx_mul_int(nf, 2), FX_ONE)), ALPHA_0);
    c->df = 0;
    c->dc = 0;
    c->min_return = INT64_MAX;
    c->min_day = 0;
    c->peak = INT64_MIN;
    c->crash_gross = 0;
    demands(c, 0, 0);
}

SWN_HD void track(Core* c, fx nf, fx nc) {
    int t = c->day;
    if (t < SPIN_UP) return;
    int w = t - SPIN_UP;
    fx g = fx_add(fx_mul(nf, fx_abs(c->df)), fx_mul(nc, fx_abs(c->dc)));
    fx ret = fx_mul_int(fx_sub(c->p, c->p_prev), 100);
    if (ret < c->min_return) {
        c->min_return = ret;
        c->min_day = (uint16_t)w;
        c->crash_gross = g;
    }
    if (c->p > c->peak) c->peak = c->p;
}

SWN_HD void advance(Core* c, fx zf, fx zc) {
    fx nf_prev = c->nf;
    fx nc_prev = fx_sub(FX_ONE, nf_prev);
    fx impact = fx_add(fx_mul(nf_prev, c->df), fx_mul(nc_prev, c->dc));
    fx p_new = fx_add(c->p, fx_mul(MU, impact));
    c->p_prev = c->p;
    c->p = p_new;
    fx nf = share_f(c->a);
    c->nf = nf;
    fx nc = fx_sub(FX_ONE, nf);
    c->a = fx_add(fx_add(fx_mul(ALPHA_N, fx_sub(nf, nc)), ALPHA_0), fx_mul(fx_mul(ALPHA_P, p_new), p_new));
    demands(c, zf, zc);
    c->day += 1;
    track(c, nf, nc);
}

SWN_HD void put_u16(uint8_t* b, int& o, uint16_t v) { b[o++] = (uint8_t)v; b[o++] = (uint8_t)(v >> 8); }
SWN_HD void put_i64(uint8_t* b, int& o, int64_t v) { for (int i = 0; i < 8; i++) b[o++] = (uint8_t)((uint64_t)v >> (8 * i)); }

// One attempt of `seed`: the trace digest and S = -min_return. `keys.trace` is the derive_key context key of "swanomaly/v1/trace".
SWN_HD void run(const uint8_t* seed, const SwnKeys& keys, uint8_t* digest, int64_t* s_out, uint8_t* scratch) {
    SwnPrng na, nb;
    swn_prng_init(&na, seed, 1);
    swn_prng_init(&nb, seed, 2);
    Core core;
    core_init(&core);
    B3Hasher h;
    b3_init(&h, keys.trace, B3_DERIVE_KEY_MATERIAL);
    // Noise::day: even days draw a fresh pair on each stream and hold the second values for the odd day.
    int next_day = 0;
    fx held_f = 0, held_c = 0;
    {
        fx f0, f1, c0, c1;
        swn_normal_pair(&na, &f0, &f1);
        uint32_t fw0 = swn_next_u32(&na), fw1 = swn_next_u32(&na);
        swn_normal_pair(&nb, &c0, &c1);
        uint32_t cw0 = swn_next_u32(&nb), cw1 = swn_next_u32(&nb);
        held_f = mixed(f1, fw1);
        held_c = mixed(c1, cw1);
        next_day = 1;
        demands(&core, mixed(f0, fw0), mixed(c0, cw0));
    }
    while (core.day + 1 < DAYS) {
        fx zf, zc;
        if (next_day % 2 == 0) {
            fx f0, f1, c0, c1;
            swn_normal_pair(&na, &f0, &f1);
            uint32_t fw0 = swn_next_u32(&na), fw1 = swn_next_u32(&na);
            swn_normal_pair(&nb, &c0, &c1);
            uint32_t cw0 = swn_next_u32(&nb), cw1 = swn_next_u32(&nb);
            held_f = mixed(f1, fw1);
            held_c = mixed(c1, cw1);
            zf = mixed(f0, fw0);
            zc = mixed(c0, cw0);
        } else {
            zf = held_f;
            zc = held_c;
        }
        next_day++;
        advance(&core, zf, zc);
        if (core.day >= SPIN_UP && (core.day - SPIN_UP) % CHECKPOINT_EVERY == CHECKPOINT_EVERY - 1) {
            uint8_t cp[60];
            int o = 0;
            put_u16(cp, o, (uint16_t)core.day);
            put_i64(cp, o, core.p);
            put_i64(cp, o, core.p_prev);
            put_i64(cp, o, core.nf);
            put_i64(cp, o, core.a);
            put_i64(cp, o, core.min_return);
            put_u16(cp, o, core.min_day);
            put_i64(cp, o, core.peak);
            put_i64(cp, o, core.crash_gross);
            b3_update(&h, cp, 60);
        }
    }
    b3_finalize(&h, digest);
    *s_out = -core.min_return;
}

}  // namespace fin01v2
