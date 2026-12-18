// CYB-01 v1 on the GPU: a compromise cascade on a synthetic scale-free-like graph of 10,000 nodes (tables/cyb-01/v1), bit for bit with the Rust reference.
// Computes the trace digest D and S (the peak compromised share). The graph (stubs, pairing, adjacency), the status vector and the per-edge transmission memory live in the
// per-thread scratch; an attempt with more than MAX_STUBS stubs reports s = INT64_MIN and the engine library computes it on the CPU.
#pragma once
#include "swn_prng.cuh"
#include "swn_blake3.cuh"
#include "cyb01_constants.cuh"

namespace cyb01 {

constexpr int NODES = 10000, K_MAX = 100, CHECKPOINTS = 64, H_STEPS = 256, CHECKPOINT_EVERY = H_STEPS / CHECKPOINTS, PAIR_RETRIES = 8;
constexpr int MAX_STUBS = 65536;
constexpr const char* STATE_TAG = "swanomaly/v1/cyb-01/state";

// scratch layout (bytes): stubs u16, adj u16, memo u64, start u32 (NODES + 1), len u16, status u8, until u32, active u32 x3 (NODES each)
constexpr size_t OFF_STUBS = 0;
constexpr size_t OFF_ADJ = OFF_STUBS + (size_t)MAX_STUBS * 2;
constexpr size_t OFF_MEMO = OFF_ADJ + (size_t)MAX_STUBS * 2;
constexpr size_t OFF_START = OFF_MEMO + (size_t)MAX_STUBS * 8;
constexpr size_t OFF_LEN = OFF_START + (size_t)(NODES + 1) * 4;
constexpr size_t OFF_STATUS = OFF_LEN + (size_t)NODES * 2;
constexpr size_t OFF_UNTIL = OFF_STATUS + (size_t)NODES + 8;
constexpr size_t OFF_ACT0 = OFF_UNTIL + (size_t)NODES * 4;
constexpr size_t OFF_ACT1 = OFF_ACT0 + (size_t)NODES * 4;
constexpr size_t OFF_ACT2 = OFF_ACT1 + (size_t)NODES * 4;
constexpr size_t SCRATCH = OFF_ACT2 + (size_t)NODES * 4;

SWN_HD uint32_t index_from_word(uint32_t w, uint32_t n) { return (uint32_t)(((uint64_t)w * (uint64_t)n) >> 32); }

__device__ int degree_from_word(uint32_t w) {
    // partition_point(|c| c <= w) + 1 over the frozen CDF
    int lo = 0, hi = 100;
    while (lo < hi) {
        int mid = (lo + hi) / 2;
        if (CYB01_DEGREE_CDF[mid] <= (uint64_t)w) lo = mid + 1; else hi = mid;
    }
    return lo + 1;
}

SWN_HD void put16(uint8_t* b, int& o, uint16_t v) { b[o++] = (uint8_t)v; b[o++] = (uint8_t)(v >> 8); }

__device__ void run(const uint8_t* seed, const SwnKeys& keys, uint8_t* digest, int64_t* s_out, uint8_t* scratch) {
    uint16_t* stubs = (uint16_t*)(scratch + OFF_STUBS);
    uint16_t* adj = (uint16_t*)(scratch + OFF_ADJ);
    uint64_t* memo = (uint64_t*)(scratch + OFF_MEMO);
    uint32_t* start = (uint32_t*)(scratch + OFF_START);
    uint16_t* len = (uint16_t*)(scratch + OFF_LEN);
    uint8_t* status = scratch + OFF_STATUS;
    uint32_t* until = (uint32_t*)(scratch + OFF_UNTIL);
    uint32_t* active = (uint32_t*)(scratch + OFF_ACT0);
    uint32_t* current = (uint32_t*)(scratch + OFF_ACT1);
    uint32_t* fresh = (uint32_t*)(scratch + OFF_ACT2);

    // ---- graph (substream 1)
    SwnPrng s1;
    swn_prng_init(&s1, seed, 1);
    uint32_t m = 0;
    for (int node = 0; node < NODES; node++) {
        int k = degree_from_word(swn_next_u32(&s1));
        start[node] = m;  // gapped CSR offset: the degree sequence is known before the pairing
        len[node] = 0;
        if (m + (uint32_t)k > (uint32_t)MAX_STUBS) { *s_out = INT64_MIN; for (int i = 0; i < 32; i++) digest[i] = 0; return; }
        for (int t = 0; t < k; t++) stubs[m + t] = (uint16_t)node;
        m += (uint32_t)k;
    }
    start[NODES] = m;
    for (uint32_t i = m - 1; i >= 1; i--) {
        uint32_t j = index_from_word(swn_next_u32(&s1), i + 1);
        uint16_t t = stubs[i]; stubs[i] = stubs[j]; stubs[j] = t;
        if (i == 1) break;
    }
    auto has_edge = [&](uint16_t a, uint16_t b) -> bool {
        uint32_t la = len[a], lb = len[b];
        if (la <= lb) { for (uint32_t t = 0; t < la; t++) if (adj[start[a] + t] == b) return true; return false; }
        for (uint32_t t = 0; t < lb; t++) if (adj[start[b] + t] == a) return true;
        return false;
    };
    uint32_t discarded = (m % 2 != 0) ? 1 : 0;
    uint32_t p = 0;
    while (p + 1 < m) {
        uint16_t a = stubs[p];
        bool ok = a != stubs[p + 1] && !has_edge(a, stubs[p + 1]);
        int tries = 0;
        while (!ok && tries < PAIR_RETRIES && p + 2 < m) {
            tries++;
            uint32_t later = p + 2;
            uint32_t c = later + index_from_word(swn_next_u32(&s1), m - later);
            uint16_t t = stubs[p + 1]; stubs[p + 1] = stubs[c]; stubs[c] = t;
            ok = a != stubs[p + 1] && !has_edge(a, stubs[p + 1]);
        }
        if (ok) {
            uint16_t b = stubs[p + 1];
            adj[start[a] + len[a]] = b; len[a]++;
            adj[start[b] + len[b]] = a; len[b]++;
        } else {
            discarded += 2;
        }
        p += 2;
    }
    (void)discarded;
    // ---- scenario and seed node (substream 2)
    SwnPrng s2;
    swn_prng_init(&s2, seed, 2);
    uint32_t drawn = index_from_word(swn_next_u32(&s2), 100);
    uint32_t grid = drawn < 99 ? drawn : 99;
    uint32_t seed_node = index_from_word(swn_next_u32(&s2), NODES);
    uint64_t r_max10 = (uint64_t)(grid % 10) + 1;
    uint32_t tau_max = grid / 10 + 1;
    for (int i = 0; i < NODES; i++) { status[i] = 0; until[i] = 0; }
    for (uint32_t e = 0; e < m; e++) memo[e] = 0;

    SwnPrng s3, s4;
    swn_prng_init(&s3, seed, 3);
    swn_prng_init(&s4, seed, 4);
    // infect the seed node at step 0
    uint32_t n_active = 0;
    uint32_t peak = 1, peak_step = 0;
    {
        uint32_t tau = index_from_word(swn_next_u32(&s3), tau_max) + 1;
        status[seed_node] = 1;
        until[seed_node] = 0 + tau;
        active[n_active++] = seed_node;
    }
    B3Hasher h;
    b3_init(&h, keys.trace, B3_DERIVE_KEY_MATERIAL);
    uint32_t step = 0;
    int written = 0;
    auto make_checkpoint = [&](uint8_t* cp) {
        uint16_t c0 = 0, c1 = 0, c2 = 0;
        for (int i = 0; i < NODES; i++) { uint8_t s = status[i]; if (s == 0) c0++; else if (s == 1) c1++; else c2++; }
        B3Hasher sh;
        b3_init(&sh, keys.aux, B3_DERIVE_KEY_MATERIAL);
        b3_update(&sh, status, NODES);
        uint8_t sd[32];
        b3_finalize(&sh, sd);
        int o = 0;
        put16(cp, o, (uint16_t)(step > 65535 ? 65535 : step));
        put16(cp, o, c0); put16(cp, o, c1); put16(cp, o, c2);
        put16(cp, o, (uint16_t)(peak > 65535 ? 65535 : peak));
        put16(cp, o, (uint16_t)(peak_step > 65535 ? 65535 : peak_step));
        for (int i = 0; i < 32; i++) cp[o++] = sd[i];
    };
    uint8_t cp[44];
    while (n_active > 0) {
        uint32_t now = step;
        uint32_t n_cur = n_active;
        for (uint32_t i = 0; i < n_cur; i++) current[i] = active[i];
        uint32_t n_fresh = 0;
        for (uint32_t ci = 0; ci < n_cur; ci++) {
            uint32_t node = current[ci];
            uint32_t eb = start[node], ee = eb + len[node];
            for (uint32_t e = eb; e < ee; e++) {
                uint32_t j = adj[e];
                if (status[j] != 0) continue;
                if (memo[e] == 0) {
                    uint64_t w = swn_next_u32(&s4);
                    uint64_t v = (w + 1) * r_max10 / 10;
                    memo[e] = v > 1 ? v : 1;
                }
                uint64_t v = swn_next_u32(&s4);
                if (v < memo[e]) {
                    uint32_t tau = index_from_word(swn_next_u32(&s3), tau_max) + 1;
                    status[j] = 1;
                    until[j] = now + 1 + tau;
                    fresh[n_fresh++] = j;
                }
            }
        }
        uint32_t n_still = 0;
        for (uint32_t ci = 0; ci < n_cur; ci++) {
            uint32_t i = current[ci];
            if (until[i] == now + 1) status[i] = 2; else active[n_still++] = i;
        }
        for (uint32_t t = 0; t < n_fresh; t++) active[n_still++] = fresh[t];
        n_active = n_still;
        step = now + 1;
        if (n_active > peak) { peak = n_active; peak_step = step; }
        if (step % CHECKPOINT_EVERY == 0 && written < CHECKPOINTS - 1 && (int)(step / CHECKPOINT_EVERY) == written + 1) {
            make_checkpoint(cp);
            b3_update(&h, cp, 44);
            written++;
        }
    }
    make_checkpoint(cp);
    for (int slot = written; slot < CHECKPOINTS; slot++) b3_update(&h, cp, 44);
    b3_finalize(&h, digest);
    uint64_t n = NODES;
    uint64_t q16 = ((uint64_t)peak * 65536 + n / 2) / n;
    *s_out = (int64_t)q16 << 16;
}

}  // namespace cyb01
