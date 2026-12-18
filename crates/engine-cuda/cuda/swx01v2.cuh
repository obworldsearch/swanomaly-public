// SWX-01 v2 on the GPU: ICME arrivals and an O'Brien-McPherron ring-current (Dst) over 8,192 hours (tables/swx-01/v2), bit for bit with the Rust reference.
// Mirrors draw (ArrivalSlots over a ConstantRate, five substreams, lognormal marks), State::advance_to and Tracker::update, with the v2 core (dst_step_om) and the v2 sigma_V.
// Derived from swx01.cuh (v1, Burton core, sigma_V 0.30); the two differ only in SIGMA_V_RAW and in the ring-current step.
#pragma once
#include "swn_prng.cuh"
#include "swn_blake3.cuh"
#include "swx01_constants.cuh"

namespace swx01v2 {

constexpr int SLOTS = 64, HOURS = 8192, CHECKPOINTS = 64, CHECKPOINT_EVERY = HOURS / CHECKPOINTS;
constexpr int64_t SIGMA_V_RAW = 2777964540;  // 0.646795, frozen 2026-12-16 (an internal working paper)

struct Icme {
    fx arrival, bz, sheath, obstacle, speed;
};

__device__ fx j0_profile(fx u) {
    fx pos = fx_mul_int(u, 1024);
    int64_t fi = pos >> 32;
    int i = fi < 0 ? 0 : (fi > 1024 ? 1024 : (int)fi);
    int64_t lo = SWX01_J0_TABLE[i];
    int64_t hi = SWX01_J0_TABLE[(i + 1) < 1024 ? (i + 1) : 1024];
    fx frac = fx_sub(pos, fx_from_int(i));
    fx v = fx_add(lo, fx_mul(hi - lo, frac));
    return fx_max(v, 0);
}

__device__ fx icme_bs(const Icme& c, fx t) {
    fx s = fx_add(c.arrival, c.sheath);
    fx e = fx_add(s, c.obstacle);
    if (t < s || t > e) return 0;
    fx centre = fx_add(s, fx_div_int(c.obstacle, 2));
    fx u = fx_min(fx_div(fx_mul_int(fx_abs(fx_sub(t, centre)), 2), c.obstacle), FX_ONE);
    return fx_mul(c.bz, j0_profile(u));
}

__device__ void run(const uint8_t* seed, const SwnKeys& keys, uint8_t* digest, int64_t* s_out, uint8_t* scratch) {
    SwnPrng s[5];
    for (int i = 0; i < 5; i++) swn_prng_init(&s[i], seed, (uint64_t)(i + 1));
    const fx rate = fx_ratio(164, 87660);
    const fx horizon = fx_from_int(HOURS);
    const fx total = fx_mul(rate, horizon);
    const fx sigma_v = SIGMA_V_RAW;
    const fx mu_v = fx_ln(fx_from_int(400));
    const fx mu_bz = fx_ratio(2030, 1000), sg_bz = fx_ratio(649, 1000);
    const fx mu_sh = fx_ratio(2013, 1000), sg_sh = fx_ratio(606, 1000);
    const fx mu_mo = fx_ratio(3082, 1000), sg_mo = fx_ratio(538, 1000);
    Icme icmes[SLOTS];
    int live_idx[SLOTS];
    int nlive = 0;
    fx cum_s = 0;
    fx pairs[4][2];
    for (int k = 0; k < SLOTS; k++) {
        // ArrivalSlots::next_slot: one word of stream 1, E = -ln((w + 1) / 2^32)
        fx e = fx_neg(fx_ln((fx)((int64_t)swn_next_u32(&s[0]) + 1)));
        cum_s = fx_add(cum_s, e);
        bool unmasked = cum_s < total;
        fx t = unmasked ? fx_div(cum_s, rate) : 0;
        if (k % 2 == 0) {
            for (int i = 0; i < 4; i++) swn_normal_pair(&s[i + 1], &pairs[i][0], &pairs[i][1]);
        }
        int par = k % 2;
        if (!unmasked) continue;
        Icme c;
        c.arrival = t;  // + offset 0
        c.bz = fx_exp(fx_add(mu_bz, fx_mul(sg_bz, pairs[0][par])));
        c.sheath = fx_exp(fx_add(mu_sh, fx_mul(sg_sh, pairs[1][par])));
        c.obstacle = fx_exp(fx_add(mu_mo, fx_mul(sg_mo, pairs[2][par])));
        c.speed = fx_exp(fx_add(mu_v, fx_mul(sigma_v, pairs[3][par])));
        icmes[nlive++] = c;
    }
    (void)live_idx;
    // Tracker
    fx dst = 0, mn = 0;
    uint32_t min_hour = 0;
    bool open = false;
    fx open_min = 0;
    uint32_t storms = 0;
    const fx intense = fx_from_int(-100), recovered_at = fx_from_int(-10);
    // O'Brien-McPherron step (dst_step_om): tau = 2.40 exp(9.74 / (4.69 + Ey)) h, keep = (1 - 1/tau) D, injection 4.4 (Ey - 0.49) when Ey > 0.49.
    const fx c240 = fx_ratio(240, 100), c974 = fx_ratio(974, 100), c469 = fx_ratio(469, 100), ec = fx_ratio(49, 100), q44 = fx_ratio(44, 10);
    B3Hasher h;
    b3_init(&h, keys.trace, B3_DERIVE_KEY_MATERIAL);
    for (int n = 0; n < HOURS; n++) {
        fx t = fx_from_int(n);
        fx bs = 0, speed = 0;
        uint8_t active = 0, arrived = 0;
        for (int k = 0; k < nlive; k++) {
            const Icme& c = icmes[k];
            arrived += (c.arrival <= t) ? 1 : 0;
            fx st = fx_add(c.arrival, c.sheath);
            fx en = fx_add(st, c.obstacle);
            if (t >= st && t <= en) {
                active += 1;
                fx b = icme_bs(c, t);
                if (b > bs) { bs = b; speed = c.speed; }
            }
        }
        fx ey = fx_div_int(fx_mul(speed, bs), 1000);
        fx tau = fx_mul(c240, fx_exp(fx_div(c974, fx_add(c469, ey))));
        fx keep = fx_mul(fx_sub(FX_ONE, fx_div(FX_ONE, tau)), dst);
        fx next = ey > ec ? fx_sub(keep, fx_mul(fx_sub(ey, ec), q44)) : keep;
        uint32_t n1 = (uint32_t)n + 1;
        dst = next;
        if (dst < mn) { mn = dst; min_hour = n1; }
        if (dst >= recovered_at) {
            if (open) {
                if (open_min <= intense) storms++;
                open = false;
            }
        } else if (open) {
            if (dst < open_min) open_min = dst;
        } else {
            open = true;
            open_min = dst;
        }
        if (n1 % CHECKPOINT_EVERY == 0) {
            uint32_t sf = storms + ((open && open_min <= intense) ? 1 : 0);
            uint8_t cp[23];
            int o = 0;
            cp[o++] = (uint8_t)n1; cp[o++] = (uint8_t)((uint16_t)n1 >> 8);
            for (int i = 0; i < 8; i++) cp[o++] = (uint8_t)((uint64_t)dst >> (8 * i));
            for (int i = 0; i < 8; i++) cp[o++] = (uint8_t)((uint64_t)mn >> (8 * i));
            cp[o++] = (uint8_t)min_hour; cp[o++] = (uint8_t)((uint16_t)min_hour >> 8);
            cp[o++] = active;
            cp[o++] = arrived;
            cp[o++] = (uint8_t)(sf > 255 ? 255 : sf);
            b3_update(&h, cp, 23);
        }
    }
    b3_finalize(&h, digest);
    *s_out = -mn;
}

}  // namespace swx01v2
