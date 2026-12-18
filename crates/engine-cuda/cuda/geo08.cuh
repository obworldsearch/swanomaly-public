// GEO-08 v2 on the GPU: the time-only ETAS of the Oklahoma decade (tables/geo-08/v2), bit for bit with the Rust reference.
// The reference keeps every event; the engine only needs the events still to be processed (the queue) and, per checkpoint slot, the count, the triggered count and the largest
// magnitude. The queue lives in the per-thread scratch (a ring of QUEUE events); an attempt whose live queue would exceed it reports s = INT64_MIN and the engine library
// computes that attempt on the CPU. Events are aggregated in generation order, exactly as `conclude` visits them.
#pragma once
#include "swn_prng.cuh"
#include "swn_blake3.cuh"
#include "geo08_constants.cuh"

namespace geo08 {

constexpr int YEARS = 11, CHECKPOINTS = 64, MAX_EVENTS = 65536, QUEUE = 4096;
constexpr int64_t DAYS = 4018;
constexpr uint64_t CHUNK_RAW = (uint64_t)16 << 32;
constexpr size_t SCRATCH = (size_t)QUEUE * 16;

SWN_HD fx m_ref() { return fx_ratio(27, 10); }

// e^(-mean) in Q0.64 for 0 < mean <= 16 (Q32.32 raw): a Taylor series of e^(-mean/64), squared six times.
__device__ uint64_t exp_neg_q64(uint64_t mean_raw) {
    u128 x = (u128)mean_raw << 26;
    u128 one = (u128)1 << 64;
    u128 sum = one, term = one;
    for (u128 n = 1; n <= 16; n++) {
        term = (term * x) >> 64;
        term /= n;
        if (n % 2 == 1) sum = sum >= term ? sum - term : 0;
        else sum += term;
    }
    u128 s = sum < one - 1 ? sum : one - 1;
    for (int i = 0; i < 6; i++) s = (s * s) >> 64;
    return (s > (u128)UINT64_MAX) ? UINT64_MAX : (uint64_t)s;
}

__device__ uint32_t poisson_small(uint64_t mean_raw, SwnPrng* prng) {
    if (mean_raw == 0) return 0;
    uint64_t hi = swn_next_u32(prng);
    uint64_t lo = swn_next_u32(prng);
    u128 u = (u128)((hi << 32) | lo);
    u128 p = (u128)exp_neg_q64(mean_raw);
    u128 cum = p;
    uint32_t k = 0;
    while (u >= cum && k < 200) {
        k += 1;
        p = (p * (u128)mean_raw) >> 32;
        p /= (u128)k;
        cum += p;
    }
    return k;
}

__device__ uint32_t poisson(uint64_t mean_raw, SwnPrng* prng) {
    if (mean_raw <= CHUNK_RAW) return poisson_small(mean_raw, prng);
    uint64_t parts = (mean_raw + CHUNK_RAW - 1) / CHUNK_RAW;
    uint64_t each = mean_raw / parts;
    uint32_t total = 0;
    for (uint64_t i = 0; i < parts; i++) {
        uint32_t k = poisson_small(each, prng);
        total = (total > UINT32_MAX - k) ? UINT32_MAX : total + k;
    }
    return total;
}

__device__ fx magnitude(SwnPrng* prng) {
    fx u = (fx)((int64_t)swn_next_u32(prng) + 1);
    return fx_add(GEO08_LOWER, fx_mul(fx_neg(fx_ln(u)), GEO08_INV_BETA));
}

__device__ fx delay(SwnPrng* prng) {
    fx u = (fx)(int64_t)swn_next_u32(prng);
    fx x = fx_add(FX_ONE, fx_mul(u, GEO08_OMORI_A));
    fx power = fx_exp(fx_mul(fx_ln(x), GEO08_INV_1MP));
    return fx_mul(GEO08_C, fx_sub(power, FX_ONE));
}

struct Agg {
    uint32_t count[CHECKPOINTS];
    uint32_t trig[CHECKPOINTS];
    fx slot_max[CHECKPOINTS];
    fx best;
    fx slot_days;
};

// What `conclude` does with one event, in generation order.
__device__ void account(Agg* a, fx t, fx m, bool triggered) {
    if (m > a->best) a->best = m;
    int64_t sl = fx_div(t, a->slot_days) >> 32;
    if (sl < 0) sl = 0;
    if (sl > CHECKPOINTS - 1) sl = CHECKPOINTS - 1;
    a->count[sl] += 1;
    a->trig[sl] += triggered ? 1 : 0;
    if (m > a->slot_max[sl]) a->slot_max[sl] = m;
}

__device__ void run(const uint8_t* seed, const SwnKeys& keys, uint8_t* digest, int64_t* s_out, uint8_t* scratch) {
    SwnPrng prng;
    swn_prng_init(&prng, seed, 1);
    int64_t* qt = (int64_t*)scratch;
    int64_t* qm = qt + QUEUE;
    Agg a;
    for (int k = 0; k < CHECKPOINTS; k++) { a.count[k] = 0; a.trig[k] = 0; a.slot_max[k] = 0; }
    a.best = 0;
    a.slot_days = fx_ratio(DAYS, CHECKPOINTS);
    uint32_t total = 0;      // events so far (the reference's ev.len())
    uint32_t head = 0;       // next event to process
    bool overflow = false;

    for (int y = 0; y < YEARS; y++) {
        uint32_t n = poisson(GEO08_MU_YEAR[y], &prng);
        for (uint32_t j = 0; j < n; j++) {
            fx u = (fx)(int64_t)swn_next_u32(&prng);
            fx t = fx_add(fx_from_int(GEO08_YEAR_START[y]), fx_mul_int(u, GEO08_YEAR_LEN[y]));
            fx m = magnitude(&prng);
            if (total < MAX_EVENTS) {
                if (total - head >= QUEUE) { overflow = true; }
                else { qt[total % QUEUE] = t; qm[total % QUEUE] = m; }
                account(&a, t, m, false);
                total++;
            }
        }
    }
    fx window = fx_from_int((int)DAYS);
    fx ki = GEO08_KI, alpha = GEO08_ALPHA;
    while (head < total && !overflow) {
        fx et = qt[head % QUEUE], em = qm[head % QUEUE];
        head++;
        fx arg = fx_clamp(fx_mul(alpha, fx_sub(em, m_ref())), fx_from_int(-20), fx_from_int(20));
        fx mean = fx_clamp(fx_mul(ki, fx_exp(arg)), 0, fx_from_int(4096));
        uint32_t kids = poisson(mean > 0 ? (uint64_t)mean : 0, &prng);
        for (uint32_t j = 0; j < kids; j++) {
            fx m = magnitude(&prng);
            fx tau = delay(&prng);
            fx t = fx_add(et, tau);
            if (t < window) {
                if (total < MAX_EVENTS) {
                    if (total - head >= QUEUE) { overflow = true; }
                    else { qt[total % QUEUE] = t; qm[total % QUEUE] = m; }
                    account(&a, t, m, true);
                    total++;
                }
            }
        }
    }
    if (overflow) {
        *s_out = INT64_MIN;
        for (int i = 0; i < 32; i++) digest[i] = 0;
        return;
    }
    B3Hasher h;
    b3_init(&h, keys.trace, B3_DERIVE_KEY_MATERIAL);
    uint32_t cc = 0, ct = 0;
    fx cm = 0;
    for (int k = 0; k < CHECKPOINTS; k++) {
        cc += a.count[k];
        ct += a.trig[k];
        if (a.slot_max[k] > cm) cm = a.slot_max[k];
        uint8_t cp[18];
        int o = 0;
        uint16_t kk = (uint16_t)(k + 1);
        cp[o++] = (uint8_t)kk; cp[o++] = (uint8_t)(kk >> 8);
        for (int i = 0; i < 4; i++) cp[o++] = (uint8_t)(cc >> (8 * i));
        for (int i = 0; i < 8; i++) cp[o++] = (uint8_t)((uint64_t)cm >> (8 * i));
        for (int i = 0; i < 4; i++) cp[o++] = (uint8_t)(ct >> (8 * i));
        b3_update(&h, cp, 18);
    }
    b3_finalize(&h, digest);
    *s_out = a.best & ~(int64_t)0xFFFF;
}

}  // namespace geo08
