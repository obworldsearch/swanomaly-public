// CUDA port of swanomaly-prng: ChaCha8 substreams (key = the 32-byte seed, 64-bit block counter from 0, 64-bit stream id), little-endian words,
// and the Box-Muller pair of Appendix C.4. Bit for bit with the Rust reference.
#pragma once
#include "swn_fx.cuh"

SWN_HD uint32_t swn_rotl(uint32_t v, int n) { return (v << n) | (v >> (32 - n)); }

SWN_HD void swn_qr(uint32_t* s, int a, int b, int c, int d) {
    s[a] += s[b]; s[d] = swn_rotl(s[d] ^ s[a], 16);
    s[c] += s[d]; s[b] = swn_rotl(s[b] ^ s[c], 12);
    s[a] += s[b]; s[d] = swn_rotl(s[d] ^ s[a], 8);
    s[c] += s[d]; s[b] = swn_rotl(s[b] ^ s[c], 7);
}

struct SwnPrng {
    uint32_t key[8];
    uint64_t stream;
    uint64_t counter;
    uint32_t block[16];
    int index;
};

SWN_HD void swn_prng_init(SwnPrng* p, const uint8_t* seed, uint64_t stream) {
    for (int i = 0; i < 8; i++)
        p->key[i] = (uint32_t)seed[4 * i] | ((uint32_t)seed[4 * i + 1] << 8) | ((uint32_t)seed[4 * i + 2] << 16) | ((uint32_t)seed[4 * i + 3] << 24);
    p->stream = stream;
    p->counter = 0;
    p->index = 16;
}

SWN_HD void swn_chacha8_block(SwnPrng* p) {
    uint32_t in[16], s[16];
    in[0] = 0x61707865u; in[1] = 0x3320646eu; in[2] = 0x79622d32u; in[3] = 0x6b206574u;
    for (int i = 0; i < 8; i++) in[4 + i] = p->key[i];
    in[12] = (uint32_t)p->counter;
    in[13] = (uint32_t)(p->counter >> 32);
    in[14] = (uint32_t)p->stream;
    in[15] = (uint32_t)(p->stream >> 32);
    for (int i = 0; i < 16; i++) s[i] = in[i];
    for (int r = 0; r < 4; r++) {
        swn_qr(s, 0, 4, 8, 12); swn_qr(s, 1, 5, 9, 13); swn_qr(s, 2, 6, 10, 14); swn_qr(s, 3, 7, 11, 15);
        swn_qr(s, 0, 5, 10, 15); swn_qr(s, 1, 6, 11, 12); swn_qr(s, 2, 7, 8, 13); swn_qr(s, 3, 4, 9, 14);
    }
    for (int i = 0; i < 16; i++) p->block[i] = s[i] + in[i];
}

SWN_HD uint32_t swn_next_u32(SwnPrng* p) {
    if (p->index >= 16) {
        swn_chacha8_block(p);
        p->counter += 1;
        p->index = 0;
    }
    return p->block[p->index++];
}

// Box-Muller pair, as swanomaly-prng::standard_normal_pair: u1 = (w1 + 1) / 2^32, u2 = w2 / 2^32, r = sqrt(-2 ln u1), theta = 2 pi u2.
SWN_HD void swn_normal_pair(SwnPrng* p, fx* z0, fx* z1) {
    fx u1 = (fx)((int64_t)swn_next_u32(p) + 1);
    fx u2 = (fx)(int64_t)swn_next_u32(p);
    fx r = fx_sqrt(fx_mul_int(fx_ln(u1), -2));
    fx theta = fx_mul(SWN_TWO_PI_Q32, u2);
    fx s, c;
    fx_sin_cos(theta, &s, &c);
    *z0 = fx_mul(r, c);
    *z1 = fx_mul(r, s);
}
