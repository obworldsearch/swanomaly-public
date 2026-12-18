// ATM-03 v1 on the GPU: extreme rainfall from two space-time Neyman-Scott processes on a 32 x 32 grid over 768 hours, plus the daily Tmax series (tables/atm-03/v1), bit for bit
// with the Rust reference. Computes the trace digest D and S (the largest 24-hour accumulation, Q16.16 mm shifted to Q32.32). The hourly rain field (768 x 1024 x int32 = 3 MiB)
// lives in the per-thread scratch. Descriptor statistics (wet hours, area, peak hour) are not computed. The robustness variants (factors) are not part of the engine.
// Constants are the frozen values of tables/atm-03/v1/src/lib.rs.
#pragma once
#include "swn_prng.cuh"
#include "swn_blake3.cuh"

namespace atm03 {

constexpr int NG = 32, POINTS = NG * NG, SIDE_KM = 64, STORM_BUFFER_KM = 250, CELL_BUFFER_KM = 20, SPIN_UP_HOURS = 240, HOURS = 768, WINDOW = 24, FIRST_OBSERVED = WINDOW - 1;
constexpr int DAYS = HOURS / 24, FIRST_DAY_OF_YEAR = 182, TEMP_SPIN_UP_DAYS = 60, CHECKPOINT_EVERY = 12, CHECKPOINTS = HOURS / CHECKPOINT_EVERY, BLOCKS = 8;
constexpr uint64_t CELL_BUDGET = 700000;
constexpr size_t SCRATCH = (size_t)HOURS * POINTS * 4;

__device__ __constant__ int64_t MEAN_GAP[2] = {1410319046524LL, 39458384876LL};
__device__ __constant__ int64_t INV_BETA[2] = {183545610940LL, 10657487087LL};
__device__ __constant__ int64_t INV_ETA[2] = {1020182256LL, 110127367LL};
__device__ __constant__ int STORM_CAP[2] = {21, 215};
constexpr int64_t ZETA_C = 829335844LL, INV_PHI_S = 218018644467LL, INV_PHI_C = 18122224878LL, THETA = 89335319757LL, SD_W = 8261534547LL;
constexpr int64_t SEAS_SIN = 9019431322LL, SEAS_COS = 20186346291LL, TMAX_0 = 82892868813LL, TMAX_PC1 = -6356551598LL, TMAX_RAIN = -12154757LL, ANGLE_PER_DAY = 73934453LL;
__device__ __constant__ int64_t AR[4] = {3307124818LL, -558345748LL, 317827580LL, 167503725LL};

struct Storm { fx t, x, y, r; };

SWN_HD fx square(fx v) { return fx_mul(v, v); }
SWN_HD fx unit_exponential(SwnPrng* p) { return fx_neg(fx_ln((fx)((int64_t)swn_next_u32(p) + 1))); }
SWN_HD fx grid_coord(int i) { return fx_from_int(2 * i + 1); }
SWN_HD bool c_outside(fx c, fx rc) { return fx_add(c, rc) < FX_ONE || fx_sub(c, rc) > fx_from_int(SIDE_KM - 1); }

// Storms of one type in time order; returns the count (the cap truncation flag is not needed by the engine).
__device__ int make_storms(const uint8_t* seed, int ty, Storm* out) {
    SwnPrng src;
    swn_prng_init(&src, seed, 1 + (uint64_t)ty);
    fx side = fx_from_int(SIDE_KM + 2 * STORM_BUFFER_KM);
    fx lo = fx_from_int(-STORM_BUFFER_KM);
    fx end = fx_from_int(HOURS);
    fx t = fx_from_int(-SPIN_UP_HOURS);
    int n = 0;
    for (;;) {
        t = fx_add(t, fx_mul(MEAN_GAP[ty], unit_exponential(&src)));
        if (t >= end) return n;
        if (n == STORM_CAP[ty]) return n;
        fx x = fx_add(lo, fx_mul(side, (fx)(int64_t)swn_next_u32(&src)));
        fx y = fx_add(lo, fx_mul(side, (fx)(int64_t)swn_next_u32(&src)));
        fx r = fx_mul(INV_PHI_S, unit_exponential(&src));
        out[n].t = t; out[n].x = x; out[n].y = y; out[n].r = r;
        n++;
    }
}

__device__ void rasterise(int32_t* bins, const Storm& storm, fx cx, fx cy, fx rc, fx ts, fx te, fx intensity) {
    fx end = fx_from_int(HOURS);
    if (te <= 0 || ts >= end) return;
    int64_t first = (ts >> 32) > 0 ? (ts >> 32) : 0;
    int64_t last_excl = (te >> 32) + ((te & 0xFFFFFFFFLL) > 0 ? 1 : 0);
    if (last_excl > HOURS) last_excl = HOURS;
    int dh[8];
    int32_t dd[8];
    int n = 0;
    int64_t h = first;
    while (h < last_excl && n < 8) {
        fx hs = fx_from_int((int)h);
        fx overlap = fx_sub(fx_min(te, fx_add(hs, FX_ONE)), fx_max(ts, hs));
        if (overlap > 0) {
            int64_t dv = fx_mul(intensity, overlap) >> 16;
            int32_t d = (dv > (int64_t)INT32_MAX || dv < (int64_t)INT32_MIN) ? INT32_MAX : (int32_t)dv;  // try_from(...).unwrap_or(i32::MAX)
            if (d > 0) { dh[n] = (int)h; dd[n] = d; n++; }
        }
        h++;
    }
    if (n == 0) return;
    fx rc2 = square(rc), rs2 = square(storm.r);
    auto range = [&](fx c, int* a0, int* a1) {
        int64_t lo = (fx_sub(fx_sub(c, rc), FX_ONE) >> 32) >> 1;
        int64_t hi = ((fx_sub(fx_add(c, rc), FX_ONE) >> 32) >> 1) + 1;
        const int64_t mx = NG - 1;
        int64_t l = lo < 0 ? 0 : (lo > mx ? mx : lo);
        int64_t hh = hi < -1 ? -1 : (hi > mx ? mx : hi);
        *a0 = (int)l;
        *a1 = hh < 0 ? 0 : (int)hh;  // usize::try_from(-1) fails: 0
    };
    int ix0, ix1, iy0, iy1;
    range(cx, &ix0, &ix1);
    range(cy, &iy0, &iy1);
    if (c_outside(cx, rc) || c_outside(cy, rc)) return;
    uint16_t covered[POINTS];
    int nc = 0;
    for (int iy = iy0; iy <= iy1; iy++) {
        fx py = grid_coord(iy);
        fx dyc = square(fx_sub(py, cy)), dys = square(fx_sub(py, storm.y));
        for (int ix = ix0; ix <= ix1; ix++) {
            fx px = grid_coord(ix);
            if (fx_add(dyc, square(fx_sub(px, cx))) > rc2 || fx_add(dys, square(fx_sub(px, storm.x))) > rs2) continue;
            covered[nc++] = (uint16_t)(iy * NG + ix);
        }
    }
    for (int k = 0; k < n; k++) {
        int32_t* row = bins + (size_t)dh[k] * POINTS;
        for (int i = 0; i < nc; i++) {
            int64_t v = (int64_t)row[covered[i]] + (int64_t)dd[k];
            row[covered[i]] = v > (int64_t)INT32_MAX ? INT32_MAX : (int32_t)v;  // saturating_add (the depths are positive)
        }
    }
}

// The cells of one storm; returns false when the cell budget is exceeded (the engine library then computes the attempt on the CPU, which reports the error).
__device__ bool make_cells(const uint8_t* seed, int ty, int index, const Storm& storm, int32_t* bins, uint64_t* generated_total) {
    fx dlo = fx_from_int(-CELL_BUFFER_KM), dhi = fx_from_int(SIDE_KM + CELL_BUFFER_KM);
    fx x0 = fx_max(fx_sub(storm.x, storm.r), dlo), x1 = fx_min(fx_add(storm.x, storm.r), dhi);
    fx y0 = fx_max(fx_sub(storm.y, storm.r), dlo), y1 = fx_min(fx_add(storm.y, storm.r), dhi);
    if (x0 >= x1 || y0 >= y1) return true;
    fx width = fx_sub(x1, x0), height = fx_sub(y1, y0);
    fx rate_x = fx_mul(ZETA_C, height);
    if (rate_x <= 0) return true;
    fx mu = fx_mul(rate_x, width);
    fx bound = fx_add(mu, fx_mul_int(fx_sqrt(mu), 10));
    int64_t cap_i = (bound >> 32) + ((bound & 0xFFFFFFFFLL) > 0 ? 1 : 0);
    int64_t cap = cap_i < 0 ? 0 : cap_i;
    SwnPrng src;
    swn_prng_init(&src, seed, (ty == 0 ? ((uint64_t)1 << 20) : ((uint64_t)1 << 21)) + (uint64_t)index);
    fx x = x0;
    int64_t generated = 0;
    for (;;) {
        x = fx_add(x, fx_div(unit_exponential(&src), rate_x));
        if (x >= x1) return true;
        if (generated == cap) return true;
        if (++(*generated_total) > CELL_BUDGET) return false;
        fx y = fx_add(y0, fx_mul(height, (fx)(int64_t)swn_next_u32(&src)));
        fx r = fx_mul(INV_PHI_C, unit_exponential(&src));
        fx lag = fx_mul(INV_BETA[ty], unit_exponential(&src));
        fx life = fx_mul(INV_ETA[ty], unit_exponential(&src));
        fx intensity = fx_mul(THETA, unit_exponential(&src));
        generated++;
        fx ts = fx_add(storm.t, lag);
        rasterise(bins, storm, x, y, r, ts, fx_add(ts, life), intensity);
    }
}

SWN_HD void put16(uint8_t* b, int& o, uint16_t v) { b[o++] = (uint8_t)v; b[o++] = (uint8_t)(v >> 8); }
SWN_HD void put32(uint8_t* b, int& o, uint32_t v) { for (int i = 0; i < 4; i++) b[o++] = (uint8_t)(v >> (8 * i)); }
SWN_HD void put64(uint8_t* b, int& o, int64_t v) { for (int i = 0; i < 8; i++) b[o++] = (uint8_t)((uint64_t)v >> (8 * i)); }

__device__ void run(const uint8_t* seed, const SwnKeys& keys, uint8_t* digest, int64_t* s_out, uint8_t* scratch) {
    int32_t* bins = (int32_t*)scratch;
    for (size_t i = 0; i < (size_t)HOURS * POINTS; i++) bins[i] = 0;
    Storm s1[21], s2[215];
    int n1 = make_storms(seed, 0, s1);
    int n2 = make_storms(seed, 1, s2);
    uint64_t generated_total = 0;
    for (int i = 0; i < n1; i++)
        if (!make_cells(seed, 0, i, s1[i], bins, &generated_total)) { *s_out = INT64_MIN; for (int k = 0; k < 32; k++) digest[k] = 0; return; }
    for (int i = 0; i < n2; i++)
        if (!make_cells(seed, 1, i, s2[i], bins, &generated_total)) { *s_out = INT64_MIN; for (int k = 0; k < 32; k++) digest[k] = 0; return; }
    // daily domain-mean rain (Q32.32 mm) from the observed rain
    fx daily[DAYS];
    for (int d = 0; d < DAYS; d++) {
        int64_t total = 0;
        for (int h = d * 24; h < (d + 1) * 24; h++)
            for (int p = 0; p < POINTS; p++) total += (int64_t)bins[(size_t)h * POINTS + p];
        daily[d] = (fx)(total << 6);
    }
    // Tmax series: AR(4) noise from substream 0 (Box-Muller pairs: the first of a pair, then its spare)
    fx tmax[DAYS];
    {
        SwnPrng src;
        swn_prng_init(&src, seed, 0);
        fx a[4] = {0, 0, 0, 0};
        fx spare = 0;
        bool have_spare = false;
        for (int k = 0; k < TEMP_SPIN_UP_DAYS + DAYS; k++) {
            fx xi;
            if (have_spare) { xi = spare; have_spare = false; }
            else { fx x, y; swn_normal_pair(&src, &x, &y); spare = y; have_spare = true; xi = x; }
            fx next = fx_mul(SD_W, xi);
            for (int c = 0; c < 4; c++) next = fx_add(next, fx_mul(AR[c], a[c]));
            a[3] = a[2]; a[2] = a[1]; a[1] = a[0]; a[0] = next;
            if (k >= TEMP_SPIN_UP_DAYS) {
                int d = k - TEMP_SPIN_UP_DAYS;
                fx angle = fx_mul_int(ANGLE_PER_DAY, FIRST_DAY_OF_YEAR + d);
                fx sn, cs;
                fx_sin_cos(angle, &sn, &cs);
                fx z = fx_add(fx_add(fx_mul(SEAS_SIN, sn), fx_mul(SEAS_COS, cs)), next);
                tmax[d] = fx_add(fx_add(TMAX_0, fx_mul(TMAX_PC1, z)), fx_mul(TMAX_RAIN, daily[d]));
            }
        }
    }
    // sweep
    int64_t sums[POINTS];
    for (int p = 0; p < POINTS; p++) sums[p] = 0;
    int64_t peak = INT64_MIN;
    B3Hasher h;
    b3_init(&h, keys.trace, B3_DERIVE_KEY_MATERIAL);
    uint8_t cp[4 + 8 + 4 + 4 + 2 * BLOCKS * BLOCKS];
    for (int hr = 0; hr < HOURS; hr++) {
        const int32_t* row = bins + (size_t)hr * POINTS;
        const int32_t* old = hr >= WINDOW ? bins + (size_t)(hr - WINDOW) * POINTS : nullptr;
        for (int p = 0; p < POINTS; p++) {
            int64_t sum = sums[p] + (int64_t)row[p];
            if (old) sum -= (int64_t)old[p];
            sums[p] = sum;
            if (hr >= FIRST_OBSERVED && sum > peak) peak = sum;
        }
        if ((hr + 1) % CHECKPOINT_EVERY == 0) {
            int64_t running = hr >= FIRST_OBSERVED ? peak : 0;
            fx end_of_hour = fx_from_int(hr + 1);
            uint32_t started = 0;
            for (int i = 0; i < n1; i++) started += s1[i].t < end_of_hour ? 1 : 0;
            for (int i = 0; i < n2; i++) started += s2[i].t < end_of_hour ? 1 : 0;
            fx day_tmax = tmax[hr / 24];
            int o = 0;
            put32(cp, o, (uint32_t)hr);
            put64(cp, o, running << 16);
            int64_t t32 = day_tmax >> 16;
            int32_t tm = t32 > (int64_t)INT32_MAX ? INT32_MAX : (t32 < (int64_t)INT32_MIN ? INT32_MIN : (int32_t)t32);
            put32(cp, o, (uint32_t)tm);
            put32(cp, o, started);
            for (int by = 0; by < BLOCKS; by++) {
                for (int bx = 0; bx < BLOCKS; bx++) {
                    int64_t m = 0;
                    for (int iy = 4 * by; iy < 4 * by + 4; iy++)
                        for (int ix = 4 * bx; ix < 4 * bx + 4; ix++) { int64_t v = sums[iy * NG + ix]; if (v > m) m = v; }
                    int64_t q = (m * 10) >> 16;
                    put16(cp, o, (uint16_t)(q < 0 ? 0 : (q > 65535 ? 65535 : q)));
                }
            }
            b3_update(&h, cp, (uint32_t)o);
        }
    }
    b3_finalize(&h, digest);
    *s_out = peak << 16;
}


// ---- Block-per-attempt version (ADR-free engine change, an internal working paper): 64 threads cooperate on one attempt. ----
// The result is bit-identical to `run`: the rain field is a saturating sum of positive depths (order independent), the cell budget is a total, the
// sweep and the checkpoints are computed per 4 x 4 block of cells and combined in the same order by thread 0.
constexpr int NT = 64;  // threads per block, the host's THREADS_PER_BLOCK
constexpr size_t PEAK_BYTES = (size_t)CHECKPOINTS * NT * 8, Q_BYTES = (size_t)CHECKPOINTS * NT * 2;
constexpr size_t BLOCK_SCRATCH = SCRATCH + PEAK_BYTES + Q_BYTES;
static_assert(BLOCK_SCRATCH % NT == 0, "scratch per thread must be whole");

__device__ __forceinline__ void sat_add_i32(int32_t* p, int32_t d) {
    int old = *p;
    for (;;) {
        int64_t v = (int64_t)old + (int64_t)d;
        int nv = v > (int64_t)INT32_MAX ? INT32_MAX : (int)v;  // saturating_add (the depths are positive)
        int prev = atomicCAS((int*)p, old, nv);
        if (prev == old) return;
        old = prev;
    }
}

// `rasterise` with the same arithmetic; only the accumulation is an atomic saturating add.
__device__ void rasterise_atomic(int32_t* bins, const Storm& storm, fx cx, fx cy, fx rc, fx ts, fx te, fx intensity) {
    fx end = fx_from_int(HOURS);
    if (te <= 0 || ts >= end) return;
    int64_t first = (ts >> 32) > 0 ? (ts >> 32) : 0;
    int64_t last_excl = (te >> 32) + ((te & 0xFFFFFFFFLL) > 0 ? 1 : 0);
    if (last_excl > HOURS) last_excl = HOURS;
    int dh[8];
    int32_t dd[8];
    int n = 0;
    int64_t h = first;
    while (h < last_excl && n < 8) {
        fx hs = fx_from_int((int)h);
        fx overlap = fx_sub(fx_min(te, fx_add(hs, FX_ONE)), fx_max(ts, hs));
        if (overlap > 0) {
            int64_t dv = fx_mul(intensity, overlap) >> 16;
            int32_t d = (dv > (int64_t)INT32_MAX || dv < (int64_t)INT32_MIN) ? INT32_MAX : (int32_t)dv;
            if (d > 0) { dh[n] = (int)h; dd[n] = d; n++; }
        }
        h++;
    }
    if (n == 0) return;
    fx rc2 = square(rc), rs2 = square(storm.r);
    auto range = [&](fx c, int* a0, int* a1) {
        int64_t lo = (fx_sub(fx_sub(c, rc), FX_ONE) >> 32) >> 1;
        int64_t hi = ((fx_sub(fx_add(c, rc), FX_ONE) >> 32) >> 1) + 1;
        const int64_t mx = NG - 1;
        int64_t l = lo < 0 ? 0 : (lo > mx ? mx : lo);
        int64_t hh = hi < -1 ? -1 : (hi > mx ? mx : hi);
        *a0 = (int)l;
        *a1 = hh < 0 ? 0 : (int)hh;
    };
    int ix0, ix1, iy0, iy1;
    range(cx, &ix0, &ix1);
    range(cy, &iy0, &iy1);
    if (c_outside(cx, rc) || c_outside(cy, rc)) return;
    uint16_t covered[POINTS];
    int nc = 0;
    for (int iy = iy0; iy <= iy1; iy++) {
        fx py = grid_coord(iy);
        fx dyc = square(fx_sub(py, cy)), dys = square(fx_sub(py, storm.y));
        for (int ix = ix0; ix <= ix1; ix++) {
            fx px = grid_coord(ix);
            if (fx_add(dyc, square(fx_sub(px, cx))) > rc2 || fx_add(dys, square(fx_sub(px, storm.x))) > rs2) continue;
            covered[nc++] = (uint16_t)(iy * NG + ix);
        }
    }
    for (int k = 0; k < n; k++) {
        int32_t* row = bins + (size_t)dh[k] * POINTS;
        for (int i = 0; i < nc; i++) sat_add_i32(row + covered[i], dd[k]);
    }
}

// `make_cells` with a shared cell counter. Returns false when the total of cells (all threads) exceeds the budget or another thread has already failed.
__device__ bool make_cells_block(const uint8_t* seed, int ty, int index, const Storm& storm, int32_t* bins, unsigned long long* total, volatile int* fail) {
    fx dlo = fx_from_int(-CELL_BUFFER_KM), dhi = fx_from_int(SIDE_KM + CELL_BUFFER_KM);
    fx x0 = fx_max(fx_sub(storm.x, storm.r), dlo), x1 = fx_min(fx_add(storm.x, storm.r), dhi);
    fx y0 = fx_max(fx_sub(storm.y, storm.r), dlo), y1 = fx_min(fx_add(storm.y, storm.r), dhi);
    if (x0 >= x1 || y0 >= y1) return true;
    fx width = fx_sub(x1, x0), height = fx_sub(y1, y0);
    fx rate_x = fx_mul(ZETA_C, height);
    if (rate_x <= 0) return true;
    fx mu = fx_mul(rate_x, width);
    fx bound = fx_add(mu, fx_mul_int(fx_sqrt(mu), 10));
    int64_t cap_i = (bound >> 32) + ((bound & 0xFFFFFFFFLL) > 0 ? 1 : 0);
    int64_t cap = cap_i < 0 ? 0 : cap_i;
    SwnPrng src;
    swn_prng_init(&src, seed, (ty == 0 ? ((uint64_t)1 << 20) : ((uint64_t)1 << 21)) + (uint64_t)index);
    fx x = x0;
    int64_t generated = 0;
    for (;;) {
        x = fx_add(x, fx_div(unit_exponential(&src), rate_x));
        if (x >= x1) return true;
        if (generated == cap) return true;
        if (atomicAdd(total, 1ull) + 1ull > CELL_BUDGET) { *fail = 1; return false; }
        if ((generated & 255) == 255 && *fail) return false;
        fx y = fx_add(y0, fx_mul(height, (fx)(int64_t)swn_next_u32(&src)));
        fx r = fx_mul(INV_PHI_C, unit_exponential(&src));
        fx lag = fx_mul(INV_BETA[ty], unit_exponential(&src));
        fx life = fx_mul(INV_ETA[ty], unit_exponential(&src));
        fx intensity = fx_mul(THETA, unit_exponential(&src));
        generated++;
        fx ts = fx_add(storm.t, lag);
        rasterise_atomic(bins, storm, x, y, r, ts, fx_add(ts, life), intensity);
    }
}

// One attempt by the 64 threads of the block. `scratch` is this block's BLOCK_SCRATCH bytes: the rain field, then the per-checkpoint peaks and quantised block maxima.
__device__ void run_block(const uint8_t* seed, const SwnKeys& keys, uint8_t* digest, int64_t* s_out, uint8_t* scratch) {
    if (blockDim.x != NT) { if (threadIdx.x == 0) *s_out = INT64_MIN; return; }
    __shared__ Storm sh_storms[21 + 215];
    __shared__ int sh_n1, sh_n2, sh_next, sh_fail;
    __shared__ unsigned long long sh_total;
    __shared__ fx sh_daily[DAYS];
    __shared__ fx sh_tmax[DAYS];
    const int tid = threadIdx.x;
    int32_t* bins = (int32_t*)scratch;
    int64_t* peakcp = (int64_t*)(scratch + SCRATCH);
    uint16_t* qcp = (uint16_t*)(scratch + SCRATCH + PEAK_BYTES);
    if (tid == 0) { sh_next = 0; sh_fail = 0; sh_total = 0; }
    for (size_t i = tid; i < (size_t)HOURS * POINTS; i += NT) bins[i] = 0;
    if (tid == 0) sh_n1 = make_storms(seed, 0, sh_storms);
    if (tid == 1) sh_n2 = make_storms(seed, 1, sh_storms + 21);
    __syncthreads();
    const int n1 = sh_n1, n2 = sh_n2;
    for (;;) {
        int u = atomicAdd(&sh_next, 1);
        if (u >= n1 + n2) break;
        if (sh_fail) break;
        bool ok = u < n1 ? make_cells_block(seed, 0, u, sh_storms[u], bins, &sh_total, &sh_fail)
                         : make_cells_block(seed, 1, u - n1, sh_storms[21 + (u - n1)], bins, &sh_total, &sh_fail);
        if (!ok) break;
    }
    __syncthreads();
    if (sh_fail) {
        if (tid == 0) { *s_out = INT64_MIN; for (int k = 0; k < 32; k++) digest[k] = 0; }
        return;
    }
    if (tid < DAYS) {
        int64_t total = 0;
        for (int h = tid * 24; h < (tid + 1) * 24; h++)
            for (int p = 0; p < POINTS; p++) total += (int64_t)bins[(size_t)h * POINTS + p];
        sh_daily[tid] = (fx)(total << 6);
    }
    __syncthreads();
    if (tid == 0) {
        SwnPrng src;
        swn_prng_init(&src, seed, 0);
        fx a[4] = {0, 0, 0, 0};
        fx spare = 0;
        bool have_spare = false;
        for (int k = 0; k < TEMP_SPIN_UP_DAYS + DAYS; k++) {
            fx xi;
            if (have_spare) { xi = spare; have_spare = false; }
            else { fx x, y; swn_normal_pair(&src, &x, &y); spare = y; have_spare = true; xi = x; }
            fx next = fx_mul(SD_W, xi);
            for (int c = 0; c < 4; c++) next = fx_add(next, fx_mul(AR[c], a[c]));
            a[3] = a[2]; a[2] = a[1]; a[1] = a[0]; a[0] = next;
            if (k >= TEMP_SPIN_UP_DAYS) {
                int d = k - TEMP_SPIN_UP_DAYS;
                fx angle = fx_mul_int(ANGLE_PER_DAY, FIRST_DAY_OF_YEAR + d);
                fx sn, cs;
                fx_sin_cos(angle, &sn, &cs);
                fx z = fx_add(fx_add(fx_mul(SEAS_SIN, sn), fx_mul(SEAS_COS, cs)), next);
                sh_tmax[d] = fx_add(fx_add(TMAX_0, fx_mul(TMAX_PC1, z)), fx_mul(TMAX_RAIN, sh_daily[d]));
            }
        }
    }
    // sweep: thread t owns the 4 x 4 block (by, bx) = (t / 8, t % 8) of cells
    {
        const int by = tid / BLOCKS, bx = tid % BLOCKS;
        int64_t sums[16];
        for (int j = 0; j < 16; j++) sums[j] = 0;
        int64_t peak = INT64_MIN;
        for (int hr = 0; hr < HOURS; hr++) {
            const int32_t* row = bins + (size_t)hr * POINTS;
            const int32_t* old = hr >= WINDOW ? bins + (size_t)(hr - WINDOW) * POINTS : nullptr;
            for (int j = 0; j < 16; j++) {
                int p = (4 * by + (j >> 2)) * NG + 4 * bx + (j & 3);
                int64_t sum = sums[j] + (int64_t)row[p];
                if (old) sum -= (int64_t)old[p];
                sums[j] = sum;
                if (hr >= FIRST_OBSERVED && sum > peak) peak = sum;
            }
            if ((hr + 1) % CHECKPOINT_EVERY == 0) {
                int64_t m = 0;
                for (int j = 0; j < 16; j++) if (sums[j] > m) m = sums[j];
                int64_t q = (m * 10) >> 16;
                int k = (hr + 1) / CHECKPOINT_EVERY - 1;
                qcp[k * NT + tid] = (uint16_t)(q < 0 ? 0 : (q > 65535 ? 65535 : q));
                peakcp[k * NT + tid] = peak;
            }
        }
    }
    __syncthreads();
    if (tid == 0) {
        B3Hasher h;
        b3_init(&h, keys.trace, B3_DERIVE_KEY_MATERIAL);
        uint8_t cp[4 + 8 + 4 + 4 + 2 * BLOCKS * BLOCKS];
        int64_t last_peak = INT64_MIN;
        for (int k = 0; k < CHECKPOINTS; k++) {
            int hr = (k + 1) * CHECKPOINT_EVERY - 1;
            int64_t peak = INT64_MIN;
            for (int t = 0; t < NT; t++) { int64_t v = peakcp[k * NT + t]; if (v > peak) peak = v; }
            last_peak = peak;
            int64_t running = hr >= FIRST_OBSERVED ? peak : 0;
            fx end_of_hour = fx_from_int(hr + 1);
            uint32_t started = 0;
            for (int i = 0; i < n1; i++) started += sh_storms[i].t < end_of_hour ? 1 : 0;
            for (int i = 0; i < n2; i++) started += sh_storms[21 + i].t < end_of_hour ? 1 : 0;
            fx day_tmax = sh_tmax[hr / 24];
            int o = 0;
            put32(cp, o, (uint32_t)hr);
            put64(cp, o, running << 16);
            int64_t t32 = day_tmax >> 16;
            int32_t tm = t32 > (int64_t)INT32_MAX ? INT32_MAX : (t32 < (int64_t)INT32_MIN ? INT32_MIN : (int32_t)t32);
            put32(cp, o, (uint32_t)tm);
            put32(cp, o, started);
            for (int by = 0; by < BLOCKS; by++)
                for (int bx = 0; bx < BLOCKS; bx++) put16(cp, o, qcp[k * NT + by * BLOCKS + bx]);
            b3_update(&h, cp, (uint32_t)o);
        }
        b3_finalize(&h, digest);
        *s_out = last_peak << 16;
    }
}

}  // namespace atm03
