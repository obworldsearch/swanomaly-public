// Incremental BLAKE3 for the trace digest D = H("swanomaly/v1/trace", checkpoints...) = BLAKE3 derive_key(tag) over the concatenated checkpoint bytes
// (§9.5). A port of the reference implementation (hasher, chunk state, chaining-value stack); the context key is computed once on the host.
#pragma once
#include <stdint.h>
#include <string.h>

#ifndef SWN_HD
#define SWN_HD __host__ __device__ __forceinline__
#endif

#define B3_CHUNK_START 1u
#define B3_CHUNK_END 2u
#define B3_PARENT 4u
#define B3_ROOT 8u
#define B3_KEYED_HASH 16u
#define B3_DERIVE_KEY_CONTEXT 32u
#define B3_DERIVE_KEY_MATERIAL 64u

// 8 words, as a function so that it works on host and device.
SWN_HD uint32_t b3_iv(int i) {
    const uint32_t IV[8] = {0x6A09E667u, 0xBB67AE85u, 0x3C6EF372u, 0xA54FF53Au, 0x510E527Fu, 0x9B05688Cu, 0x1F83D9ABu, 0x5BE0CD19u};
    return IV[i];
}

SWN_HD uint32_t b3_rotr(uint32_t v, int n) { return (v >> n) | (v << (32 - n)); }

SWN_HD void b3_g(uint32_t* s, int a, int b, int c, int d, uint32_t mx, uint32_t my) {
    s[a] = s[a] + s[b] + mx; s[d] = b3_rotr(s[d] ^ s[a], 16);
    s[c] = s[c] + s[d];      s[b] = b3_rotr(s[b] ^ s[c], 12);
    s[a] = s[a] + s[b] + my; s[d] = b3_rotr(s[d] ^ s[a], 8);
    s[c] = s[c] + s[d];      s[b] = b3_rotr(s[b] ^ s[c], 7);
}

SWN_HD void b3_round(uint32_t* s, const uint32_t* m) {
    b3_g(s, 0, 4, 8, 12, m[0], m[1]);
    b3_g(s, 1, 5, 9, 13, m[2], m[3]);
    b3_g(s, 2, 6, 10, 14, m[4], m[5]);
    b3_g(s, 3, 7, 11, 15, m[6], m[7]);
    b3_g(s, 0, 5, 10, 15, m[8], m[9]);
    b3_g(s, 1, 6, 11, 12, m[10], m[11]);
    b3_g(s, 2, 7, 8, 13, m[12], m[13]);
    b3_g(s, 3, 4, 9, 14, m[14], m[15]);
}

// compress: returns the 16-word state (first 8 words are the chaining value for non-root use).
SWN_HD void b3_compress(const uint32_t cv[8], const uint32_t block[16], uint64_t counter, uint32_t block_len, uint32_t flags, uint32_t out[16]) {
    uint32_t s[16] = {cv[0], cv[1], cv[2], cv[3], cv[4], cv[5], cv[6], cv[7], b3_iv(0), b3_iv(1), b3_iv(2), b3_iv(3),
                      (uint32_t)counter, (uint32_t)(counter >> 32), block_len, flags};
    uint32_t m[16];
    for (int i = 0; i < 16; i++) m[i] = block[i];
    const int P[16] = {2, 6, 3, 10, 7, 0, 4, 13, 1, 11, 12, 5, 9, 14, 15, 8};
    for (int r = 0; r < 7; r++) {
        b3_round(s, m);
        if (r < 6) {
            uint32_t t[16];
            for (int i = 0; i < 16; i++) t[i] = m[P[i]];
            for (int i = 0; i < 16; i++) m[i] = t[i];
        }
    }
    for (int i = 0; i < 8; i++) {
        s[i] ^= s[i + 8];
        s[i + 8] ^= cv[i];
    }
    for (int i = 0; i < 16; i++) out[i] = s[i];
}

SWN_HD void b3_words_from_bytes(const uint8_t* b, uint32_t* w) {
    for (int i = 0; i < 16; i++) w[i] = (uint32_t)b[4 * i] | ((uint32_t)b[4 * i + 1] << 8) | ((uint32_t)b[4 * i + 2] << 16) | ((uint32_t)b[4 * i + 3] << 24);
}

