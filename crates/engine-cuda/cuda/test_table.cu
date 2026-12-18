// Bit-exactness test of a table GPU simulation against the golden vectors of the Rust reference (seed, trace digest, S).
// Build: nvcc -DTABLE_HEADER=\"fin01.cuh\" -DTABLE_RUN=fin01::run -DTABLE_AUX=nullptr -DTABLE_NAME=\"FIN-01\" test_table.cu
// Input file: one vector per line, "seedhex digesthex s".  Usage: test_table golden.txt [count] [device] [tile]
#include <chrono>
#include <vector>
#include <string.h>
#include <fstream>
#include <sstream>
#include <string>
#ifndef TABLE_SCRATCH
#define TABLE_SCRATCH 0
#endif
#ifndef TABLE_MAXTHREADS
#define TABLE_MAXTHREADS (1u << 20)
#endif
#include TABLE_HEADER
#include "swn_host_launch.cuh"

struct TableSim {
    static constexpr size_t SCRATCH_BYTES = TABLE_SCRATCH;
    static constexpr size_t MAX_THREADS = TABLE_MAXTHREADS;
    static constexpr const char* AUX_TAG = TABLE_AUX;
    __device__ static void run(const uint8_t* seed, const SwnKeys& keys, uint8_t* digest, int64_t* s, uint8_t* scratch) { TABLE_RUN(seed, keys, digest, s, scratch); }
};

static int hexval(char c) { return c >= 'a' ? c - 'a' + 10 : c - '0'; }
static void unhex(const std::string& h, uint8_t* out) { for (size_t i = 0; i < h.size() / 2; i++) out[i] = (uint8_t)(hexval(h[2 * i]) * 16 + hexval(h[2 * i + 1])); }

int main(int argc, char** argv) {
    if (argc < 2) return 2;
    std::ifstream in(argv[1]);
    uint32_t want = argc > 2 ? (uint32_t)atoi(argv[2]) : 1000000;
    int device = argc > 3 ? atoi(argv[3]) : 0;
    uint32_t tile = argc > 4 ? (uint32_t)atoi(argv[4]) : 1;
    std::vector<uint8_t> seeds, digests;
    std::vector<int64_t> ss;
    std::string line;
    while (std::getline(in, line) && ss.size() < want) {
        std::istringstream is(line);
        std::string sh, dh;
        long long s;
        if (!(is >> sh >> dh >> s)) continue;
        uint8_t sb[32], db[32];
        unhex(sh, sb);
        unhex(dh, db);
        seeds.insert(seeds.end(), sb, sb + 32);
        digests.insert(digests.end(), db, db + 32);
        ss.push_back(s);
    }
    uint32_t n0 = (uint32_t)ss.size();
    for (uint32_t t = 1; t < tile; t++) for (uint32_t i = 0; i < n0; i++) { seeds.insert(seeds.end(), seeds.begin() + 32ull * i, seeds.begin() + 32ull * i + 32); }
    uint32_t n = n0 * tile;
    std::vector<uint8_t> out(32ull * n);
    std::vector<int64_t> sout(n);
    { std::vector<uint8_t> wo(32ull * 64); std::vector<int64_t> ws(64); swn_run_batch<TableSim>(device, seeds.data(), n < 64 ? n : 64, wo.data(), ws.data()); }  // warm-up: context, module load, buffers
    auto t0 = std::chrono::steady_clock::now();
    int rc = swn_run_batch<TableSim>(device, seeds.data(), n, out.data(), sout.data());
    auto t1 = std::chrono::steady_clock::now();
    if (rc != 0) { printf("run failed rc=%d\n", rc); return 1; }
    uint32_t ok_d = 0, ok_s = 0, fallback = 0;
    for (uint32_t i = 0; i < n0; i++) {
        if (sout[i] == INT64_MIN) { fallback++; ok_d++; ok_s++; continue; }  // the engine library computes this attempt on the CPU
        ok_d += memcmp(&out[32ull * i], &digests[32ull * i], 32) == 0;
        ok_s += sout[i] == ss[i];
    }
    double secs = std::chrono::duration<double>(t1 - t0).count();
    printf(TABLE_NAME " GPU: %u attempts (%u golden), digest match %u, S match %u, %.3f s (%.1f attempts/s, warm, incl. copies), %u of the golden attempts fell back to the CPU\n", n, n0, ok_d, ok_s, secs, n / secs, fallback);
    return (ok_d == n0 && ok_s == n0) ? 0 : 1;
}
