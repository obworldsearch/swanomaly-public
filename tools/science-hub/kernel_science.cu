// GPU side of the off-consensus science hub: train many candidate models at once, one thread per candidate.
//
// The arithmetic is the integer arithmetic of `crates/swanomaly-mined-train` (`intnet.rs`, `intagg::clip_l2`, the update of
// `chain.rs`): Q16 weights, i64 accumulators, arithmetic shifts, divisions truncating toward zero. A candidate trained here has the
// same weights and the same score, bit for bit, as on a CPU, so a machine without a GPU checks it by recomputing it.
//
// Nothing here is used by a node or by consensus.

#include <stdint.h>

typedef int32_t i32;
typedef int64_t i64;
typedef uint32_t u32;
typedef uint64_t u64;
typedef __int128 i128;
typedef unsigned __int128 u128;

#define MAX_DIM 64
#define MAX_HIDDEN 32
#define ONE (1LL << 16)
#define INPUT_LIMIT (8 * ONE)
#define ACT_LIMIT (256 * ONE)
#define LOGIT_LIMIT (16 * ONE)

__constant__ i64 KNOTS[17] = {22,    60,    162,   439,   1179,  3108,  7812,  17625, 32768,
                              47911, 57724, 62428, 64357, 65097, 65374, 65476, 65514};

// What one candidate is given. `state` is its splitmix64 record stream, kept between two launches.
struct Job {
    i64 lr;
    i64 clip;
    u64 state;
    u32 hidden;
    u32 pad;
};

__device__ static inline i64 clampi(i64 v, i64 lo, i64 hi) { return v < lo ? lo : (v > hi ? hi : v); }

__device__ static inline i64 sigmoid_q16(i64 x) {
    x = clampi(x, -8 * ONE, 8 * ONE - 1);
    i64 s = x + 8 * ONE;
    int k = (int)(s >> 16);
    i64 frac = s & (ONE - 1);
    return KNOTS[k] + (((KNOTS[k + 1] - KNOTS[k]) * frac) >> 16);
}

// Arrays of the candidates are interleaved (element k of candidate i at k * n + i) so that neighbouring threads touch neighbouring
// memory. Records are processed `LANE` at a time: each weight is then read once for all of them, which is what bounds the speed.
#define W(k) ((i64)w[(size_t)(k) * n + i])
#define G(k) g[(size_t)(k) * n + i]
#define LANE 16

// Up to LANE records held by one thread: inputs, hidden activations, and the error p - y of each.
struct Lane {
    i32 x[LANE][MAX_DIM];
    i32 a[LANE][MAX_HIDDEN];
    i64 err[LANE];
};

// A record is `dim` inputs then the label (0 or 1), all i32.
__device__ static inline void load(const i32 *records, u64 index, u32 dim, Lane &l, u32 e) {
    const i32 *r = records + index * (u64)(dim + 1);
    for (u32 c = 0; c < dim; ++c) l.x[e][c] = (i32)clampi(r[c], -INPUT_LIMIT, INPUT_LIMIT);
    l.err[e] = r[dim] ? ONE : 0;  // the target, until `forward` turns it into the error
}

__device__ static inline void forward(const i32 *w, u32 n, u32 i, u32 dim, u32 hidden, Lane &l, u32 count) {
    i64 out[LANE];
    i64 acc[LANE];
    if (hidden == 0) {
        for (u32 e = 0; e < count; ++e) acc[e] = 0;
        for (u32 c = 0; c < dim; ++c) {
            i64 wv = W(c);
            for (u32 e = 0; e < count; ++e) acc[e] += (i64)l.x[e][c] * wv;
        }
        i64 bias = W(dim);
        for (u32 e = 0; e < count; ++e) out[e] = (acc[e] >> 16) + bias;
    } else {
        u32 b1 = hidden * dim, w2 = b1 + hidden, b2 = w2 + hidden;
        for (u32 e = 0; e < count; ++e) out[e] = 0;
        for (u32 h = 0; h < hidden; ++h) {
            for (u32 e = 0; e < count; ++e) acc[e] = 0;
            for (u32 c = 0; c < dim; ++c) {
                i64 wv = W(h * dim + c);
                for (u32 e = 0; e < count; ++e) acc[e] += (i64)l.x[e][c] * wv;
            }
            i64 bias = W(b1 + h), out_weight = W(w2 + h);
            for (u32 e = 0; e < count; ++e) {
                i32 a = (i32)clampi((acc[e] >> 16) + bias, 0, ACT_LIMIT);
                l.a[e][h] = a;
                out[e] += (i64)a * out_weight;
            }
        }
        i64 bias = W(b2);
        for (u32 e = 0; e < count; ++e) out[e] = (out[e] >> 16) + bias;
    }
    for (u32 e = 0; e < count; ++e) l.err[e] = sigmoid_q16(clampi(out[e], -LOGIT_LIMIT, LOGIT_LIMIT)) - l.err[e];
}