struct B3Hasher {
    uint32_t key[8];
    uint32_t flags;
    // chunk state
    uint32_t cv[8];
    uint64_t chunk_counter;
    uint8_t buf[64];
    uint32_t buf_len;
    uint32_t blocks_compressed;
    // chaining-value stack (enough for 2^15 chunks = 32 MiB of input)
    uint32_t stack[16][8];
    int stack_len;
};

SWN_HD void b3_chunk_reset(B3Hasher* h, const uint32_t key[8], uint64_t counter) {
    for (int i = 0; i < 8; i++) h->cv[i] = key[i];
    h->chunk_counter = counter;
    h->buf_len = 0;
    h->blocks_compressed = 0;
}

SWN_HD void b3_init(B3Hasher* h, const uint32_t key[8], uint32_t flags) {
    for (int i = 0; i < 8; i++) h->key[i] = key[i];
    h->flags = flags;
    h->stack_len = 0;
    b3_chunk_reset(h, key, 0);
}

SWN_HD uint32_t b3_chunk_len(const B3Hasher* h) { return 64 * h->blocks_compressed + h->buf_len; }
SWN_HD uint32_t b3_start_flag(const B3Hasher* h) { return h->blocks_compressed == 0 ? B3_CHUNK_START : 0; }

// Feeds bytes into the current chunk (never more than what remains of the 1,024-byte chunk).
SWN_HD void b3_chunk_update(B3Hasher* h, const uint8_t* input, uint32_t len) {
    while (len > 0) {
        if (h->buf_len == 64) {
            uint32_t w[16], out[16];
            b3_words_from_bytes(h->buf, w);
            b3_compress(h->cv, w, h->chunk_counter, 64, h->flags | b3_start_flag(h), out);
            for (int i = 0; i < 8; i++) h->cv[i] = out[i];
            h->blocks_compressed++;
            h->buf_len = 0;
        }
        uint32_t take = 64 - h->buf_len;
        if (take > len) take = len;
        for (uint32_t i = 0; i < take; i++) h->buf[h->buf_len + i] = input[i];
        h->buf_len += take;
        input += take;
        len -= take;
    }
}

// The chaining value of the current (final or full) chunk, non-root.
SWN_HD void b3_chunk_cv(const B3Hasher* h, uint32_t cv_out[8]) {
    uint32_t w[16] = {0}, out[16];
    uint8_t padded[64] = {0};
    for (uint32_t i = 0; i < h->buf_len; i++) padded[i] = h->buf[i];
    b3_words_from_bytes(padded, w);
    b3_compress(h->cv, w, h->chunk_counter, h->buf_len, h->flags | b3_start_flag(h) | B3_CHUNK_END, out);
    for (int i = 0; i < 8; i++) cv_out[i] = out[i];
}

SWN_HD void b3_parent_cv(const uint32_t left[8], const uint32_t right[8], const uint32_t key[8], uint32_t flags, uint32_t out_cv[8]) {
    uint32_t block[16], out[16];
    for (int i = 0; i < 8; i++) { block[i] = left[i]; block[8 + i] = right[i]; }
    b3_compress(key, block, 0, 64, flags | B3_PARENT, out);
    for (int i = 0; i < 8; i++) out_cv[i] = out[i];
}

SWN_HD void b3_push_cv(B3Hasher* h, const uint32_t new_cv_in[8], uint64_t total_chunks) {
    uint32_t cv[8];
    for (int i = 0; i < 8; i++) cv[i] = new_cv_in[i];
    // merge completed subtrees: while the low bit of total_chunks is 0
    while ((total_chunks & 1) == 0) {
        h->stack_len--;
        uint32_t merged[8];
        b3_parent_cv(h->stack[h->stack_len], cv, h->key, h->flags, merged);
        for (int i = 0; i < 8; i++) cv[i] = merged[i];
        total_chunks >>= 1;
    }
    for (int i = 0; i < 8; i++) h->stack[h->stack_len][i] = cv[i];
    h->stack_len++;
}

