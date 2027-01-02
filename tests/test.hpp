#pragma once
#include <cstdio>
#include <cstdlib>
#define IZC_IMPLEMENTATION
#define IZC_ASSERT(x) ((x) ? (void)0 : (std::fputs("IZC relies on " #x "\n", stderr), std::abort()))
#include <izc.hpp>
#include <algorithm>
#include <array>
#include <cstring>
#include <iostream>
#include <optional>
#include <random>
#include <string>
#include <utility>
#if __has_include(<sys/mman.h>)
#include <sys/mman.h>
#include <unistd.h>
#define GUARDED 1
#endif

using namespace izc;
using Data = std::vector<uint8_t>;

inline void require(bool ok, const std::string& what) { if (!ok) throw std::runtime_error(what); }
template<class F> bool rejects(F&& f) { try { f(); } catch (const std::exception&) { return true; } return false; }

// Memory that ends exactly at an inaccessible page. It is at a low address if that is free: there, pointers to what would come before history
// wrap around zero, as they easily do in 32-bit programs.
class Guarded {
#if GUARDED
    size_t mapped_; uint8_t* map_;
#else
    Data plain_;
#endif
public:
    std::span<uint8_t> bytes;
    explicit Guarded(size_t n, uintptr_t at = 0) {
#if GUARDED
        size_t page = size_t(sysconf(_SC_PAGESIZE)); mapped_ = (n + page - 1) / page * page + page; static uintptr_t turn = 0; if (!at) at = (1 + turn++ % 3) << 20;
        map_ = static_cast<uint8_t*>(mmap(reinterpret_cast<void*>(at), mapped_, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0)); require(map_ != MAP_FAILED && !mprotect(map_ + mapped_ - page, page, PROT_NONE), "guard mapping");
        bytes = {map_ + mapped_ - page - n, n};
#else
        (void)at; plain_.resize(n); bytes = plain_;
#endif
    }
    explicit Guarded(View data) : Guarded(data.size()) { std::copy(data.begin(), data.end(), bytes.begin()); }
    Guarded(const Guarded&) = delete;
#if GUARDED
    ~Guarded() { munmap(map_, mapped_); }
#endif
};

struct NamedKernel { const char* name; const izc_kernel* run; };
inline std::vector<NamedKernel> kernels() {
#if IZC_NEON
    // The kernel for near matches on whatever comes.
#define NEAR(layout, tiny) [](izc_lz* s, uint32_t n) { return izc_execute_near(s, n, layout, tiny); }
    static const izc_kernel nearby = {izc_merge_neon, {NEAR(IZC_SHORT, false), NEAR(IZC_LONG, false), izc_neon_unpacked, izc_neon_subtracted, NEAR(IZC_SHORT, true), NEAR(IZC_LONG, true), izc_neon_small_unpacked, izc_neon_small_subtracted}, 0};
#undef NEAR
    return {{"neon", &izc_kernel_neon}, {"near", &nearby}};
#else
    std::vector<NamedKernel> all{{"portable", &izc_kernel_portable}};
#if IZC_X86
    if (izc_best_kernel() != &izc_kernel_portable) all.push_back({"sse", &izc_kernel_sse});
    if (izc_best_kernel()->cpu) all.push_back({"avx2", &izc_kernel_avx2});
    if (izc_best_kernel()->cpu == 2) all.push_back({"vbmi", &izc_kernel_vbmi});
#endif
    return all;
#endif
}

// Encodes in fragments of up to `fragment` bytes, now and then with a flush, after which all input so far decodes.
inline Data stream(StreamCompressor& compressor, const CompressOptions& options, View data, bool sized, size_t fragment, uint32_t flushes, std::mt19937& random) {
    Data out; size_t at = 0; compressor.reset(options, sized ? data.size() : IZC_UNKNOWN); StreamDecoder decoder; size_t fed = 0, decoded = 0;
    for (;;) {
        const size_t n = std::min(data.size() - at, fragment ? 1 + random() % fragment : data.size()); const bool flush = flushes && random() % flushes == 0; const auto ending = at + n == data.size() ? Ending::End : flush ? Ending::Flush : Ending::More;
        for (View rest = data.subspan(at, n);;) { auto s = compressor.push(rest, ending); rest = rest.subspan(s.read); out.insert(out.end(), s.output.begin(), s.output.end()); if (s.done) { require(rest.empty(), "stream took all"); break; } }
        at += n;
        if (ending == Ending::Flush) { while (fed < out.size()) { auto s = decoder.push(View(out).subspan(fed)); fed += s.read; require(std::ranges::equal(s.output, data.subspan(decoded, s.output.size())), "flushed data"); decoded += s.output.size(); } require(decoded == at, "flush leaves data behind"); }
        if (ending == Ending::End) return out;
    }
}
// Whole-frame decode, in fragments of up to `fragment` bytes.
inline Data stream(StreamDecoder& decoder, View frame, size_t fragment, std::mt19937& random) {
    Data out; decoder.reset(); size_t at = 0;
    for (;;) {
        size_t n = std::min(frame.size() - at, fragment ? 1 + random() % fragment : frame.size()); auto s = decoder.push(frame.subspan(at, n)); at += s.read;
        out.insert(out.end(), s.output.begin(), s.output.end());
        if (s.done) { require(at == frame.size(), "stream consumption"); return out; }
        if (at == frame.size() && s.output.empty()) throw std::runtime_error("truncated");
    }
}
template<class F> int run(F&& f) { try { f(); std::cout << "ok\n"; return 0; } catch (const std::exception& e) { std::cerr << "FAILED: " << e.what() << "\n"; return 1; } }