__device__ static u64 isqrt128(u128 v) {
    if (v == 0) return 0;
    // Bit by bit: exact, no floating point.
    u128 rem = v, root = 0, bit = (u128)1 << 126;
    while (bit > v) bit >>= 2;
    while (bit != 0) {
        if (rem >= root + bit) {
            rem -= root + bit;
            root = (root >> 1) + bit;
        } else {
            root >>= 1;
        }
        bit >>= 2;
    }
    return (u64)root;
}

// `steps` training steps of every candidate, `batch` <= LANE records each. `w` holds the weights (updated in place), `g` is scratch
// of the same shape.
extern "C" __global__ void science_train(Job *jobs, i32 *w, i64 *g, const i32 *records, u64 n_records, u32 dim,
                                         u32 batch, u32 steps, u32 n) {
    u32 i = blockIdx.x * blockDim.x + threadIdx.x;
    if (i >= n || batch > LANE) return;
    Job job = jobs[i];
    u32 hidden = job.hidden;
    u32 params = hidden == 0 ? dim + 1 : hidden * dim + 2 * hidden + 1;
    u32 b1 = hidden * dim, w2 = b1 + hidden, b2 = w2 + hidden;
    Lane l;
    i64 d[LANE];
    u64 state = job.state;
    for (u32 step = 0; step < steps; ++step) {
        for (u32 e = 0; e < batch; ++e) {
            state += 0x9E3779B97F4A7C15ULL;  // splitmix64
            u64 v = state;
            v = (v ^ (v >> 30)) * 0xBF58476D1CE4E5B9ULL;
            v = (v ^ (v >> 27)) * 0x94D049BB133111EBULL;
            v ^= v >> 31;
            load(records, v % n_records, dim, l, e);
        }
        forward(w, n, i, dim, hidden, l, batch);
        // Gradient: sums over the batch, stored once.
        i64 errors = 0;
        for (u32 e = 0; e < batch; ++e) errors += l.err[e];
        if (hidden == 0) {
            for (u32 c = 0; c < dim; ++c) {
                i64 sum = 0;
                for (u32 e = 0; e < batch; ++e) sum += (l.err[e] * (i64)l.x[e][c]) >> 16;
                G(c) = sum;
            }
            G(dim) = errors;
        } else {
            for (u32 h = 0; h < hidden; ++h) {
                i64 out_weight = W(w2 + h), bias = 0, out_grad = 0;
                for (u32 e = 0; e < batch; ++e) {
                    i32 a = l.a[e][h];
                    // 0 < pre-activation < ACT_LIMIT is the same as 0 < activation < ACT_LIMIT.
                    d[e] = (a > 0 && a < ACT_LIMIT) ? (l.err[e] * out_weight) >> 16 : 0;
                    bias += d[e];
                    out_grad += (l.err[e] * (i64)a) >> 16;
                }
                for (u32 c = 0; c < dim; ++c) {
                    i64 sum = 0;
                    for (u32 e = 0; e < batch; ++e) sum += (d[e] * (i64)l.x[e][c]) >> 16;
                    G(h * dim + c) = sum;
                }
                G(b1 + h) = bias;
                G(w2 + h) = out_grad;
            }
            G(b2) = errors;
        }
        u128 sq = 0;
        for (u32 k = 0; k < params; ++k) {
            i64 m = G(k) / (i64)batch;  // toward zero, as in the reference
            G(k) = m;
            u64 am = m < 0 ? (u64)(-m) : (u64)m;
            if (am >> 32)
                sq += (u128)am * am;
            else
                sq += (u128)(am * am);
        }
        u64 max = job.clip < 0 ? (u64)(-job.clip) : (u64)job.clip;
        bool clip = sq > (u128)max * max;
        i64 norm = 1;
        if (clip) {
            norm = (i64)isqrt128(sq);
            if (norm < 1) norm = 1;
        }
        for (u32 k = 0; k < params; ++k) {
            i64 u = G(k);
            if (clip) u = (i64)((i128)u * (i128)max / (i128)norm);
            i128 p = (i128)u * (i128)job.lr;
            i64 delta = p > (i128)INT64_MAX ? INT64_MAX : (p < (i128)INT64_MIN ? INT64_MIN : (i64)p);
            i64 next = W(k) - (delta >> 16);
            w[(size_t)k * n + i] = (i32)clampi(next, INT32_MIN, INT32_MAX);
        }
    }
    jobs[i].state = state;
}

// Adds to `sse[i]` the squared errors (Q32, exact) of candidate i on records `first .. first + count`.
extern "C" __global__ void science_score(const Job *jobs, const i32 *w, const i32 *records, u64 first, u64 count, u32 dim,
                                         u32 n, u64 *sse) {
    u32 i = blockIdx.x * blockDim.x + threadIdx.x;
    if (i >= n) return;
    u32 hidden = jobs[i].hidden;
    Lane l;
    u64 total = 0;
    for (u64 r = first; r < first + count; r += LANE) {
        u32 lane = (u32)(first + count - r < LANE ? first + count - r : LANE);
        for (u32 e = 0; e < lane; ++e) load(records, r + e, dim, l, e);
        forward(w, n, i, dim, hidden, l, lane);
        for (u32 e = 0; e < lane; ++e) total += (u64)(l.err[e] * l.err[e]);
    }
    sse[i] += total;
}