SWN_HD void b3_update(B3Hasher* h, const uint8_t* input, uint32_t len) {
    while (len > 0) {
        // If the current chunk is complete, finalize it and start a new one (only when more input follows).
        if (b3_chunk_len(h) == 1024) {
            uint32_t cv[8];
            b3_chunk_cv(h, cv);
            uint64_t total = h->chunk_counter + 1;
            b3_push_cv(h, cv, total);
            b3_chunk_reset(h, h->key, total);
        }
        uint32_t want = 1024 - b3_chunk_len(h);
        uint32_t take = len < want ? len : want;
        b3_chunk_update(h, input, take);
        input += take;
        len -= take;
    }
}

// Final 32-byte hash.
SWN_HD void b3_finalize(const B3Hasher* h, uint8_t out32[32]) {
    // Output of the last chunk; fold it with the stack from the right. The root flag goes on the very last compression.
    uint32_t w[16] = {0}, o[16];
    uint8_t padded[64] = {0};
    for (uint32_t i = 0; i < h->buf_len; i++) padded[i] = h->buf[i];
    b3_words_from_bytes(padded, w);
    int sl = h->stack_len;
    uint32_t cv[8];
    if (sl == 0) {
        // single chunk: root output of the chunk's last block
        b3_compress(h->cv, w, h->chunk_counter, h->buf_len, h->flags | b3_start_flag(h) | B3_CHUNK_END | B3_ROOT, o);
        for (int i = 0; i < 8; i++) { out32[4 * i] = (uint8_t)o[i]; out32[4 * i + 1] = (uint8_t)(o[i] >> 8); out32[4 * i + 2] = (uint8_t)(o[i] >> 16); out32[4 * i + 3] = (uint8_t)(o[i] >> 24); }
        return;
    }
    b3_compress(h->cv, w, h->chunk_counter, h->buf_len, h->flags | b3_start_flag(h) | B3_CHUNK_END, o);
    for (int i = 0; i < 8; i++) cv[i] = o[i];
    while (sl > 1) {
        sl--;
        uint32_t merged[8];
        b3_parent_cv(h->stack[sl], cv, h->key, h->flags, merged);
        for (int i = 0; i < 8; i++) cv[i] = merged[i];
    }
    // the last parent is the root
    uint32_t block[16];
    for (int i = 0; i < 8; i++) { block[i] = h->stack[0][i]; block[8 + i] = cv[i]; }
    b3_compress(h->key, block, 0, 64, h->flags | B3_PARENT | B3_ROOT, o);
    for (int i = 0; i < 8; i++) { out32[4 * i] = (uint8_t)o[i]; out32[4 * i + 1] = (uint8_t)(o[i] >> 8); out32[4 * i + 2] = (uint8_t)(o[i] >> 16); out32[4 * i + 3] = (uint8_t)(o[i] >> 24); }
}

// derive_key context key: the hash of the context string with the context flag and the IV as key (computed once per module, on the device by swn_keys_kernel).
SWN_HD void b3_context_key(const char* context, uint32_t key_out[8]) {
    uint32_t iv[8];
    for (int i = 0; i < 8; i++) iv[i] = b3_iv(i);
    B3Hasher h;
    b3_init(&h, iv, B3_DERIVE_KEY_CONTEXT);
    uint32_t len = 0;
    while (context[len] != 0) len++;  // no strlen: this runs on the device
    b3_update(&h, (const uint8_t*)context, len);
    uint8_t out[32];
    b3_finalize(&h, out);
    for (int i = 0; i < 8; i++) key_out[i] = (uint32_t)out[4 * i] | ((uint32_t)out[4 * i + 1] << 8) | ((uint32_t)out[4 * i + 2] << 16) | ((uint32_t)out[4 * i + 3] << 24);
}

// The two derive_key context keys a kernel needs: the trace digest tag, and an optional auxiliary tag of the table (e.g. PHY-12 v2 hashes its counts).
struct SwnKeys {
    uint32_t trace[8];
    uint32_t aux[8];
};
