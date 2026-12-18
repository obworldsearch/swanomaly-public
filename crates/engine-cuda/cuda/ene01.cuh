// ENE-01 v1 on the GPU: cascading failures of a 46-node tree power grid, greedy priority max-flow dispatch per generation (tables/ene-01/v1), bit for bit with the Rust
// reference. Computes the trace digest D and S = shed / demand. The isolated-generator descriptor is not computed.
#pragma once
#include "swn_prng.cuh"
#include "swn_blake3.cuh"

namespace ene01 {

constexpr int NODES = 46, LINES = 45, GEN_FIRST = 10, GEN_LAST = 21, G_MAX = 64, CHECKPOINTS = 64;
constexpr int64_t LOAD_SCALE_RAW = 59055800320LL;

SWN_HD int level_of(int v) {
    const int ls[5] = {0, 1, 4, 10, 22};
    for (int i = 4; i >= 0; i--) if (v >= ls[i]) return i;
    return 0;
}
SWN_HD int parent_of(int v) {
    const int ls[5] = {0, 1, 4, 10, 22};
    int l = level_of(v);
    return l <= 1 ? 0 : ls[l - 1] + (v - ls[l]) / 2;
}
SWN_HD bool is_generator(int v) { return v >= GEN_FIRST && v <= GEN_LAST; }

// Neighbours of v in increasing index order: the parent, then the children (at most 3).
SWN_HD int neighbours(int v, int* nb) {
    const int ls[5] = {0, 1, 4, 10, 22};
    int n = 0;
    if (v != 0) nb[n++] = parent_of(v);
    int l = level_of(v);
    if (l >= 4) return n;
    if (v == 0) { nb[n++] = 1; nb[n++] = 2; nb[n++] = 3; return n; }
    int o = v - ls[l];
    int c = ls[l + 1] + 2 * o;
    nb[n++] = c; nb[n++] = c + 1;
    return n;
}

SWN_HD int64_t line_limit(int level_of_child) {
    switch (level_of_child) {
        case 1: return fx_ratio(15620, 1);
        case 2: return fx_ratio(77487, 10);
        case 3: return fx_ratio(38129, 10);
        default: return fx_ratio(18449, 10);
    }
}

// Greedy maximum flow in priority order (convention 1); returns the served load and fills flow.
__device__ int64_t dispatch(const int64_t* demand, const bool* out, int64_t* flow) {
    for (int e = 0; e < LINES; e++) flow[e] = 0;
    int64_t used[NODES];
    for (int i = 0; i < NODES; i++) used[i] = 0;
    const int64_t pmax = fx_ratio(26239, 10);
    int64_t served = 0;
    for (int j = 0; j < NODES; j++) {
        if (is_generator(j) || demand[j] <= 0) continue;
        int64_t need = demand[j];
        while (need > 0) {
            int prev[NODES];
            bool seen[NODES];
            int queue[NODES];
            for (int i = 0; i < NODES; i++) { prev[i] = -1; seen[i] = false; }
            int head = 0, tail = 0;
            for (int g = GEN_FIRST; g <= GEN_LAST; g++) {
                if (used[g] < pmax) { seen[g] = true; queue[tail++] = g; }
            }
            bool found = false;
            while (head < tail && !found) {
                int u = queue[head++];
                int nb[4];
                int nn = neighbours(u, nb);
                for (int t = 0; t < nn; t++) {
                    int v = nb[t];
                    if (seen[v]) continue;
                    bool up = (parent_of(u) == v && u != 0);
                    int child = up ? u : v;
                    int e = child - 1;
                    if (out[e]) continue;
                    int64_t cap = line_limit(level_of(child));
                    int64_t residual = up ? cap - flow[e] : cap + flow[e];
                    if (residual <= 0) continue;
                    seen[v] = true;
                    prev[v] = u;
                    queue[tail++] = v;
                    if (v == j) { found = true; break; }
                }
            }
            if (!found) break;
            int64_t amount = need;
            int v = j;
            while (prev[v] != -1) {
                int u = prev[v];
                bool up = (parent_of(u) == v && u != 0);
                int child = up ? u : v;
                int e = child - 1;
                int64_t cap = line_limit(level_of(child));
                int64_t residual = up ? cap - flow[e] : cap + flow[e];
                if (residual < amount) amount = residual;
                v = u;
            }
            if (pmax - used[v] < amount) amount = pmax - used[v];
            v = j;
            while (prev[v] != -1) {
                int u = prev[v];
                bool up = (parent_of(u) == v && u != 0);
                int child = up ? u : v;
                int e = child - 1;
                if (up) flow[e] += amount; else flow[e] -= amount;
                v = u;
            }
            used[v] += amount;
            need -= amount;
            served += amount;
        }
    }
    return served;
}

SWN_HD void put64(uint8_t* b, int& o, int64_t v) { for (int i = 0; i < 8; i++) b[o++] = (uint8_t)((uint64_t)v >> (8 * i)); }

__device__ void checkpoint(uint8_t* cp, int slot, const bool* out, int64_t served, int64_t total_demand, uint8_t last_over) {
    int o = 0;
    cp[o++] = (uint8_t)slot;
    uint8_t m[6] = {0, 0, 0, 0, 0, 0};
    for (int e = 0; e < LINES; e++) if (out[e]) m[e / 8] |= (uint8_t)(1 << (e % 8));
    for (int i = 0; i < 6; i++) cp[o++] = m[i];
    put64(cp, o, served);
    put64(cp, o, total_demand - served);
    cp[o++] = last_over;
}

__device__ void run(const uint8_t* seed, const SwnKeys& keys, uint8_t* digest, int64_t* s_out, uint8_t* scratch) {
    SwnPrng s1, s2, s3;
    swn_prng_init(&s1, seed, 1);
    swn_prng_init(&s2, seed, 2);
    swn_prng_init(&s3, seed, 3);
    const fx mean = fx_mul(fx_from_int(74), LOAD_SCALE_RAW);
    const fx lo = fx_ratio(1, 10), span = fx_ratio(9, 5);
    int64_t demand[NODES];
    int64_t total = 0;
    for (int v = 0; v < NODES; v++) {
        demand[v] = 0;
        if (is_generator(v)) continue;
        fx r = fx_add(lo, fx_mul(span, (fx)(int64_t)swn_next_u32(&s1)));
        demand[v] = fx_mul(mean, r);
        total += demand[v];
    }
    bool out[LINES];
    const fx p0 = fx_ratio(1, 10000);
    for (int e = 0; e < LINES; e++) out[e] = (fx)(int64_t)swn_next_u32(&s2) < p0;
    int64_t served = 0;
    uint8_t last_over = 0;
    int generation = 0;
    uint32_t tripping = 0;
    bool finished = false;
    B3Hasher h;
    b3_init(&h, keys.trace, B3_DERIVE_KEY_MATERIAL);
    uint8_t cp[24];
    while (!finished && generation < G_MAX) {
        int64_t flow[LINES];
        served = dispatch(demand, out, flow);
        bool over[LINES];
        int count = 0;
        for (int child = 1; child < NODES; child++) {
            int e = child - 1;
            i128 cap = (i128)line_limit(level_of(child));
            i128 af = (i128)(flow[e] < 0 ? -flow[e] : flow[e]);
            over[e] = !out[e] && af * 100 >= cap * 99;
            count += over[e] ? 1 : 0;
        }
        last_over = (uint8_t)(count > 255 ? 255 : count);
        bool any = false;
        for (int e = 0; e < LINES; e++) {
            fx draw = (fx)(int64_t)swn_next_u32(&s3);
            if (over[e] && draw < FX_ONE) { out[e] = true; any = true; }
        }
        tripping += any ? 1 : 0;
        checkpoint(cp, generation, out, served, total, last_over);
        b3_update(&h, cp, 24);
        generation++;
        finished = !any || generation >= G_MAX;
    }
    if (tripping >= (uint32_t)G_MAX) {
        int64_t flow[LINES];
        served = dispatch(demand, out, flow);
    }
    for (int slot = generation; slot < CHECKPOINTS; slot++) {
        checkpoint(cp, slot, out, served, total, last_over);
        b3_update(&h, cp, 24);
    }
    b3_finalize(&h, digest);
    fx shed = fx_div(total - served, total > 1 ? total : 1);
    *s_out = fx_clamp(shed, 0, FX_ONE);
}

}  // namespace ene01
