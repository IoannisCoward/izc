// IZC (IZ compression), built for decompression. MIT licence.
//
// Include this file wherever it is used. In exactly one C11 or C++ source, define IZC_IMPLEMENTATION before including it.
#ifndef IZC_H
#define IZC_H
#if defined(IZC_IMPLEMENTATION) && defined(__linux__) && !defined(_GNU_SOURCE)
#define _GNU_SOURCE 1  // For memfd_create.
#endif
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifndef IZC_API
#define IZC_API
#endif
#ifdef __cplusplus
extern "C" {
#endif

#define IZC_UNKNOWN UINT64_MAX  // Size.
typedef enum { IZC_OK, IZC_CORRUPT, IZC_TRUNCATED, IZC_CAPACITY, IZC_MEMORY, IZC_MISUSE, IZC_CHECKSUM, IZC_DICTIONARY, IZC_NEWER } izc_error;
IZC_API const char* izc_error_text(izc_error error);

typedef struct { size_t read, written; izc_error error; } izc_result;

// What both sides know beforehand: any bytes, such as an older version or typical content, or what izc_train makes of samples. It copies them,
// and any number of threads can share it.
typedef struct izc_dictionary izc_dictionary;
IZC_API izc_dictionary* izc_dictionary_new(const void* data, size_t size);
IZC_API void izc_dictionary_free(izc_dictionary* dictionary);
IZC_API uint32_t izc_dictionary_id(const izc_dictionary* dictionary);
// Makes a dictionary for data like the samples, which lie one after another, and returns its size, or 0 if it could not. Around 100 KB serve best,
// from a hundred times as much in samples.
IZC_API size_t izc_train(void* dst, size_t capacity, const void* samples, const size_t* sizes, size_t count);

// Levels -3 to 12. Entropy coding makes files smaller and decoding slower; IZC_LIGHT codes only what shrinks by a quarter or more. Zeros select
// the level's window and block size. Memory grows with the window; input or windows of up to 64 KiB have a format of their own, smaller and slower.
enum { IZC_MIN_LEVEL = -3, IZC_DEFAULT_LEVEL = 6, IZC_MAX_LEVEL = 12 };
typedef enum { IZC_NONE, IZC_LIGHT, IZC_FULL } izc_entropy;
typedef struct {
    int level; izc_entropy entropy;
    uint32_t window, block;  // Window: log2 of its bytes, 10 to 30. Beyond 24, only long matches reach that far. Block: 256 bytes to 1 MiB.
    bool checksum; const izc_dictionary* dictionary;
    uint32_t threads;  // With two or more, input beyond a few MiB is split into jobs, the same for any number of threads.
} izc_options;

// The most bytes that compressing `size` bytes can take.
IZC_API size_t izc_bound(size_t size);
IZC_API izc_result izc_compress(void* dst, size_t capacity, const void* src, size_t size, izc_options options);

// Keeps its memory from one frame to the next. For one thread at a time.
typedef struct izc_encoder izc_encoder;
IZC_API izc_encoder* izc_encoder_new(void);
IZC_API void izc_encoder_free(izc_encoder* encoder);
IZC_API izc_result izc_encoder_run(izc_encoder* encoder, void* dst, size_t capacity, const void* src, size_t size, izc_options options);

// Streaming: begin a frame, of a size that may be IZC_UNKNOWN, and push its contents in pieces of any size. Each call takes `read` bytes and may
// yield output, valid until the next; repeat with the rest until `done`. A flush makes all that went in decodable, an end completes the frame.
typedef struct { size_t read, size; const uint8_t* output; bool done; izc_error error; } izc_step;
typedef enum { IZC_MORE, IZC_FLUSH, IZC_END } izc_ending;
IZC_API izc_error izc_encoder_begin(izc_encoder* encoder, uint64_t size, izc_options options);
IZC_API izc_step izc_encoder_push(izc_encoder* encoder, const void* src, size_t size, izc_ending ending);

// What the header of a frame says; 18 bytes always hold it. A size may be IZC_UNKNOWN. Skippable frames decode to nothing and hold `skip` bytes.
typedef struct { uint64_t size; uint32_t window, dictionary, skip; bool checksum; } izc_info;
IZC_API izc_error izc_inspect(const void* src, size_t size, izc_info* info);
// Decodes the frame that src starts with. Never touches memory outside src and dst, whatever they contain.
IZC_API izc_result izc_decompress(void* dst, size_t capacity, const void* src, size_t size);

// Keeps its memory from one frame to the next. For one thread at a time.
typedef struct izc_decoder izc_decoder;
IZC_API izc_decoder* izc_decoder_new(void);
IZC_API void izc_decoder_free(izc_decoder* decoder);
// For frames that name this dictionary; null for none.
IZC_API void izc_decoder_use(izc_decoder* decoder, const izc_dictionary* dictionary);
IZC_API izc_result izc_decoder_run(izc_decoder* decoder, void* dst, size_t capacity, const void* src, size_t size);  // Abandons a stream.

// Streaming: push the frame in pieces of any size, each repeatedly until all of it is read, until `done`. Output is valid until the next call.
// A reset starts a new frame, and is due after an error. Histories over 2^27 bytes are refused unless allowed.
IZC_API izc_step izc_decoder_push(izc_decoder* decoder, const void* src, size_t size);
IZC_API void izc_decoder_reset(izc_decoder* decoder);
IZC_API void izc_decoder_allow(izc_decoder* decoder, uint32_t window);

#ifdef __cplusplus
}
#endif
#endif

#if defined(IZC_IMPLEMENTATION) && !defined(IZC_IMPLEMENTED)
#define IZC_IMPLEMENTED
#if defined(__cplusplus) && defined(__GNUC__)
#pragma GCC system_header  // This is C, and checked as such.
#endif
#if defined(_MSVC_TRADITIONAL) && _MSVC_TRADITIONAL && !defined(__clang__)
#error "IZC needs /Zc:preprocessor, which /std:c11 implies"
#endif
#include <stdlib.h>
#include <string.h>
#if defined(__linux__) && !defined(IZC_PORTABLE)
#include <sys/mman.h>
#include <unistd.h>
#endif
#if defined(IZC_NO_THREADS)
#elif defined(_WIN32)
#if !defined(NOMINMAX)
#define NOMINMAX
#endif
#include <process.h>
#include <windows.h>  // Which defines "small", "near" and "far".
#else
#include <pthread.h>
#endif

// ---------------------------------------------------------------- Platform

#if defined(__GNUC__) || defined(__clang__)
#define IZC_GNU 1  // Of Clang on Windows too, which does not say so.
#define IZC_INLINE static inline __attribute__((always_inline))
#define IZC_NOINLINE static __attribute__((noinline))
#define IZC_LIKELY(x) __builtin_expect(!!(x), 1)
#define IZC_ALIGN(n) __attribute__((aligned(n)))
#define IZC_PREFETCH(p) __builtin_prefetch(p)
#define IZC_FLATTEN __attribute__((flatten))
#define IZC_NEXT(p) __atomic_fetch_add(p, 1, __ATOMIC_RELAXED)
#define IZC_SCALAR(x) __asm__("" : "+r"(x))  // Keeps x out of vectors: a gather would wait for the stores of its addresses.
#define IZC_TARGET(x) __attribute__((target(x)))
#else
#define IZC_GNU 0
#define IZC_INLINE static __forceinline
#define IZC_NOINLINE static __declspec(noinline)
#define IZC_LIKELY(x) (x)
#define IZC_ALIGN(n) __declspec(align(n))
#define IZC_FLATTEN
#define IZC_NEXT(p) ((uint32_t)_InterlockedIncrement((volatile long*)(p)) - 1)
#define IZC_SCALAR(x) ((void)0)
#define IZC_TARGET(x)  // Takes any intrinsics anywhere.
#endif

// IZC_ASSEMBLY: the Huffman decoder is there as such.
#if (IZC_GNU && defined(__x86_64__) || defined(_M_X64) && !defined(_M_ARM64EC)) && !defined(IZC_PORTABLE)
#define IZC_X86 1
#define IZC_NEON 0
#define IZC_ASSEMBLY IZC_GNU
#include <immintrin.h>
#define IZC_WITH_AVX2 IZC_TARGET("avx2,bmi,bmi2,popcnt")
#define IZC_WITH_AVX512 IZC_TARGET("avx512f,avx512bw,avx512dq,avx512vl,avx2,bmi,bmi2,popcnt")
#elif IZC_GNU && defined(__aarch64__) && defined(__ARM_NEON) && !defined(__AARCH64EB__) && !defined(IZC_PORTABLE)
#define IZC_X86 0
#define IZC_NEON 1
#define IZC_ASSEMBLY 1
#include <arm_neon.h>
#else
#define IZC_X86 0
#define IZC_NEON 0
#define IZC_ASSEMBLY 0
#endif
#if defined(_MSC_VER)
#include <intrin.h>
#endif
#if !IZC_GNU
#if IZC_X86
#define IZC_PREFETCH(p) _mm_prefetch((const char*)(p), _MM_HINT_T0)
#else
#define IZC_PREFETCH(p) ((void)(p))
#endif
#endif

#if defined(__BYTE_ORDER__) && __BYTE_ORDER__ == __ORDER_LITTLE_ENDIAN__ || defined(_WIN32)
IZC_INLINE uint32_t izc_load16(const uint8_t* p) { uint16_t x; memcpy(&x, p, 2); return x; }
IZC_INLINE uint32_t izc_load32(const uint8_t* p) { uint32_t x; memcpy(&x, p, 4); return x; }
IZC_INLINE uint64_t izc_load64(const uint8_t* p) { uint64_t x; memcpy(&x, p, 8); return x; }
IZC_INLINE void izc_store32(uint8_t* p, uint32_t x) { memcpy(p, &x, 4); }
IZC_INLINE void izc_store64(uint8_t* p, uint64_t x) { memcpy(p, &x, 8); }
#else
IZC_INLINE uint32_t izc_load16(const uint8_t* p) { return p[0] | (uint32_t)p[1] << 8; }
IZC_INLINE uint32_t izc_load32(const uint8_t* p) { return izc_load16(p) | izc_load16(p + 2) << 16; }
IZC_INLINE uint64_t izc_load64(const uint8_t* p) { return izc_load32(p) | (uint64_t)izc_load32(p + 4) << 32; }
IZC_INLINE void izc_store32(uint8_t* p, uint32_t x) { for (uint32_t i = 0; i < 4; ++i) p[i] = (uint8_t)(x >> 8 * i); }
IZC_INLINE void izc_store64(uint8_t* p, uint64_t x) { for (uint32_t i = 0; i < 8; ++i) p[i] = (uint8_t)(x >> 8 * i); }
#endif
IZC_INLINE uint32_t izc_load24(const uint8_t* p) { return izc_load16(p) | (uint32_t)p[2] << 16; }

IZC_INLINE uint32_t izc_leading_zeros(uint64_t x) {  // Of a nonzero x.
#if IZC_GNU
    return (uint32_t)__builtin_clzll(x);
#elif defined(_M_X64) || defined(_M_ARM64)
    unsigned long n; _BitScanReverse64(&n, x); return 63 - n;
#else
    uint32_t n = 0; for (uint32_t k = 32; k; k /= 2) if (!(x >> (64 - k))) n += k, x <<= k;
    return n;
#endif
}
IZC_INLINE uint32_t izc_width(uint64_t x) { return x ? 64 - izc_leading_zeros(x) : 0; }
IZC_INLINE uint32_t izc_trailing_zeros(uint64_t x) {  // Of a nonzero x.
#if IZC_GNU
    return (uint32_t)__builtin_ctzll(x);
#elif defined(_M_X64) || defined(_M_ARM64)
    unsigned long n; _BitScanForward64(&n, x); return n;
#else
    return 63 - izc_leading_zeros(x & (~x + 1));
#endif
}
IZC_INLINE uint32_t izc_popcount(uint64_t x) {
#if defined(__aarch64__) || defined(__clang__) // GCC calls a library where x86 has no instruction for certain.
    return (uint32_t)__builtin_popcountll(x);
#else
    x -= x >> 1 & 0x5555555555555555u; x = (x & 0x3333333333333333u) + (x >> 2 & 0x3333333333333333u);
    return (uint32_t)(((x + (x >> 4)) & 0x0f0f0f0f0f0f0f0fu) * 0x0101010101010101u >> 56);
#endif
}
IZC_INLINE size_t izc_min(size_t a, size_t b) { return a < b ? a : b; }
IZC_INLINE size_t izc_max(size_t a, size_t b) { return a > b ? a : b; }

IZC_INLINE uint8_t* izc_aligned(uint8_t* p) { return p + (~(uintptr_t)p + 1) % 64; }  // To a cache line.

// Tests define this to check what the encoder relies on: that no input can need more room than there is. Sizes that contradict each other fail on
// any input, where the damage takes a rare one.
#ifndef IZC_ASSERT
#define IZC_ASSERT(x) ((void)(0 && (x)))
#endif
typedef struct { uint8_t* data; size_t size; } izc_buffer;
// Contents are lost when it grows.
static bool izc_reserve(izc_buffer* b, size_t n) {
    if (n <= b->size) return true;
    free(b->data); b->size = b->size ? n + n / 4 : n; b->data = (uint8_t*)malloc(b->size); if (!b->data) b->size = 0;
    return b->data;
}
// For what is much larger than its usual use: huge pages would fill it with zeros.
static bool izc_reserve_sparse(izc_buffer* b, size_t n) {
    if (n <= b->size) return true;
    if (!izc_reserve(b, n)) return false;
#if defined(__linux__) && defined(MADV_NOHUGEPAGE)
    const uintptr_t page = 1 << 16, from = ((uintptr_t)b->data + page - 1) & ~(page - 1); if (n >> 21) madvise((void*)from, ((uintptr_t)b->data + b->size - from) & ~(size_t)(page - 1), MADV_NOHUGEPAGE);
#endif
    return true;
}

// ---------------------------------------------------------------- Format

enum {
    IZC_VERSION = 1, IZC_MIN_WINDOW = 10, IZC_MAX_WINDOW = 24, IZC_MAX_HISTORY = 31, IZC_BLOCK = 1 << 20,
    IZC_SIZED = 32, IZC_CHECKED = 64, IZC_PRIMED = 128, IZC_SKIPPABLE = 0x184d2a50, IZC_TRAINED = 0x5d435a49,
    IZC_CODES = 0xffffff, IZC_HEADER = 32, IZC_MOST_THREADS = 256, IZC_COPY = 32,
    // A command has up to 7 literals and 31 match bytes, so a copy of 8 bytes and one of 32 execute it. In blocks of long tokens, those without
    // a match have 8 literals more. In entropy blocks the token 0 copies 16.
    IZC_LITERALS = 7, IZC_MATCH = 31, IZC_LINK = 16, IZC_PARTS = 512, IZC_STEP = 2048,
    IZC_REP0 = 0, IZC_REP1, IZC_NEAR, IZC_FAR,
    IZC_RAW = 0, IZC_REPEAT, IZC_LZ, IZC_ENTROPY,
    // Layouts. Where a command's literal count is: in a short or a long token, or unpacked from an entropy block's, whose literals may be
    // differences.
    IZC_SHORT = 0, IZC_LONG, IZC_UNPACKED, IZC_SUBTRACTED,
    // Added to these in small frames: of windows up to 64 KiB, without a dictionary. There offsets take one byte or two instead of two or three,
    // and may be below 32, for which matches need more than a plain copy.
    IZC_SMALL, IZC_LAYOUTS = 8, IZC_SMALL_WINDOW = 16
};
// Offsets are stored as the bias minus the offset, truncated to their class's bytes; absent high bytes are ones.
#define IZC_LEAST(tiny) ((tiny) ? 1u : 32u)
#define IZC_BIAS(tiny) ((1u << 24) - 1 + IZC_LEAST(tiny))
#define IZC_NEAR_BYTES(tiny) ((tiny) ? 1u : 2u)
#define IZC_NEARER(tiny) (IZC_LEAST(tiny) + (1u << 8 * IZC_NEAR_BYTES(tiny)))  // The first offset too far for the near class.

#define IZC_TRY(x) do { const izc_error izc_e = (x); if (izc_e) return izc_e; } while (0)

typedef struct { const uint8_t *p, *end; } izc_input;
IZC_INLINE size_t izc_left(const izc_input* in) { return (size_t)(in->end - in->p); }
// Null if there is less.
IZC_INLINE const uint8_t* izc_take(izc_input* in, size_t n) { const uint8_t* p = in->p; if (izc_left(in) < n) return NULL; in->p += n; return p; }
static izc_error izc_varint(izc_input* in, uint64_t* x) {
    *x = 0;
    for (uint32_t shift = 0; shift < 63; shift += 7) {
        if (in->p == in->end) return IZC_TRUNCATED;
        const uint8_t b = *in->p++; *x |= (uint64_t)(b & 127) << shift;
        if (b < 128) return b || !shift ? IZC_OK : IZC_CORRUPT;
    }
    return IZC_CORRUPT;
}

static izc_error izc_read_frame(izc_input* in, izc_info* f) {
    memset(f, 0, sizeof *f); const uint8_t* h = izc_take(in, 4); if (!h) return IZC_TRUNCATED;
    if ((izc_load32(h) & ~15u) == IZC_SKIPPABLE) { if (!(h = izc_take(in, 4))) return IZC_TRUNCATED; f->skip = izc_load32(h); return IZC_OK; }
    if (memcmp(h, "IZC", 3) || !h[3]) return IZC_CORRUPT;
    if (h[3] > IZC_VERSION) return IZC_NEWER;
    if (!(h = izc_take(in, 1))) return IZC_TRUNCATED;
    f->window = (*h & 31u) + IZC_MIN_WINDOW; f->checksum = *h & IZC_CHECKED; f->size = IZC_UNKNOWN; if (f->window > IZC_MAX_HISTORY) return IZC_NEWER;
    if (*h & IZC_SIZED) IZC_TRY(izc_varint(in, &f->size));
    if (*h & IZC_PRIMED) { if (!(h = izc_take(in, 4))) return IZC_TRUNCATED; if (!(f->dictionary = izc_load32(h))) return IZC_CORRUPT; }
    return IZC_OK;
}

typedef struct { uint32_t mode, bytes, payload, commands, distance, layout; } izc_block;
// No block is larger than the history or, where that is short, 2^17 bytes.
IZC_INLINE uint32_t izc_largest(uint32_t history) { return history > 20 ? IZC_BLOCK : 1u << (history < 17 ? 17 : history); }
// No bytes mean the end of a frame without a size, or with IZC_REPEAT, a restart.
static izc_error izc_read_block(izc_input* in, uint64_t remaining, uint32_t history, izc_block* b) {
    uint64_t x, y, z; IZC_TRY(izc_varint(in, &x)); memset(b, 0, sizeof *b); if (!x && remaining > INT64_MAX) return IZC_OK;
    b->mode = x & 3; if (x == IZC_REPEAT) return IZC_OK;
    if (x == IZC_LZ || x == IZC_ENTROPY) return IZC_NEWER;  // Reserved.
    x >>= 2; if (!x || x > remaining || x > izc_largest(history)) return IZC_CORRUPT;
    b->bytes = (uint32_t)x;
    if (b->mode == IZC_RAW) b->payload = b->bytes;
    if (b->mode == IZC_REPEAT) { IZC_TRY(izc_varint(in, &x)); if (!x || x > 1u << history) return IZC_CORRUPT; b->distance = (uint32_t)x; }
    if (b->mode >= IZC_LZ) {
        IZC_TRY(izc_varint(in, &y)); IZC_TRY(izc_varint(in, &z)); if (y > 2 * IZC_BLOCK || z / 2 > b->bytes) return IZC_CORRUPT;
        b->payload = (uint32_t)y; b->commands = (uint32_t)(z / 2); b->layout = 2 * (b->mode == IZC_ENTROPY) + (z & 1);
    }
    return IZC_OK;
}

// ---------------------------------------------------------------- Checksum

// XXH3 of 64 bits, by Yann Collet, without a seed.
static const uint8_t izc_secret[192] = {
    0xb8, 0xfe, 0x6c, 0x39, 0x23, 0xa4, 0x4b, 0xbe, 0x7c, 0x01, 0x81, 0x2c, 0xf7, 0x21, 0xad, 0x1c, 0xde, 0xd4, 0x6d, 0xe9, 0x83, 0x90, 0x97, 0xdb, 0x72, 0x40, 0xa4, 0xa4, 0xb7, 0xb3, 0x67, 0x1f,
    0xcb, 0x79, 0xe6, 0x4e, 0xcc, 0xc0, 0xe5, 0x78, 0x82, 0x5a, 0xd0, 0x7d, 0xcc, 0xff, 0x72, 0x21, 0xb8, 0x08, 0x46, 0x74, 0xf7, 0x43, 0x24, 0x8e, 0xe0, 0x35, 0x90, 0xe6, 0x81, 0x3a, 0x26, 0x4c,
    0x3c, 0x28, 0x52, 0xbb, 0x91, 0xc3, 0x00, 0xcb, 0x88, 0xd0, 0x65, 0x8b, 0x1b, 0x53, 0x2e, 0xa3, 0x71, 0x64, 0x48, 0x97, 0xa2, 0x0d, 0xf9, 0x4e, 0x38, 0x19, 0xef, 0x46, 0xa9, 0xde, 0xac, 0xd8,
    0xa8, 0xfa, 0x76, 0x3f, 0xe3, 0x9c, 0x34, 0x3f, 0xf9, 0xdc, 0xbb, 0xc7, 0xc7, 0x0b, 0x4f, 0x1d, 0x8a, 0x51, 0xe0, 0x4b, 0xcd, 0xb4, 0x59, 0x31, 0xc8, 0x9f, 0x7e, 0xc9, 0xd9, 0x78, 0x73, 0x64,
    0xea, 0xc5, 0xac, 0x83, 0x34, 0xd3, 0xeb, 0xc3, 0xc5, 0x81, 0xa0, 0xff, 0xfa, 0x13, 0x63, 0xeb, 0x17, 0x0d, 0xdd, 0x51, 0xb7, 0xf0, 0xda, 0x49, 0xd3, 0x16, 0x55, 0x26, 0x29, 0xd4, 0x68, 0x9e,
    0x2b, 0x16, 0xbe, 0x58, 0x7d, 0x47, 0xa1, 0xfc, 0x8f, 0xf8, 0xb8, 0xd1, 0x7a, 0xd0, 0x31, 0xce, 0x45, 0xcb, 0x3a, 0x8f, 0x95, 0x16, 0x04, 0x28, 0xaf, 0xd7, 0xfb, 0xca, 0xbb, 0x4b, 0x40, 0x7e};
#define IZC_P1 0x9e3779b185ebca87u
#define IZC_P2 0xc2b2ae3d27d4eb4fu
#define IZC_P3 0x165667b19e3779f9u
IZC_INLINE uint64_t izc_fold(uint64_t a, uint64_t b) {
#if defined(__SIZEOF_INT128__)
    __extension__ const unsigned __int128 x = (unsigned __int128)a * b; return (uint64_t)x ^ (uint64_t)(x >> 64);
#else
    const uint64_t low = (uint64_t)(uint32_t)a * (uint32_t)b, x = (a >> 32) * (uint32_t)b + (low >> 32), y = (uint32_t)a * (b >> 32) + (uint32_t)x;
    return a * b ^ ((a >> 32) * (b >> 32) + (x >> 32) + (y >> 32));
#endif
}
IZC_INLINE uint64_t izc_avalanche(uint64_t h, uint64_t prime) { h = (h ^ h >> 37) * prime; return h ^ h >> 32; }
IZC_INLINE uint64_t izc_mix(const uint8_t* p, uint32_t at) { return izc_fold(izc_load64(p) ^ izc_load64(izc_secret + at), izc_load64(p + 8) ^ izc_load64(izc_secret + at + 8)); }
static uint64_t izc_hash_short(const uint8_t* p, size_t n) {  // Of up to 240 bytes.
#define IZC_S(at) izc_load64(izc_secret + (at))
    const uint8_t* const end = p + n;
    if (n > 128) {
        uint64_t h = n * IZC_P1; for (uint32_t i = 0; i < 8; ++i) h += izc_mix(p + 16 * i, 16 * i);
        h = izc_avalanche(h, 0x165667919e3779f9u); for (uint32_t i = 8; i < n / 16; ++i) h += izc_mix(p + 16 * i, 16 * i - 125);
        return izc_avalanche(h + izc_mix(end - 16, 119), 0x165667919e3779f9u);
    }
    if (n > 16) { uint64_t h = n * IZC_P1; for (uint32_t i = 0; i <= (n - 1) / 32; ++i) h += izc_mix(p + 16 * i, 32 * i) + izc_mix(end - 16 * (i + 1), 32 * i + 16); return izc_avalanche(h, 0x165667919e3779f9u); }
    if (n > 8) {
        const uint64_t a = izc_load64(p) ^ IZC_S(24) ^ IZC_S(32), b = izc_load64(end - 8) ^ IZC_S(40) ^ IZC_S(48); uint64_t swapped = 0; for (uint32_t i = 0; i < 64; i += 8) swapped = swapped << 8 | (a >> i & 255);
        return izc_avalanche(n + swapped + b + izc_fold(a, b), 0x165667919e3779f9u);
    }
    if (n > 3) {
        uint64_t h = (izc_load32(end - 4) + ((uint64_t)izc_load32(p) << 32)) ^ IZC_S(8) ^ IZC_S(16); h ^= (h << 49 | h >> 15) ^ (h << 24 | h >> 40); h *= 0x9fb21c651e98df25u; h ^= (h >> 35) + n; h *= 0x9fb21c651e98df25u; return h ^ h >> 28;
    }
    uint64_t h = n ? ((uint32_t)p[0] << 16 | (uint32_t)p[n / 2] << 24 | p[n - 1] | (uint32_t)n << 8) ^ (uint64_t)(izc_load32(izc_secret) ^ izc_load32(izc_secret + 4)) : IZC_S(56) ^ IZC_S(64);
    h = (h ^ h >> 33) * IZC_P2; h = (h ^ h >> 29) * IZC_P3; return h ^ h >> 32;
#undef IZC_S
}
typedef void izc_striper(uint64_t* sum, const uint8_t* p, const uint8_t* secret);
IZC_INLINE void izc_stripe(uint64_t* sum, const uint8_t* p, const uint8_t* secret) {
    for (uint32_t i = 0; i < 8; ++i) { const uint64_t k = izc_load64(p + 8 * i) ^ izc_load64(secret + 8 * i); sum[i] += izc_load64(p + 8 * (i ^ 1)) + (k & 0xffffffff) * (k >> 32); }
}
#if IZC_X86
IZC_WITH_AVX2 static inline void izc_stripe_avx2(uint64_t* sum, const uint8_t* p, const uint8_t* secret) {
    for (uint32_t i = 0; i < 2; ++i) {
        const __m256i x = _mm256_loadu_si256((const __m256i*)(p + 32 * i)), k = _mm256_xor_si256(x, _mm256_loadu_si256((const __m256i*)(secret + 32 * i))), y = _mm256_add_epi64(_mm256_shuffle_epi32(x, 0x4e), _mm256_mul_epu32(k, _mm256_srli_epi64(k, 32)));
        _mm256_storeu_si256((__m256i*)(sum + 4 * i), _mm256_add_epi64(_mm256_loadu_si256((const __m256i*)(sum + 4 * i)), y));
    }
}
IZC_WITH_AVX512 static inline void izc_stripe_avx512(uint64_t* sum, const uint8_t* p, const uint8_t* secret) {
    const __m512i x = _mm512_loadu_si512(p), k = _mm512_xor_si512(x, _mm512_loadu_si512(secret)), y = _mm512_add_epi64(_mm512_shuffle_epi32(x, (_MM_PERM_ENUM)0x4e), _mm512_mul_epu32(k, _mm512_srli_epi64(k, 32)));
    _mm512_storeu_si512(sum, _mm512_add_epi64(_mm512_loadu_si512(sum), y));
}
#endif
IZC_INLINE uint64_t izc_hash_long(const uint8_t* p, size_t n, izc_striper* stripe) {
    uint64_t sum[8] = {0xc2b2ae3d, IZC_P1, IZC_P2, IZC_P3, 0x85ebca77c2b2ae63u, 0x85ebca77, 0x27d4eb2f165667c5u, 0x9e3779b1}, h = n * IZC_P1; const size_t stripes = (n - 1) / 64;
    for (size_t s = 0; s < stripes;) {
        for (const size_t to = izc_min(s + 16, stripes); s < to; ++s) stripe(sum, p + 64 * s, izc_secret + s % 16 * 8);
        if (s % 16 == 0) for (uint32_t i = 0; i < 8; ++i) sum[i] = (sum[i] ^ sum[i] >> 47 ^ izc_load64(izc_secret + 128 + 8 * i)) * 0x9e3779b1;
    }
    stripe(sum, p + n - 64, izc_secret + 121);
    for (uint32_t i = 0; i < 4; ++i) h += izc_fold(sum[2 * i] ^ izc_load64(izc_secret + 11 + 16 * i), sum[2 * i + 1] ^ izc_load64(izc_secret + 19 + 16 * i));
    return izc_avalanche(h, 0x165667919e3779f9u);
}
#define IZC_HASHER(name, ...) static uint64_t name(const uint8_t* p, size_t n) { return n <= 240 ? izc_hash_short(p, n) : izc_hash_long(p, n, __VA_ARGS__); }
IZC_FLATTEN IZC_HASHER(izc_hash_any, izc_stripe)
#if IZC_X86
IZC_FLATTEN IZC_WITH_AVX2 IZC_HASHER(izc_hash_avx2, izc_stripe_avx2)
IZC_FLATTEN IZC_WITH_AVX512 IZC_HASHER(izc_hash_avx512, izc_stripe_avx512)
#endif
#undef IZC_HASHER
// Of a frame's blocks, one after another.
static uint64_t izc_check(uint64_t check, const uint8_t* p, size_t n, uint32_t cpu) {
#if IZC_X86
    if (cpu) return (check + (cpu == 2 ? izc_hash_avx512(p, n) : izc_hash_avx2(p, n))) * IZC_P1;
#endif
    (void)cpu; return (check + izc_hash_any(p, n)) * IZC_P1;
}

// ---------------------------------------------------------------- Commands

typedef struct {
    const uint8_t *tokens, *classes, *fars, *nears, *literals; uint8_t* out;
    const uint8_t* low;          // First byte a match may read.
    uint32_t window;             // ORed into complement codes: no distance can exceed the window.
    uint32_t rep0, rep1, layout;
} izc_lz;
#define IZC_REPEATS(rep0, rep1) ((uint64_t)(rep0) | (uint64_t)(rep1) << 24 | 0xff00000000000000u)

// For four pairs of a length below 32 and a literal count: the eight more of long tokens, those without a match. Bit 5 of length + 31 is
// clear only there.
IZC_INLINE uint64_t izc_extend(uint64_t f) { return f | (~((f & 0x001f001f001f001fu) + 0x001f001f001f001fu) & 0x0020002000200020u) << 6; }
IZC_INLINE uint32_t izc_fields(const izc_lz* s, uint32_t i) {
    if (s->layout & 2) return izc_load16(s->tokens + 2 * (size_t)i);
    const uint32_t x = s->tokens[i]; return (x & 31) | (x >> 5 | (uint32_t)((s->layout & 1) && !(x & 31)) << 3) << 8;
}

IZC_INLINE uint32_t izc_near_code(const uint8_t* p, bool tiny) { return tiny ? 0xffff00u | *p : 0xff0000 | izc_load16(p); }
IZC_INLINE uint32_t izc_far_code(const uint8_t* p, bool tiny) { return tiny ? 0xff0000 | izc_load16(p) : izc_load24(p); }
// Cursors travel by value to keep the kernels' in registers.
typedef struct { uint8_t* out; const uint8_t* literals; } izc_cursors;  // Null out reports an invalid distance.
typedef struct { uint32_t of[4]; } izc_codes;
// One command with exact copies. A literal is added to the byte `previous` back, or 16 if that is less, if there is one.
IZC_INLINE bool izc_execute_one(izc_cursors* s, const uint8_t* low, uint32_t fields, uint32_t distance, uint32_t previous) {
    uint8_t* out = s->out; if (previous) previous = (uint32_t)izc_max(previous, 16);
    for (uint32_t n = fields >> 8 & 255; n--; ++out) *out = (uint8_t)(*s->literals++ + (previous && previous <= (size_t)(out - low) ? out[-(ptrdiff_t)previous] : 0));
    uint32_t n = fields & 255; s->out = out + n; if (n && distance > (size_t)(out - low)) return false;
    for (; n--; ++out) *out = out[-(ptrdiff_t)distance];
    return true;
}
// Block ends, and commands too close to the end of the output.
static bool izc_execute_exact(izc_lz* s, uint32_t n) {
    izc_cursors c = {s->out, s->literals}; const bool tiny = s->layout & IZC_SMALL; const uint32_t bias = IZC_BIAS(tiny);
    for (uint32_t i = 0; i < n; ++i) {
        const uint32_t previous = (s->layout & 3) == IZC_SUBTRACTED ? bias - (s->rep0 | s->window) : 0, old = s->rep0;
        switch (s->classes[i / 4] >> i % 4 * 2 & 3) {
            case IZC_REP0: break;
            case IZC_REP1: s->rep0 = s->rep1; s->rep1 = old; break;
            case IZC_NEAR: s->rep0 = izc_near_code(s->nears, tiny); s->rep1 = old; s->nears += tiny ? 1 : 2; break;
            default: s->rep0 = izc_far_code(s->fars, tiny); s->rep1 = old; s->fars += tiny ? 2 : 3;
        }
        if (!izc_execute_one(&c, s->low, izc_fields(s, i), bias - (s->rep0 | s->window), previous)) return false;
    }
    s->out = c.out; s->literals = c.literals; return true;
}
// Near the start of history, check each distance.
IZC_NOINLINE izc_cursors izc_execute_checked(izc_cursors s, const uint8_t* low, uint64_t fields, izc_codes code, uint32_t bias, uint32_t previous) {
    for (uint32_t i = 0; i < 4; ++i, fields >>= 16) {
        const uint32_t distance = bias - code.of[i]; if (!izc_execute_one(&s, low, (uint32_t)fields, distance, previous)) { s.out = NULL; break; }
        if (previous) previous = distance;
    }
    return s;
}

// Kernels execute groups * 4 commands. Totals were validated: stream cursors stay inside the payload, and copies overrun the output by
// less than IZC_COPY. `layout` is a constant wherever they are inlined.
IZC_INLINE bool izc_execute_portable(izc_lz* s, uint32_t groups, uint32_t layout, bool tiny) {
    const uint32_t bias = IZC_BIAS(tiny);
    izc_cursors c = {s->out, s->literals}; uint32_t previous = s->rep0 | s->window; const bool subtract = layout == IZC_SUBTRACTED;
    for (uint32_t g = 0; g < groups; ++g) {
        izc_codes code; uint32_t k = s->classes[g], least = subtract ? previous : UINT32_MAX; uint64_t f;
        if (layout >= IZC_UNPACKED) f = izc_load64(s->tokens + 8 * (size_t)g);
        else {
            f = izc_load32(s->tokens + 4 * (size_t)g); f = (f | f << 16) & 0xffff0000ffffu; f = (f | f << 8) & 0x00ff00ff00ff00ffu;
            f = (f & 0x001f001f001f001fu) | (f << 3 & 0x0700070007000700u); if (layout == IZC_LONG) f = izc_extend(f);
        }
        for (uint32_t i = 0; i < 4; ++i, k >>= 2) {
            const uint32_t old = s->rep0;
            if ((k & 3) == IZC_REP1) s->rep0 = s->rep1, s->rep1 = old;
            else if (k & 2) { if (k & 1) s->rep0 = izc_far_code(s->fars, tiny), s->fars += tiny ? 2 : 3; else s->rep0 = izc_near_code(s->nears, tiny), s->nears += tiny ? 1 : 2; s->rep1 = old; }
            code.of[i] = s->rep0 | s->window; if (code.of[i] < least) least = code.of[i];
        }
        if (IZC_LIKELY(c.out - s->low >= (ptrdiff_t)izc_max(bias - least, subtract ? 16 : 0))) for (uint32_t i = 0; i < 4; ++i, f >>= 16) {
            uint8_t x[16], y[IZC_COPY]; const uint32_t count = f >> 8 & 255;
            if (layout == IZC_SHORT) memcpy(c.out, c.literals, 8);
            else { memcpy(x, c.literals, 16); if (subtract) for (uint32_t j = 0; j < 16; ++j) x[j] = (uint8_t)(x[j] + c.out[(ptrdiff_t)j - (ptrdiff_t)izc_max(bias - previous, 16)]); memcpy(c.out, x, 16); }
            previous = code.of[i]; c.literals += count; c.out += count; 
            const uint32_t distance = bias - previous; if (tiny && distance < IZC_COPY) for (uint32_t j = 0; j < IZC_COPY; ++j) c.out[j] = c.out[(ptrdiff_t)j - (ptrdiff_t)distance]; else memcpy(y, c.out - distance, IZC_COPY), memcpy(c.out, y, IZC_COPY);
            c.out += f & 255;
        } else { c = izc_execute_checked(c, s->low, f, code, bias, subtract ? bias - previous : 0); if (!c.out) return false; previous = code.of[3]; }
    }
    s->out = c.out; s->literals = c.literals; s->tokens += (layout >= IZC_UNPACKED ? 8 : 4) * (size_t)groups; s->classes += groups; return true;
}

// For every class byte, with the classes of its commands from the last to the first.
#define IZC_ROWS1(R, d, c, b) R(d, c, b, 0) R(d, c, b, 1) R(d, c, b, 2) R(d, c, b, 3)
#define IZC_ROWS2(R, d, c) IZC_ROWS1(R, d, c, 0) IZC_ROWS1(R, d, c, 1) IZC_ROWS1(R, d, c, 2) IZC_ROWS1(R, d, c, 3)
#define IZC_ROWS3(R, d) IZC_ROWS2(R, d, 0) IZC_ROWS2(R, d, 1) IZC_ROWS2(R, d, 2) IZC_ROWS2(R, d, 3)
#define IZC_ROWS(R) IZC_ROWS3(R, 0) IZC_ROWS3(R, 1) IZC_ROWS3(R, 2) IZC_ROWS3(R, 3)

// With the next four tokens of every class side by side: which are those of the next four commands, and how far each class advances.
typedef struct { uint8_t place[4], count[4]; } izc_merge_control;
#define IZC_COUNT(k, d, c, b, a) (a == k) + (b == k) + (c == k) + (d == k)
#define IZC_MERGE_ROW(d, c, b, a) {{4 * a, 4 * b + (a == b), 4 * c + (a == c) + (b == c), 4 * d + (a == d) + (b == d) + (c == d)}, \
    {IZC_COUNT(0, d, c, b, a), IZC_COUNT(1, d, c, b, a), IZC_COUNT(2, d, c, b, a), IZC_COUNT(3, d, c, b, a)}},
static const izc_merge_control izc_merge_controls[256] = {IZC_ROWS(IZC_MERGE_ROW)};

// Merges interleave the tokens of the four classes as the classes order them, and access 64 bytes at once.
#if !IZC_NEON
static void izc_merge_portable(const uint8_t* classes, uint32_t n, const uint8_t* const from[4], uint8_t* out) {
    const uint8_t* at[4]; memcpy((void*)at, from, sizeof at);
    for (uint32_t i = 0; i < n; i += 4, out += 4) {
        const izc_merge_control* m = &izc_merge_controls[*classes++]; uint8_t next[16];
        for (uint32_t k = 0; k < 4; ++k) memcpy(next + 4 * k, at[k], 4), at[k] += m->count[k];
        for (uint32_t k = 0; k < 4; ++k) out[k] = next[m->place[k]];
    }
}
#endif

#if IZC_X86 || IZC_NEON
// A class byte fixes where four offsets, and the repeats that follow them, come from. Control bytes index
// { 16 far bytes | rep0:3 rep1:3 00 ff | 8 near bytes }; the output is { four codes | next repeats }. Bytes 24 and 25, whose outputs are
// ignored, hold the near and far cursor advances. The state is both repeats, by their bytes, and how many near and far offsets were read.
// In large frames, and small ones.
#define IZC_NEAR_L(n) 24 + 2 * n, 25 + 2 * n, 23
#define IZC_FAR_L(f) 3 * f, 3 * f + 1, 3 * f + 2
#define IZC_NEAR_S(n) 24 + n, 23, 23
#define IZC_FAR_S(f) 2 * f, 2 * f + 1, 23
#define IZC_NEXT0 1
#define IZC_NEXT1 2
#define IZC_NEXT2 3
#define IZC_NEXT3 4
#define IZC_CLASS0(S, x, y, z, u, v, w, n, f) S, x, y, z, u, v, w, n, f
#define IZC_CLASS1(S, x, y, z, u, v, w, n, f) S, u, v, w, x, y, z, n, f
#define IZC_CLASS2(S, x, y, z, u, v, w, n, f) S, IZC_NEAR_##S(n), x, y, z, IZC_NEXT##n, f
#define IZC_CLASS3(S, x, y, z, u, v, w, n, f) S, IZC_FAR_##S(f), x, y, z, n, IZC_NEXT##f
#define IZC_CODE(S, x, y, z, u, v, w, n, f) x, y, z, 22,
#define IZC_CONTROL_ROW_L(d, c, b, a) {IZC_CONTROL1(d, c, b, IZC_CLASS##a(L, 16, 17, 18, 19, 20, 21, 0, 0))},
#define IZC_CONTROL_ROW_S(d, c, b, a) {IZC_CONTROL1(d, c, b, IZC_CLASS##a(S, 16, 17, 18, 19, 20, 21, 0, 0))},
#define IZC_CONTROL1(d, c, b, ...) IZC_CODE(__VA_ARGS__) IZC_CONTROL2(d, c, IZC_CLASS##b(__VA_ARGS__))
#define IZC_CONTROL2(d, c, ...) IZC_CODE(__VA_ARGS__) IZC_CONTROL3(d, IZC_CLASS##c(__VA_ARGS__))
#define IZC_CONTROL3(d, ...) IZC_CODE(__VA_ARGS__) IZC_CONTROL4(IZC_CLASS##d(__VA_ARGS__))
#define IZC_CONTROL4(...) IZC_CODE(__VA_ARGS__) IZC_CONTROL5(__VA_ARGS__)
#define IZC_TAKEN_L(n, f) 2 * n, 3 * f
#define IZC_TAKEN_S(n, f) n, 2 * f
#define IZC_CONTROL5(S, x, y, z, u, v, w, n, f) x, y, z, u, v, w, 22, 23, IZC_TAKEN_##S(n, f), 0, 0, 0, 0, 0, 0
static const uint8_t IZC_ALIGN(32) izc_class_controls[2][256][32] = {{IZC_ROWS(IZC_CONTROL_ROW_L)}, {IZC_ROWS(IZC_CONTROL_ROW_S)}};
// How the 32 bytes that a match copies follow from those at its source: they repeat after `offset`, if that is less.
#define IZC_SPREAD8(o, i) (i) % (o), (i + 1) % (o), (i + 2) % (o), (i + 3) % (o), (i + 4) % (o), (i + 5) % (o), (i + 6) % (o), (i + 7) % (o)
#define IZC_SPREAD(o) {IZC_SPREAD8(o, 0), IZC_SPREAD8(o, 8), IZC_SPREAD8(o, 16), IZC_SPREAD8(o, 24)}
#define IZC_SPREADS(o) IZC_SPREAD(o), IZC_SPREAD(o + 1), IZC_SPREAD(o + 2), IZC_SPREAD(o + 3), IZC_SPREAD(o + 4), IZC_SPREAD(o + 5), IZC_SPREAD(o + 6), IZC_SPREAD(o + 7)
static const uint8_t IZC_ALIGN(32) izc_spreads[33][32] = {{0}, IZC_SPREADS(1), IZC_SPREADS(9), IZC_SPREADS(17), IZC_SPREADS(25)};
#endif

#if IZC_X86
// Three tiers, for x86-64-v2, v3 and v4: what differs, and then the kernel around it.
#define IZC_SSE IZC_TARGET("sse4.1")
#define IZC_AVX2 IZC_TARGET("avx2,bmi,bmi2")
#define IZC_VBMI IZC_TARGET("avx2,bmi,bmi2,avx512f,avx512vl,avx512bw,avx512vbmi")
typedef struct { const uint8_t *tokens, *classes, *nears, *fars, *literals, *nears_before, *fars_before; uint8_t* out; __m128i carry, next, before; uint32_t previous; } izc_x86;

// Bytes of 32 by index. Without the instruction, two in-lane shuffles: saturation or wraparound sets bit 7 of the indices into the other half.
IZC_INLINE IZC_SSE __m128i izc_pick_sse(__m128i low, __m128i high, __m128i index) { return _mm_or_si128(_mm_shuffle_epi8(low, _mm_adds_epu8(index, _mm_set1_epi8(0x70))), _mm_shuffle_epi8(high, _mm_sub_epi8(index, _mm_set1_epi8(16)))); }
IZC_INLINE IZC_AVX2 __m256i izc_pick_avx2(__m256i x, __m256i index) {
    return _mm256_or_si256(_mm256_shuffle_epi8(_mm256_permute2x128_si256(x, x, 0x00), _mm256_adds_epu8(index, _mm256_set1_epi8(0x70))), _mm256_shuffle_epi8(_mm256_permute2x128_si256(x, x, 0x11), _mm256_sub_epi8(index, _mm256_set1_epi8(16))));
}
IZC_INLINE IZC_VBMI __m256i izc_pick_vbmi(__m256i x, __m256i index) { return _mm256_permutexvar_epi8(index, x); }

// The codes of the next group. One group ahead: an offset's latency would otherwise be exposed after every mispredict.
#define IZC_RESOLVE(T, TARGET, ...) \
    IZC_INLINE TARGET void izc_resolve_##T(izc_x86* k, __m128i window, bool tiny) { \
        const uint8_t* const control = izc_class_controls[tiny][*k->classes++]; const __m128i* const index = (const __m128i*)control; \
        const __m128i first = _mm_loadu_si128((const __m128i*)k->fars), second = _mm_insert_epi64(k->carry, (int64_t)izc_load64(k->nears), 1); __m128i codes; \
        k->before = k->carry; k->nears_before = k->nears; k->fars_before = k->fars; k->nears += control[24]; k->fars += control[25]; __VA_ARGS__ k->next = _mm_or_si128(codes, window); \
    }
#define IZC_WIDE(T) const __m256i r = izc_pick_##T(_mm256_inserti128_si256(_mm256_castsi128_si256(first), second, 1), _mm256_load_si256((const __m256i*)index)); codes = _mm256_castsi256_si128(r); k->carry = _mm256_extracti128_si256(r, 1);
IZC_RESOLVE(sse, IZC_SSE, codes = izc_pick_sse(first, second, _mm_load_si128(index)); k->carry = izc_pick_sse(first, second, _mm_load_si128(index + 1));)
IZC_RESOLVE(avx2, IZC_AVX2, IZC_WIDE(avx2))
IZC_RESOLVE(vbmi, IZC_VBMI, IZC_WIDE(vbmi))
#undef IZC_WIDE
#undef IZC_RESOLVE

IZC_INLINE IZC_SSE void izc_copy_sse(uint8_t* out, const uint8_t* from, bool tiny) {
    const __m128i x = _mm_loadu_si128((const __m128i*)from), y = _mm_loadu_si128((const __m128i*)from + 1), *const spread = (const __m128i*)izc_spreads[tiny ? izc_min((size_t)(out - from), 32) : 0];
    _mm_storeu_si128((__m128i*)out, tiny ? izc_pick_sse(x, y, _mm_load_si128(spread)) : x); _mm_storeu_si128((__m128i*)out + 1, tiny ? izc_pick_sse(x, y, _mm_load_si128(spread + 1)) : y);
}
#define IZC_COPY32(T, TARGET) IZC_INLINE TARGET void izc_copy_##T(uint8_t* out, const uint8_t* from, bool tiny) { \
    __m256i x = _mm256_loadu_si256((const __m256i*)from); if (tiny) x = izc_pick_##T(x, _mm256_load_si256((const __m256i*)izc_spreads[izc_min((size_t)(out - from), 32)])); _mm256_storeu_si256((__m256i*)out, x); }
IZC_COPY32(avx2, IZC_AVX2)
IZC_COPY32(vbmi, IZC_VBMI)
#undef IZC_COPY32

// Four lengths and literal counts from as many tokens.
IZC_INLINE IZC_SSE uint64_t izc_split_sse(uint32_t tokens) { const uint64_t x = (uint64_t)_mm_cvtsi128_si64(_mm_cvtepu8_epi16(_mm_cvtsi32_si128((int32_t)tokens))); return (x & 0x001f001f001f001fu) | (x << 3 & 0x0700070007000700u); }
IZC_INLINE IZC_AVX2 uint64_t izc_split_avx2(uint32_t tokens) { return _pdep_u64(tokens, 0x071f071f071f071fu); }
#define izc_split_vbmi izc_split_avx2

#define IZC_EXECUTE(T, TARGET) \
    IZC_INLINE TARGET uint64_t izc_fields_##T(const uint8_t* tokens, uint32_t layout) { \
        if (layout >= IZC_UNPACKED) return izc_load64(tokens); \
        const uint64_t f = izc_split_##T(izc_load32(tokens)); return layout == IZC_LONG ? izc_extend(f) : f; \
    } \
    /* Literals and then the match of one command, by whole words. Codes have the window applied; previous is the last command's source, carried */ \
    /* on. */ \
    IZC_INLINE TARGET void izc_one_##T(izc_x86* k, uint64_t f, uint32_t code, uint32_t layout, bool tiny) { \
        const uint32_t bias = IZC_BIAS(tiny); \
        if (layout == IZC_SHORT) memcpy(k->out, k->literals, 8); \
        else { \
            __m128i x = _mm_loadu_si128((const __m128i*)k->literals); if (layout == IZC_SUBTRACTED) x = _mm_add_epi8(x, _mm_loadu_si128((const __m128i*)(k->out - bias + (tiny ? (uint32_t)izc_min(k->previous, bias - 16) : k->previous)))); \
            _mm_storeu_si128((__m128i*)k->out, x); \
        } \
        k->previous = code; k->literals += f >> 8 & 255; k->out += f >> 8 & 255; izc_copy_##T(k->out, k->out - bias + code, tiny); k->out += f & 255; \
    } \
    IZC_INLINE TARGET void izc_group_##T(izc_x86* k, __m128i window, uint32_t layout, bool tiny) { \
        const __m128i code = k->next; izc_resolve_##T(k, window, tiny); const uint64_t f = izc_fields_##T(k->tokens, layout); k->tokens += layout >= IZC_UNPACKED ? 8 : 4; \
        izc_one_##T(k, f, (uint32_t)_mm_cvtsi128_si32(code), layout, tiny); izc_one_##T(k, f >> 16, (uint32_t)_mm_extract_epi32(code, 1), layout, tiny); \
        izc_one_##T(k, f >> 32, (uint32_t)_mm_extract_epi32(code, 2), layout, tiny); izc_one_##T(k, f >> 48, (uint32_t)_mm_extract_epi32(code, 3), layout, tiny); \
    } \
    IZC_INLINE TARGET bool izc_execute_##T(izc_lz* s, uint32_t groups, uint32_t layout, bool tiny) { \
        const uint32_t bias = IZC_BIAS(tiny); \
        const __m128i window = _mm_set1_epi32((int32_t)s->window), start = _mm_cvtsi64_si128((int64_t)IZC_REPEATS(s->rep0, s->rep1)), never = _mm_set1_epi32(INT32_MAX); __m128i least = never; \
        const uint8_t *const low = s->low, *const end = s->classes + groups; const bool subtract = layout == IZC_SUBTRACTED; \
        izc_x86 k = {s->tokens, s->classes, s->nears, s->fars, s->literals, NULL, NULL, s->out, start, start, start, s->rep0 | s->window}; \
        izc_resolve_##T(&k, window, tiny); \
        while (k.classes <= end) { \
            /* Codes from the least on have offsets that the output held when it was last set, so it is only set anew once one is below. */ \
            if (!IZC_LIKELY(!_mm_movemask_epi8(_mm_cmpgt_epi32(least, k.next)))) { \
                least = _mm_set1_epi32((int32_t)(bias - izc_min((size_t)(k.out - low), bias))); \
                if (_mm_movemask_epi8(_mm_cmpgt_epi32(least, k.next)) || (subtract && k.out - low < (ptrdiff_t)izc_max(bias - k.previous, 16))) { \
                    izc_codes code; memcpy(&code, &k.next, sizeof code); const izc_cursors at = {k.out, k.literals}, exact = izc_execute_checked(at, low, izc_fields_##T(k.tokens, layout), code, bias, subtract ? bias - k.previous : 0); \
                    if (!exact.out) return false; \
                    k.out = exact.out; k.literals = exact.literals; k.tokens += layout >= IZC_UNPACKED ? 8 : 4; k.previous = code.of[3]; izc_resolve_##T(&k, window, tiny); least = never; continue; \
                } \
            } \
            izc_group_##T(&k, window, layout, tiny); \
        } \
        /* Drop the look-ahead. */ \
        const uint64_t repeats = (uint64_t)_mm_cvtsi128_si64(k.before); s->rep0 = repeats & IZC_CODES; s->rep1 = repeats >> 24 & IZC_CODES; \
        s->out = k.out; s->literals = k.literals; s->tokens = k.tokens; s->classes = end; s->nears = k.nears_before; s->fars = k.fars_before; return true; \
    }
IZC_EXECUTE(sse, IZC_SSE)
IZC_EXECUTE(avx2, IZC_AVX2)
IZC_EXECUTE(vbmi, IZC_VBMI)
#undef IZC_EXECUTE

// One shuffle for four tokens.
static IZC_SSE void izc_merge_sse(const uint8_t* classes, uint32_t n, const uint8_t* const from[4], uint8_t* out) {
    const uint8_t *a = from[0], *b = from[1], *c = from[2], *d = from[3];
    for (uint32_t i = 0; i < n; i += 4, out += 4) {
        const izc_merge_control* m = &izc_merge_controls[*classes++]; const __m128i next = _mm_setr_epi32((int)izc_load32(a), (int)izc_load32(b), (int)izc_load32(c), (int)izc_load32(d));
        const int x = _mm_cvtsi128_si32(_mm_shuffle_epi8(next, _mm_cvtsi32_si128((int)izc_load32(m->place)))); memcpy(out, &x, 4); a += m->count[0]; b += m->count[1]; c += m->count[2]; d += m->count[3];
    }
}
#define IZC_VBMI2 IZC_TARGET("bmi2,popcnt,avx512f,avx512bw,avx512vbmi2")
IZC_INLINE IZC_VBMI2 __m512i izc_expand(__m512i x, const uint8_t** p, uint64_t mask) { const __m512i y = _mm512_mask_expand_epi8(x, mask, _mm512_loadu_si512(*p)); *p += _mm_popcnt_u64(mask); return y; }
static IZC_VBMI2 void izc_merge_vbmi2(const uint8_t* classes, uint32_t n, const uint8_t* const from[4], uint8_t* out) {
    const uint8_t *a = from[0], *b = from[1], *c = from[2], *d = from[3]; const uint64_t even = 0x5555555555555555u;
    for (uint32_t i = 0; i < n; i += 64) {
        const uint64_t k = izc_load64(classes + i / 4), l = izc_load64(classes + i / 4 + 8), low = _pext_u64(k, even) | _pext_u64(l, even) << 32, high = _pext_u64(k, ~even) | _pext_u64(l, ~even) << 32;
        _mm512_storeu_si512(out + i, izc_expand(izc_expand(izc_expand(izc_expand(_mm512_setzero_si512(), &a, ~(low | high)), &b, low & ~high), &c, high & ~low), &d, low & high));
    }
}
#endif

#if IZC_NEON
// The literals of four raw tokens, a byte each.
IZC_INLINE uint32_t izc_literal_counts(uint32_t f, uint32_t layout) { const uint32_t n = f >> 5 & 0x07070707; return layout == IZC_LONG ? n | (~((f & 0x1f1f1f1f) + 0x1f1f1f1f) & 0x20202020) >> 2 : n; }
IZC_INLINE uint8x16x2_t izc_neon_sources(const uint8_t* nears, const uint8_t* fars, uint64x2_t carry) { const uint8x16x2_t r = {{vld1q_u8(fars), vreinterpretq_u8_u64(vsetq_lane_u64(izc_load64(nears), carry, 1))}}; return r; }
IZC_INLINE void izc_neon_literals(uint8_t* out, const uint8_t* literals, const uint8_t* previous, uint32_t layout) {
    if (layout == IZC_SHORT) memcpy(out, literals, 8);
    else vst1q_u8(out, layout == IZC_SUBTRACTED ? vaddq_u8(vld1q_u8(literals), vld1q_u8(previous)) : vld1q_u8(literals));
}
IZC_INLINE void izc_neon_match(uint8_t* out, const uint8_t* match, bool tiny) {
    const uint8x16x2_t x = {{vld1q_u8(match), vld1q_u8(match + 16)}}; const uint8_t* const spread = tiny ? izc_spreads[izc_min((size_t)(out - match), 32)] : NULL;
    vst1q_u8(out, tiny ? vqtbl2q_u8(x, vld1q_u8(spread)) : x.val[0]); vst1q_u8(out + 16, tiny ? vqtbl2q_u8(x, vld1q_u8(spread + 16)) : x.val[1]);
}

// A group's lengths and literal counts, in lanes that also hold their running sums: of 16 bits in entropy blocks, else of 8.
IZC_INLINE uint64_t izc_neon_lengths(const uint8_t* tokens, uint32_t layout, uint64_t* counts) {
    if (layout >= IZC_UNPACKED) { const uint64_t f = izc_load64(tokens), low = 0x00ff00ff00ff00ffu; *counts = f >> 8 & low; return f & low; }
    const uint32_t f = izc_load32(tokens); *counts = izc_literal_counts(f, layout); return f & 0x1f1f1f1f;
}

// For small frames, and raw blocks whose sources are mostly in the nearest caches: one group ahead, with two thirds of the instructions of the kernel below.
typedef struct { const uint8_t *tokens, *classes, *nears, *fars, *literals, *nears_before, *fars_before, *previous; uint8_t* out; uint64x2_t carry, next, before; } izc_near;  // Next: negative distances.
IZC_INLINE void izc_near_resolve(izc_near* k, uint32x4_t window, bool tiny) {
    const uint8_t* control = izc_class_controls[tiny][*k->classes++]; const uint8x16x2_t from = izc_neon_sources(k->nears, k->fars, k->carry);
    k->before = k->carry; k->nears_before = k->nears; k->fars_before = k->fars; k->nears += control[24]; k->fars += control[25];
    k->next = vreinterpretq_u64_u32(vsubq_u32(vorrq_u32(vreinterpretq_u32_u8(vqtbl2q_u8(from, vld1q_u8(control))), window), vdupq_n_u32(IZC_BIAS(tiny)))); k->carry = vreinterpretq_u64_u8(vqtbl2q_u8(from, vld1q_u8(control + 16)));
}
IZC_INLINE void izc_near_one(izc_near* k, uint32_t count, uint32_t length, int64_t distance, uint32_t layout, bool tiny) {
    izc_neon_literals(k->out, k->literals, tiny && k->out - k->previous < 16 ? k->out - 16 : k->previous, layout); k->literals += count; k->out += count; izc_neon_match(k->out, k->out + distance, tiny); k->out += length; k->previous = k->out + distance;
}
IZC_INLINE void izc_near_group(izc_near* k, uint32x4_t window, uint32_t layout, bool tiny) {
    const int64_t a = (int64_t)vgetq_lane_u64(k->next, 0), b = (int64_t)vgetq_lane_u64(k->next, 1); uint64_t n; const uint64_t f = izc_neon_lengths(k->tokens, layout, &n); const uint32_t w = layout >= IZC_UNPACKED ? 16 : 8; k->tokens += w / 2; izc_near_resolve(k, window, tiny);
    izc_near_one(k, n & 31, f & 31, (int32_t)a, layout, tiny); izc_near_one(k, n >> w & 31, f >> w & 31, a >> 32, layout, tiny);
    izc_near_one(k, n >> 2 * w & 31, f >> 2 * w & 31, (int32_t)b, layout, tiny); izc_near_one(k, n >> 3 * w & 31, f >> 3 * w & 31, b >> 32, layout, tiny);
}
IZC_INLINE bool izc_execute_near(izc_lz* s, uint32_t groups, uint32_t layout, bool tiny) {
    const uint32x4_t window = vdupq_n_u32(s->window); const ptrdiff_t mature = (ptrdiff_t)(~s->window & IZC_CODES) + 32; const uint8_t *const low = s->low, *const end = s->classes + groups;
    const uint64x2_t start = vdupq_n_u64(IZC_REPEATS(s->rep0, s->rep1)); izc_near k = {s->tokens, s->classes, s->nears, s->fars, s->literals, NULL, NULL, s->out - IZC_BIAS(tiny) + (s->rep0 | s->window), s->out, start, start, start};
    izc_near_resolve(&k, window, tiny);
    while (k.classes <= end) {
        if (IZC_LIKELY(k.out - low >= mature)) { do izc_near_group(&k, window, layout, tiny); while (k.classes <= end); break; }
        if (vminvq_s32(vreinterpretq_s32_u64(k.next)) >= low - k.out && (layout != IZC_SUBTRACTED || (size_t)(k.out - low) >= izc_max((size_t)(k.out - k.previous), 16))) { izc_near_group(&k, window, layout, tiny); continue; }
        int32_t distance[4]; vst1q_s32(distance, vreinterpretq_s32_u64(k.next)); izc_cursors c = {k.out, k.literals}; uint64_t n; const uint64_t f = izc_neon_lengths(k.tokens, layout, &n); const uint32_t w = layout >= IZC_UNPACKED ? 16 : 8;
        for (uint32_t i = 0; i < 4; ++i) { if (!izc_execute_one(&c, low, (uint32_t)(f >> w * i & 31) | (uint32_t)(n >> w * i & 31) << 8, (uint32_t)-distance[i], layout == IZC_SUBTRACTED ? (uint32_t)(c.out - k.previous) : 0)) return false; k.previous = c.out + distance[i]; }
        k.out = c.out; k.literals = c.literals; k.tokens += w / 2; izc_near_resolve(&k, window, tiny);
    }
    const uint64_t repeats = vgetq_lane_u64(k.before, 0); s->rep0 = repeats & IZC_CODES; s->rep1 = repeats >> 24 & IZC_CODES;
    s->out = k.out; s->literals = k.literals; s->tokens = k.tokens; s->classes = end; s->nears = k.nears_before; s->fars = k.fars_before; return true;
}

// Resolves the sources of a group's matches while it copies those of a much earlier one, so that prefetching has time to work: cores with a
// slow last-level cache would otherwise spend a third of the time waiting. All in one loop, because the copies wait while the resolving
// computes; done in turns, neither would use the other's idle cycles.
enum { IZC_AHEAD = 16 };
typedef uint32_t izc_ring[2 * IZC_AHEAD][4];  // Sources, counted from base.
typedef struct {
    const uint8_t *base, *next, *tokens, *nears, *fars, *classes, *literals, *previous; uint8_t* out;  // Previous: what literals may be added to.
    uint64_t early;  // A bit for each group that has a source before low.
    uint32x4_t at; uint64x2_t carry;
} izc_neon;
IZC_INLINE void izc_neon_resolve(izc_neon* k, uint32_t* to, uint32x4_t window, uint32x4_t least, bool young, uint32_t layout, bool tiny) {
    const uint8_t* control = izc_class_controls[tiny][*k->classes++]; const uint8x16x2_t from = izc_neon_sources(k->nears, k->fars, k->carry); k->nears += control[24]; k->fars += control[25];
    const uint32x4_t code = vorrq_u32(vreinterpretq_u32_u8(vqtbl2q_u8(from, vld1q_u8(control))), window); k->carry = vreinterpretq_u64_u8(vqtbl2q_u8(from, vld1q_u8(control + 16)));
    // A match starts where its command ends, less its length.
    uint64_t counts; const uint64_t length = izc_neon_lengths(k->next, layout, &counts); uint16x4_t starts; uint32_t total;
    if (layout >= IZC_UNPACKED) { const uint64_t ends = (length + counts) * 0x0001000100010001u; starts = vcreate_u16(ends - length); total = (uint32_t)(ends >> 48); k->next += 8; }
    else { const uint32_t ends = (uint32_t)(length + counts) * 0x01010101u; starts = vget_low_u16(vmovl_u8(vcreate_u8(ends - (uint32_t)length))); total = ends >> 24; k->next += 4; }
    const uint32x4_t source = vaddq_u32(vaddw_u16(k->at, starts), code); k->at = vaddq_u32(k->at, vdupq_n_u32(total));
    if (young) k->early = k->early << 1 | (vmaxvq_u32(vcltq_u32(source, least)) & 1);
    vst1q_u32(to, source); for (uint32_t i = 0; i < 4; ++i) __builtin_prefetch(k->base + to[i]);
}
IZC_INLINE bool izc_neon_one(izc_neon* k, uint32_t count, uint32_t length, const uint8_t* match, const uint8_t* low, bool safe, uint32_t layout, bool tiny) {
    if (IZC_LIKELY(safe)) { izc_neon_literals(k->out, k->literals, tiny && k->out - k->previous < 16 ? k->out - 16 : k->previous, layout); k->literals += count; k->out += count; izc_neon_match(k->out, match, tiny); k->out += length; }
    // Near the start of history, check each distance.
    else { izc_cursors c = {k->out, k->literals}; if (!izc_execute_one(&c, low, count << 8 | length, (uint32_t)(k->out + count - match), layout == IZC_SUBTRACTED ? (uint32_t)(k->out - k->previous) : 0)) return false; k->out = c.out; k->literals = c.literals; }
    k->previous = match + length; return true;
}
// The last group resolved is `behind` groups later.
IZC_INLINE bool izc_neon_copy(izc_neon* k, const uint32_t* source, uint32_t behind, const uint8_t* low, uint32_t layout, bool tiny) {
    uint64_t n; const uint64_t f = izc_neon_lengths(k->tokens, layout, &n); const uint32_t w = layout >= IZC_UNPACKED ? 16 : 8; k->tokens += w / 2;
    const bool safe = !(k->early >> behind & 1) && (layout != IZC_SUBTRACTED || (size_t)(k->out - low) >= izc_max((size_t)(k->out - k->previous), 16));
    return izc_neon_one(k, n & 31, f & 31, k->base + source[0], low, safe, layout, tiny) && izc_neon_one(k, n >> w & 31, f >> w & 31, k->base + source[1], low, safe, layout, tiny)
        && izc_neon_one(k, n >> 2 * w & 31, f >> 2 * w & 31, k->base + source[2], low, safe, layout, tiny) && izc_neon_one(k, n >> 3 * w & 31, f >> 3 * w & 31, k->base + source[3], low, safe, layout, tiny);
}
IZC_INLINE bool izc_execute_neon(izc_lz* s, uint32_t groups, uint32_t layout, bool tiny) {
    // Raw blocks hold their near offsets right behind the far ones: fewer than three far in sixteen commands?
    if (tiny || (layout < IZC_UNPACKED && 4 * (s->nears - s->fars) < 9 * (ptrdiff_t)groups)) return izc_execute_near(s, groups, layout, tiny);
    const uint8_t *const base = s->out - IZC_BIAS(tiny), *const low = s->low; const bool young = s->out - low < (ptrdiff_t)(~s->window & IZC_CODES) + 32; izc_ring ring;
    izc_neon k = {base, s->tokens, s->tokens, s->nears, s->fars, s->classes, s->literals, base + (s->rep0 | s->window), s->out, 0, vdupq_n_u32(0), vdupq_n_u64(IZC_REPEATS(s->rep0, s->rep1))};
    const uint32x4_t window = vdupq_n_u32(s->window), least = vdupq_n_u32(IZC_BIAS(tiny) - (uint32_t)izc_min((size_t)(s->out - low), IZC_BIAS(tiny)));  // Base may lie before address zero.
    const uint32_t lead = groups < IZC_AHEAD ? groups : IZC_AHEAD, size = 2 * IZC_AHEAD; for (uint32_t g = 0; g < lead; ++g) izc_neon_resolve(&k, ring[g], window, least, young, layout, tiny);
    for (uint32_t g = lead; g < groups; ++g) { izc_neon_resolve(&k, ring[g % size], window, least, young, layout, tiny); if (!izc_neon_copy(&k, ring[(g - lead) % size], lead, low, layout, tiny)) return false; }
    for (uint32_t g = groups - lead; g < groups; ++g) if (!izc_neon_copy(&k, ring[g % size], groups - 1 - g, low, layout, tiny)) return false;
    const uint64_t repeats = vgetq_lane_u64(k.carry, 0); s->rep0 = repeats & IZC_CODES; s->rep1 = repeats >> 24 & IZC_CODES;
    s->nears = k.nears; s->fars = k.fars; s->classes = k.classes; s->out = k.out; s->literals = k.literals; s->tokens = k.tokens; return true;
}

static void izc_merge_neon(const uint8_t* classes, uint32_t n, const uint8_t* const from[4], uint8_t* out) {
    const uint8_t *a = from[0], *b = from[1], *c = from[2], *d = from[3]; const uint8x16_t zero = vdupq_n_u8(0);
    for (uint32_t i = 0; i < n; i += 16, classes += 4) {
        // Four controls: a quad's places count from what the quads before took of each class.
        uint64_t control[4]; for (uint32_t k = 0; k < 4; ++k) memcpy(&control[k], &izc_merge_controls[classes[k]], 8);
        const uint32x4_t x = vreinterpretq_u32_u64(vcombine_u64(vcreate_u64(control[0]), vcreate_u64(control[1]))), y = vreinterpretq_u32_u64(vcombine_u64(vcreate_u64(control[2]), vcreate_u64(control[3])));
        const uint8x16_t place = vreinterpretq_u8_u32(vuzp1q_u32(x, y)); uint8x16_t taken = vreinterpretq_u8_u32(vuzp2q_u32(x, y));
        taken = vaddq_u8(taken, vextq_u8(zero, taken, 12)); taken = vaddq_u8(taken, vextq_u8(zero, taken, 8));
        // Streams lie 16 bytes apart here, not four.
        const uint8x16_t base = vaddq_u8(vextq_u8(zero, taken, 12), vreinterpretq_u8_u32(vdupq_n_u32(0x24180c00))), quad = vreinterpretq_u8_u64(vcombine_u64(vcreate_u64(0x0404040400000000u), vcreate_u64(0x0c0c0c0c08080808u)));
        const uint8x16x4_t next = {{vld1q_u8(a), vld1q_u8(b), vld1q_u8(c), vld1q_u8(d)}}; vst1q_u8(out + i, vqtbl4q_u8(next, vaddq_u8(place, vqtbl1q_u8(base, vorrq_u8(vshrq_n_u8(place, 2), quad)))));
        const uint32_t total = vgetq_lane_u32(vreinterpretq_u32_u8(taken), 3); a += total & 255; b += total >> 8 & 255; c += total >> 16 & 255; d += total >> 24;
    }
}
#endif

// What a processor runs: the merge, a kernel for each layout and, on x86, by whether it has AVX2 (1) and AVX-512 (2), assembly for Huffman
// coding and wider vectors in the encoder.
typedef struct { void (*merge)(const uint8_t* classes, uint32_t n, const uint8_t* const from[4], uint8_t* out); bool (*execute[IZC_LAYOUTS])(izc_lz*, uint32_t groups); uint32_t cpu; } izc_kernel;
#define IZC_LAYOUT(NAME, KIND, LAYOUT, SMALL, ATTRIBUTE, CALL) static ATTRIBUTE bool izc_##NAME##_##KIND(izc_lz* s, uint32_t groups) { const uint32_t layout = LAYOUT; const bool tiny = SMALL; return CALL; }
#define IZC_KERNEL(NAME, MERGE, CPU, ATTRIBUTE, CALL) \
    IZC_LAYOUT(NAME, short, IZC_SHORT, false, ATTRIBUTE, CALL) IZC_LAYOUT(NAME, long, IZC_LONG, false, ATTRIBUTE, CALL) \
    IZC_LAYOUT(NAME, unpacked, IZC_UNPACKED, false, ATTRIBUTE, CALL) IZC_LAYOUT(NAME, subtracted, IZC_SUBTRACTED, false, ATTRIBUTE, CALL) \
    IZC_LAYOUT(NAME, small_short, IZC_SHORT, true, ATTRIBUTE, CALL) IZC_LAYOUT(NAME, small_long, IZC_LONG, true, ATTRIBUTE, CALL) \
    IZC_LAYOUT(NAME, small_unpacked, IZC_UNPACKED, true, ATTRIBUTE, CALL) IZC_LAYOUT(NAME, small_subtracted, IZC_SUBTRACTED, true, ATTRIBUTE, CALL) \
    static const izc_kernel izc_kernel_##NAME = {MERGE, {izc_##NAME##_short, izc_##NAME##_long, izc_##NAME##_unpacked, izc_##NAME##_subtracted, izc_##NAME##_small_short, izc_##NAME##_small_long, izc_##NAME##_small_unpacked, izc_##NAME##_small_subtracted}, CPU}
#if !IZC_NEON
IZC_KERNEL(portable, izc_merge_portable, 0, , izc_execute_portable(s, groups, layout, tiny));
#else
IZC_KERNEL(neon, izc_merge_neon, 0, , izc_execute_neon(s, groups, layout, tiny));
#endif
#if IZC_X86
IZC_KERNEL(sse, izc_merge_sse, 0, IZC_SSE, izc_execute_sse(s, groups, layout, tiny));
IZC_KERNEL(avx2, izc_merge_sse, 1, IZC_AVX2, izc_execute_avx2(s, groups, layout, tiny));
IZC_KERNEL(vbmi, izc_merge_vbmi2, 2, IZC_VBMI, izc_execute_vbmi(s, groups, layout, tiny));
#endif
#if IZC_X86 && defined(_MSC_VER)
static IZC_TARGET("xsave") uint64_t izc_saved(void) { return _xgetbv(0); }
#endif
static const izc_kernel* izc_best_kernel(void) {
#if IZC_NEON
    return &izc_kernel_neon;
#else
#if IZC_X86
    bool sse, avx2, vbmi;
#if !defined(_MSC_VER)
#define IZC_HAS(x) __builtin_cpu_supports(x)
    sse = IZC_HAS("sse4.1"); avx2 = IZC_HAS("avx2") && IZC_HAS("bmi") && IZC_HAS("bmi2"); vbmi = avx2 && IZC_HAS("avx512vl") && IZC_HAS("avx512bw") && IZC_HAS("avx512dq") && IZC_HAS("avx512vbmi") && IZC_HAS("avx512vbmi2");
#undef IZC_HAS
#else
    // The system has to save the registers as well.
    int a[4], b[4] = {0}; __cpuid(a, 0); const int most = a[0]; __cpuid(a, 1); if (most >= 7) __cpuidex(b, 7, 0);
    const uint64_t saved = a[2] >> 27 & 1 ? izc_saved() : 0; const uint32_t wide = 1u << 3 | 1u << 5 | 1u << 8, wider = 1u << 16 | 1u << 17 | 1u << 30 | 1u << 31, bytes = 1u << 1 | 1u << 6;
    sse = a[2] >> 19 & 1; avx2 = (saved & 6) == 6 && ((uint32_t)b[1] & wide) == wide; vbmi = avx2 && (saved & 0xe6) == 0xe6 && ((uint32_t)b[1] & wider) == wider && ((uint32_t)b[2] & bytes) == bytes;
#endif
    if (sse) return vbmi ? &izc_kernel_vbmi : avx2 ? &izc_kernel_avx2 : &izc_kernel_sse;
#endif
    return &izc_kernel_portable;
#endif
}

// ---------------------------------------------------------------- Huffman coding

enum { IZC_LANES = 12, IZC_BITS = 11, IZC_UNIT_SLACK = 72, IZC_UNIT_RAW = 0, IZC_UNIT_SINGLE, IZC_UNIT_CODED, IZC_UNIT_AGAIN, IZC_STREAMS = 12 };
// What each lane has read: its last load's address, and what is left of that load below a sentinel, above the last bit used. So a mask yields
// twice the next index, the entry's place in bytes, which cores such as Neoverse V1 address faster than a scaled index.
typedef struct { uint64_t bits[IZC_LANES]; const uint8_t* at[IZC_LANES]; } izc_lanes;

IZC_INLINE uint32_t izc_reverse(uint32_t x, uint32_t n) {
    x = (x & 0x5555) << 1 | (x >> 1 & 0x5555); x = (x & 0x3333) << 2 | (x >> 2 & 0x3333); x = (x & 0x0f0f) << 4 | (x >> 4 & 0x0f0f);
    return ((x & 0xff) << 8 | x >> 8) >> (16 - n);
}
// An entry holds a symbol above its code length. The lengths make a complete code of at most `bits`. What codes shorter than `l` have filled
// repeats for the next bit, so each symbol is written once.
IZC_INLINE void izc_table(uint16_t* table, const uint8_t* lengths, uint32_t bits) {
    uint32_t count[IZC_BITS + 1] = {0}; uint8_t symbol[IZC_BITS + 1][256]; for (uint32_t s = 0; s < 256; ++s) { const uint32_t l = lengths[s]; if (l) symbol[l][count[l]++] = (uint8_t)s; }
    table[0] = 0;
    for (uint32_t l = 1, code = 0; l <= bits; ++l, code <<= 1) {
        memcpy(table + (1u << (l - 1)), table, sizeof *table << (l - 1));
        for (uint32_t i = 0; i < count[l]; ++i) table[izc_reverse(code++, l)] = (uint16_t)(l | (uint32_t)symbol[l][i] << 8);
    }
}
#if IZC_X86 && IZC_ASSEMBLY
#define IZC_SYSV __attribute__((sysv_abi))
#else
#define IZC_SYSV
#endif
static IZC_SYSV void izc_table11(uint16_t* table, const uint8_t* lengths) { izc_table(table, lengths, 11); }
static IZC_SYSV void izc_table9(uint16_t* table, const uint8_t* lengths) { izc_table(table, lengths, 9); }
#if IZC_X86 && IZC_ASSEMBLY
static IZC_SYSV void izc_ready11(uint16_t* table, const uint8_t* ready) { memcpy(table, ready, 2 << 11); }
static IZC_SYSV void izc_ready9(uint16_t* table, const uint8_t* ready) { memcpy(table, ready, 2 << 9); }
#endif

// Kernels decode groups of `rows` symbols a lane, as many as every load is sure to hold: five of 11 bits or six of 9. A group moves a lane by
// at most seven bytes.
#if !IZC_NEON
// MSVC finds these instructions only if told to, and those from before v3 take several times as long on some processors.
#if IZC_X86 && !IZC_ASSEMBLY
#define IZC_LEADING(x) (v3 ? (uint32_t)_lzcnt_u64(x) : izc_leading_zeros(x))
#define IZC_SHIFTED(x, n) (v3 ? _shrx_u64(x, n) : (x) >> (n))
#else
#define IZC_LEADING(x) izc_leading_zeros(x)
#define IZC_SHIFTED(x, n) ((x) >> (n))
#endif
IZC_INLINE void izc_decode_portable(izc_lanes* lanes, size_t groups, uint8_t* dst, const uint16_t* table, uint32_t bits, uint32_t rows, bool v3) {
    (void)v3;  // Six lanes at a time, whose bits and addresses still fit registers.
#define IZC_SIX(X) X(0) X(1) X(2) X(3) X(4) X(5)
#define IZC_OPEN(k) uint64_t held##k = lanes->bits[first + k]; const uint8_t* at##k = lanes->at[first + k];
#define IZC_REFILL(k) { const uint32_t used = IZC_LEADING(held##k); at##k += used / 8; held##k = (izc_load64(at##k) | (uint64_t)1 << 63) >> used % 8; }
#define IZC_EMIT(k) { const uint32_t entry = *(const uint16_t*)(const void*)((const uint8_t*)table + (held##k & ((2u << bits) - 2))); held##k = IZC_SHIFTED(held##k, entry & 63); out[k] = (uint8_t)(entry >> 8); }
#define IZC_CLOSE(k) lanes->bits[first + k] = held##k; lanes->at[first + k] = at##k;
    for (uint32_t first = 0; first < IZC_LANES; first += 6) {
        IZC_SIX(IZC_OPEN) uint8_t* out = dst + first;
        for (size_t g = 0; g < groups; ++g) { IZC_SIX(IZC_REFILL) for (uint32_t row = 0; row < rows; ++row, out += IZC_LANES) { IZC_SIX(IZC_EMIT) } }
        IZC_SIX(IZC_CLOSE)
    }
#undef IZC_CLOSE
#undef IZC_EMIT
#undef IZC_REFILL
#undef IZC_OPEN
#undef IZC_SIX
}
#define IZC_HUFFMAN(name, bits, rows, v3) IZC_NOINLINE void name(izc_lanes* lanes, size_t groups, uint8_t* dst, const uint16_t* table) { izc_decode_portable(lanes, groups, dst, table, bits, rows, v3); }
IZC_HUFFMAN(izc_portable11, 11, 5, false)
IZC_HUFFMAN(izc_portable9, 9, 6, false)
#if IZC_X86 && !IZC_ASSEMBLY
IZC_HUFFMAN(izc_huffman11, 11, 5, true)
IZC_HUFFMAN(izc_huffman9, 9, 6, true)
#endif
#undef IZC_HUFFMAN
#undef IZC_LEADING
#undef IZC_SHIFTED
#endif

#if IZC_ASSEMBLY
#define IZC_TEXT_(x) #x
#define IZC_TEXT(x) IZC_TEXT_(x)
#define IZC_SYMBOL(name) IZC_TEXT(__USER_LABEL_PREFIX__) name
#if defined(__ELF__)
#define IZC_FUNCTION ".hidden \\name\n .type \\name, %function\n"
#else
#define IZC_FUNCTION
#endif
#endif
#if IZC_X86 && IZC_ASSEMBLY
// Twelve independent bit lanes. They take every register but rcx, rdi (output), r9 (index mask or sentinel) and rsp, so the decoding table
// lives in the frame, where the caller's function builds it. The frame holds each lane's address, the limit at 96, the groups left at 104,
// those of a batch at 112, the lanes' address at 120, and the table at 128.
// (lanes, groups, output, last address to load from, table builder, its argument) -> groups that the input was too short for.
#ifdef __cplusplus
extern "C" {
#endif
extern IZC_SYSV size_t izc_huffman11(izc_lanes*, size_t groups, uint8_t* dst, const uint8_t* limit, IZC_SYSV void (*build)(uint16_t*, const uint8_t*), const uint8_t* lengths);
extern IZC_SYSV size_t izc_huffman9(izc_lanes*, size_t groups, uint8_t* dst, const uint8_t* limit, IZC_SYSV void (*build)(uint16_t*, const uint8_t*), const uint8_t* lengths);
#ifdef __cplusplus
}
#endif
__asm__(
    ".text\n .intel_syntax noprefix\n"
    // op for each lane's register, with its number in .Lizc_k.
    ".macro izc_each op, row\n .set .Lizc_k, 0\n .irp lane, r10,r11,r12,r13,r14,r15,rax,rbx,rsi,rdx,rbp,r8\n \\op \\lane, \\row\n .set .Lizc_k, .Lizc_k + 1\n .endr\n .endm\n"
    ".macro izc_decode lane, row\n andn rcx, r9, \\lane\n movzx ecx, word ptr [rsp + rcx + 128]\n shrx \\lane, \\lane, rcx\n mov byte ptr [rdi + 12 * \\row + .Lizc_k], ch\n .endm\n"
    // A sentinel in bit 63 lets the leading zeros count the bits used.
    ".macro izc_used lane, row\n lzcnt \\lane, \\lane\n .endm\n"
    ".macro izc_advance lane, row\n mov rcx, \\lane\n shr rcx, 3\n add [rsp + 8 * .Lizc_k], rcx\n and \\lane, 7\n .endm\n"
    ".macro izc_load lane, row\n mov rcx, [rsp + 8 * .Lizc_k]\n mov rcx, [rcx]\n or rcx, r9\n shrx \\lane, rcx, \\lane\n .endm\n"
    ".macro izc_furthest lane, row\n cmp rcx, [rsp + 8 * .Lizc_k]\n cmovb rcx, [rsp + 8 * .Lizc_k]\n .endm\n"
    ".macro izc_restore lane, row\n mov \\lane, [rcx + 8 * .Lizc_k]\n .endm\n"
    ".macro izc_save lane, row\n mov [rcx + 8 * .Lizc_k], \\lane\n .endm\n"
    ".macro izc_huffman name, bits, rows\n .globl \\name\n" IZC_FUNCTION " .p2align 4\n \\name:\n"
    " .irp r, rbp,rbx,r12,r13,r14,r15\n push \\r\n .endr\n sub rsp, 128 + 4096 + 8\n"
    " .irp at, 0,32,64\n vmovdqu ymm0, [rdi + 96 + \\at]\n vmovdqu [rsp + \\at], ymm0\n .endr\n vzeroupper\n"
    " mov [rsp + 120], rdi\n mov [rsp + 104], rsi\n mov [rsp + 96], rcx\n mov rbx, rdx\n lea rdi, [rsp + 128]\n mov rsi, r9\n call r8\n"
    " mov rdi, rbx\n mov rcx, [rsp + 120]\n izc_each izc_restore\n"
    // A group advances no lane by more than seven bytes.
    ".Lizc_batch\\@:\n xor ecx, ecx\n izc_each izc_furthest\n mov r9, [rsp + 96]\n sub r9, rcx\n shr r9, 3\n mov rcx, [rsp + 104]\n cmp r9, rcx\n cmova r9, rcx\n"
    " sub [rsp + 104], r9\n mov [rsp + 112], r9\n test r9, r9\n jz .Lizc_done\\@\n .p2align 6\n"
    // Separate passes: loads come well after the writes of the addresses they need.
    ".Lizc_group\\@:\n movabs r9, 1 << 63\n izc_each izc_used\n izc_each izc_advance\n izc_each izc_load\n mov r9, 1 - (2 << \\bits)\n"
    " .set .Lizc_row, 0\n .rept \\rows\n izc_each izc_decode, .Lizc_row\n .set .Lizc_row, .Lizc_row + 1\n .endr\n"
    " add rdi, 12 * \\rows\n dec qword ptr [rsp + 112]\n jnz .Lizc_group\\@\n jmp .Lizc_batch\\@\n"
    ".Lizc_done\\@:\n mov rcx, [rsp + 120]\n izc_each izc_save\n .irp at, 0,32,64\n vmovdqu ymm0, [rsp + \\at]\n vmovdqu [rcx + 96 + \\at], ymm0\n .endr\n vzeroupper\n"
    " mov rax, [rsp + 104]\n add rsp, 128 + 4096 + 8\n .irp r, r15,r14,r13,r12,rbx,rbp\n pop \\r\n .endr\n ret\n .endm\n"
    "izc_huffman " IZC_SYMBOL("izc_huffman11") ", 11, 5\n izc_huffman " IZC_SYMBOL("izc_huffman9") ", 9, 6\n"
    ".purgem izc_huffman\n .purgem izc_save\n .purgem izc_restore\n .purgem izc_furthest\n .purgem izc_load\n .purgem izc_advance\n .purgem izc_used\n .purgem izc_decode\n .purgem izc_each\n"
    ".att_syntax prefix\n");
#elif IZC_NEON
// Every lane in registers, which compilers do not manage: x0-x7 and x20-x23 hold bits, x10-x17 and x24-x27 addresses.
#ifdef __cplusplus
extern "C" {
#endif
extern void izc_huffman11(izc_lanes*, size_t groups, uint8_t* dst, const uint16_t* table);
extern void izc_huffman9(izc_lanes*, size_t groups, uint8_t* dst, const uint16_t* table);
#ifdef __cplusplus
}
#endif
__asm__(
    ".text\n"
    ".macro izc_state op\n .set .Lizc_at, 0\n .irp r, x0,x1,x2,x3,x4,x5,x6,x7,x20,x21,x22,x23, x10,x11,x12,x13,x14,x15,x16,x17,x24,x25,x26,x27\n \\op \\r, [x8, #.Lizc_at]\n .set .Lizc_at, .Lizc_at + 8\n .endr\n .endm\n"
    ".macro izc_fill bits, at\n clz x8, \\bits\n add \\at, \\at, x8, lsr #3\n and x8, x8, #7\n ldr \\bits, [\\at]\n orr \\bits, \\bits, #0x8000000000000000\n lsr \\bits, \\bits, x8\n .endm\n"
    ".macro izc_pair a, b, column, width\n and x8, \\a, #((2 << \\width) - 2)\n and x9, \\b, #((2 << \\width) - 2)\n ldrh w8, [x19, x8]\n ldrh w9, [x19, x9]\n lsr \\a, \\a, x8\n lsr \\b, \\b, x9\n"
    " bfxil w9, w8, #8, #8\n strh w9, [x28, #(.Lizc_at + \\column)]\n .endm\n"
    ".macro izc_huffman name, width, rows\n .globl \\name\n" IZC_FUNCTION " .p2align 4\n \\name:\n"
    " stp x29, x30, [sp, #-96]!\n stp x19, x20, [sp, #16]\n stp x21, x22, [sp, #32]\n stp x23, x24, [sp, #48]\n stp x25, x26, [sp, #64]\n stp x27, x28, [sp, #80]\n"
    " mov x8, x0\n mov x30, x1\n mov x28, x2\n mov x19, x3\n fmov d0, x8\n izc_state ldr\n .p2align 5\n"
    ".Lizc_group\\@:\n .irp k, 0,1,2,3,4,5,6,7\n izc_fill x\\k, x1\\k\n .endr\n izc_fill x20, x24\n izc_fill x21, x25\n izc_fill x22, x26\n izc_fill x23, x27\n .set .Lizc_at, 0\n"
    " .rept \\rows\n izc_pair x0, x1, 0, \\width\n izc_pair x2, x3, 2, \\width\n izc_pair x4, x5, 4, \\width\n izc_pair x6, x7, 6, \\width\n izc_pair x20, x21, 8, \\width\n izc_pair x22, x23, 10, \\width\n"
    " .set .Lizc_at, .Lizc_at + 12\n .endr\n add x28, x28, #.Lizc_at\n subs x30, x30, #1\n b.ne .Lizc_group\\@\n fmov x8, d0\n izc_state str\n"
    " ldp x27, x28, [sp, #80]\n ldp x25, x26, [sp, #64]\n ldp x23, x24, [sp, #48]\n ldp x21, x22, [sp, #32]\n ldp x19, x20, [sp, #16]\n ldp x29, x30, [sp], #96\n ret\n .endm\n"
    "izc_huffman " IZC_SYMBOL("izc_huffman11") ", 11, 5\n izc_huffman " IZC_SYMBOL("izc_huffman9") ", 9, 6\n"
    ".purgem izc_huffman\n .purgem izc_pair\n .purgem izc_fill\n .purgem izc_state\n");
#endif

// Code lengths are nibbles; 12 and 13 run absent symbols (3-18, 19-274), 14 repeats the previous length (4-19).
typedef struct { izc_input* in; uint32_t held; bool have, short_; } izc_nibbles;
static uint32_t izc_nibble(izc_nibbles* n) {
    n->have = !n->have; if (!n->have) return n->held;
    const uint8_t* p = izc_take(n->in, 1); if (!p) { n->short_ = true; return 15; }
    n->held = *p >> 4; return *p & 15;
}
typedef struct { uint16_t bits, length; } izc_symbol;
typedef struct { uint8_t lengths[256]; uint32_t longest; const uint16_t* table; const izc_symbol* symbols; } izc_codebook;  // A stream's last code, if its longest has any bits, and what a dictionary has ready for it.
// Runs are short, and calls for lengths that nobody can predict are slow.
static izc_error izc_read_lengths(izc_input* in, izc_codebook* book) {
    izc_nibbles n = {in, 0, false, false}; uint32_t slots = 0, last = 0; uint8_t lengths[256 + 16]; book->longest = 0; book->table = NULL; book->symbols = NULL;
    for (uint32_t s = 0, end; s < 256; s = end) {
        uint32_t x = izc_nibble(&n), run = 1;
        if (x == 12) run = 3 + izc_nibble(&n), x = 0;
        else if (x == 13) run = 19 + izc_nibble(&n), run += izc_nibble(&n) << 4, x = 0;
        else if (x == 14 && s) run = 4 + izc_nibble(&n), x = last;
        if (n.short_ || x > IZC_BITS || run > 256 - s) return IZC_CORRUPT;
        if (x > book->longest) book->longest = x;
        if (x) slots += run << (IZC_BITS - x);
        for (end = s + run, last = x; s < end; s += 16) memset(lengths + s, (int)x, 16);
    }
    memcpy(book->lengths, lengths, 256);
    return slots == 1u << IZC_BITS ? IZC_OK : IZC_CORRUPT;
}

// An entropy block's streams, whose units share twelve lanes. They decode into scratch: what the kernels read from `keep` on, what is only
// merged from `spare` on.
typedef struct { izc_input in; uint8_t *keep, *spare; izc_codebook* books; bool assembly; izc_lanes lanes; const uint8_t *limit, *ends[IZC_LANES]; } izc_streams;

// Sizes come as the least and what each has more, in as many bits as the largest needs. Padded has room for the payload and 65 bytes.
static izc_error izc_open_lanes(izc_streams* s, size_t after, uint8_t* padded) {
    uint64_t head, total = 0; if (izc_varint(&s->in, &head)) return IZC_CORRUPT; const uint32_t bits = head & 31; const uint64_t least = head >> 5; uint32_t size[IZC_LANES]; if (bits > 24 || least > izc_left(&s->in)) return IZC_CORRUPT;
    const uint8_t* p = izc_take(&s->in, (IZC_LANES * bits + 7) / 8); if (!p) return IZC_CORRUPT;
    for (uint32_t k = 0, at = 0; k < IZC_LANES; ++k) { uint32_t more = 0; for (uint32_t i = 0; i < bits; ++i, ++at) more |= (p[at / 8] >> at % 8 & 1u) << i; total += size[k] = (uint32_t)least + more; }
    if (!(p = izc_take(&s->in, total < SIZE_MAX ? (size_t)total : SIZE_MAX))) return IZC_CORRUPT;
    s->limit = s->in.end + after - 8; if (izc_left(&s->in) + after < 64) { memcpy(padded + 1, p, (size_t)total); memset(padded + 1 + total, 0, 64); p = padded + 1; s->limit = p + total + 56; }
    for (uint32_t k = 0; k < IZC_LANES; ++k) s->lanes.bits[k] = (uint64_t)1 << 56, s->lanes.at[k] = p - 1, s->ends[k] = p += size[k];
    return IZC_OK;
}
static bool izc_lanes_used_up(const izc_streams* s) { bool ok = true; for (uint32_t k = 0; k < IZC_LANES; ++k) ok &= s->lanes.at[k] + 1 == s->ends[k]; return ok; }

IZC_INLINE bool izc_decode_unit(izc_streams* from, const izc_codebook* book, uint8_t* dst, uint32_t n, uint32_t bits, uint32_t rows) {
    izc_lanes* const lanes = &from->lanes; const uint8_t* const limit = from->limit; const uint32_t group = rows * IZC_LANES, groups = (n + group - 1) / group; size_t left = groups; uint32_t back[IZC_LANES] = {0}; const uint8_t* const lengths = book->lengths;
#if IZC_X86 && IZC_ASSEMBLY
    if (from->assembly) {
        const uint8_t* const from_table = (const uint8_t*)book->table;
        left = bits == 9 ? izc_huffman9(lanes, groups, dst, limit, from_table ? izc_ready9 : izc_table9, from_table ? from_table : lengths) : izc_huffman11(lanes, groups, dst, limit, from_table ? izc_ready11 : izc_table11, from_table ? from_table : lengths);
    }
    else
#endif
    {
        uint16_t made[1 << IZC_BITS]; const uint16_t* const table = book->table ? book->table : made; if (!book->table) (bits == 9 ? izc_table9 : izc_table11)(made, lengths);
        // Lanes may run into each other, but no load past the limit: however corrupt they are, a group that could is refused.
        while (left) {
            const uint8_t* furthest = lanes->at[0]; for (uint32_t s = 1; s < IZC_LANES; ++s) if (lanes->at[s] > furthest) furthest = lanes->at[s];
            const size_t run = furthest > limit ? 0 : izc_min(left, (size_t)(limit - furthest) / 7); uint8_t* out = dst + (groups - left) * group; if (!run) break;
#if IZC_NEON
            (bits == 9 ? izc_huffman9 : izc_huffman11)(lanes, run, out, table);
#else
#if IZC_X86 && !IZC_ASSEMBLY
            if (from->assembly) (bits == 9 ? izc_huffman9 : izc_huffman11)(lanes, run, out, table); else
#endif
            (bits == 9 ? izc_portable9 : izc_portable11)(lanes, run, out, table);
#endif
            left -= run;
        }
    }
    if (left) return false;
    // The last group goes past the unit: the lanes go back to where it ends.
    for (uint32_t i = n; i < groups * group; ++i) back[i % IZC_LANES] += lengths[dst[i]];
    for (uint32_t s = 0; s < IZC_LANES; ++s) { const int32_t last = (int32_t)izc_leading_zeros(lanes->bits[s]) - (int32_t)back[s]; lanes->at[s] += (last - (last & 7)) / 8; lanes->bits[s] = (uint64_t)1 << (63 - (last & 7)); }
    return true;
}
// Decodes one unit into dst, writing up to IZC_UNIT_SLACK bytes past it.
static izc_error izc_read_unit(izc_streams* s, uint32_t stream, uint8_t* dst, size_t room, uint32_t* n) {
    uint64_t head; izc_input* const in = &s->in; izc_codebook* const book = s->books + stream; if (izc_varint(in, &head)) return IZC_CORRUPT; const uint32_t kind = head & 3; if (head >> 2 > room) return IZC_CORRUPT;
    *n = (uint32_t)(head < 4 ? room : head >> 2); const uint8_t* next;
    if (kind == IZC_UNIT_RAW) { if (!(next = izc_take(in, *n))) return IZC_CORRUPT; memcpy(dst, next, *n); return IZC_OK; }
    if (kind == IZC_UNIT_SINGLE) { if (!(next = izc_take(in, 1))) return IZC_CORRUPT; memset(dst, *next, *n); return IZC_OK; }
    if (kind == IZC_UNIT_CODED) IZC_TRY(izc_read_lengths(in, book)); else if (!book->longest) return IZC_CORRUPT;
    return (book->longest <= 9 ? izc_decode_unit(s, book, dst, *n, 9, 6) : izc_decode_unit(s, book, dst, *n, 11, 5)) ? IZC_OK : IZC_CORRUPT;
}

// ---------------------------------------------------------------- Blocks

// What every small frame starts with, as a trained dictionary without content: tables for classes, for tokens of all classes but one, and for
// the high bytes of far codes. Too few of these come to pay for tables of their own.
static const uint8_t izc_common[] = {
    'I', 'Z', 'C', ']', 132, 102, 185, 170, 166, 119, 150, 119, 185, 186, 14, 185, 186, 186, 187, 166, 118, 187, 186, 183, 135, 183, 120,
    166, 103, 186, 187, 183, 120, 183, 103, 185, 185, 14, 186, 126, 186, 94, 185, 186, 14, 186, 185, 14, 186, 94, 186, 187, 106, 122, 168,
    171, 107, 107, 119, 139, 183, 62, 186, 186, 14, 167, 134, 187, 186, 167, 118, 184, 119, 184, 119, 187, 171, 184, 103, 183, 103, 166,
    119, 187, 171, 183, 119, 182, 103, 186, 110, 186, 170, 184, 120, 187, 187, 184, 119, 183, 103, 183, 103, 187, 171, 183, 103, 166, 70,
    178, 62, 185, 254, 43, 187, 103, 102, 119, 136, 136, 153, 153, 170, 154, 170, 171, 171, 235, 115, 137, 136, 170, 170, 235, 191, 187,
    169, 153, 186, 254, 235, 146, 171, 186, 254, 235, 163, 171, 186, 254, 235, 163, 171, 171, 235, 191, 14, 178, 186, 170, 235, 191, 30,
    255, 155, 153, 69, 85, 85, 102, 118, 14, 232, 112, 136, 152, 14, 187, 186, 85, 86, 118, 119, 136, 136, 233, 161, 169, 169, 186, 62, 102,
    117, 119, 136, 233, 161, 30, 171, 235, 101, 118, 119, 136, 152, 153, 154, 234, 176, 158, 103, 119, 136, 152, 153, 169, 46, 235, 121,
    118, 135, 152, 153, 169, 30, 235, 123, 118, 136, 152, 153, 170, 186, 186, 222, 119, 136, 153, 153, 170, 186, 171, 235, 9, 155, 153, 73,
    68, 85, 102, 102, 231, 128, 62, 233, 176, 14, 85, 102, 119, 135, 136, 152, 30, 154, 234, 176, 62, 85, 118, 135, 136, 153, 153, 234, 178,
    142, 101, 119, 136, 152, 169, 169, 30, 235, 106, 119, 136, 152, 153, 170, 186, 170, 186, 190, 118, 135, 152, 153, 170, 186, 171, 171,
    235, 107, 135, 152, 153, 170, 186, 254, 187, 118, 136, 153, 170, 186, 222, 255, 255, 235, 191, 254, 235, 191, 254, 235, 191, 254, 235,
    191, 254, 235, 191, 254, 235, 162, 62, 233, 133, 46, 231, 99, 30, 85, 85, 68, 52, 178, 255, 255, 255, 255};
struct izc_dictionary { uint8_t* data; const uint8_t* content; size_t size; uint32_t id; izc_codebook books[IZC_STREAMS]; uint16_t tables[IZC_STREAMS][1 << IZC_BITS]; izc_symbol symbols[IZC_STREAMS][256]; };

struct izc_decoder {
    const izc_kernel* kernel; izc_buffer scratch; izc_lz lz;
    izc_info frame; uint64_t check; izc_codebook books[IZC_STREAMS];
    // Streaming: the history and what follows it, a payload that arrives in pieces, and a header that does.
    izc_buffer history, pending; size_t reach, limit, mirror, pended; uint64_t left; izc_block block; uint8_t header[IZC_HEADER]; uint32_t header_size, stage, widest;
    izc_dictionary* common; bool booked;  // Whether books are those that the frame started with, or later ones.
    const izc_dictionary* dictionary; size_t primed;  // Bytes of the dictionary that history starts with.
};

IZC_INLINE size_t izc_class_bytes(uint32_t commands) { return ((size_t)commands + 3) / 4; }
// How many of n commands have each class.
static bool izc_count_classes(const uint8_t* p, uint32_t n, uint32_t count[4]) {
    const size_t bytes = izc_class_bytes(n); size_t i = 0; count[1] = count[2] = count[3] = 0; if (n % 4 && p[bytes - 1] >> n % 4 * 2) return false;
    while (i < bytes) {
        uint64_t x; if (bytes - i >= 8) x = izc_load64(p + i), i += 8; else x = p[i++];
        const uint64_t low = x & 0x5555555555555555u, high = x >> 1 & 0x5555555555555555u; count[1] += izc_popcount(low & ~high); count[2] += izc_popcount(high & ~low); count[3] += izc_popcount(high & low);
    }
    count[0] = n - count[1] - count[2] - count[3]; return true;
}

// The codes that a frame starts with.
static bool izc_first_books(izc_codebook* books, const izc_dictionary* from, bool tiny, izc_dictionary** common) {
    if (tiny && !(from = *common) && !(from = *common = izc_dictionary_new(izc_common, sizeof izc_common))) return false;
    if (from) memcpy(books, from->books, sizeof from->books); else for (uint32_t k = 0; k < IZC_STREAMS; ++k) books[k].longest = 0;
    return true;
}
IZC_INLINE uint8_t* izc_room(uint8_t** at, size_t n) { uint8_t* p = *at; *at += n + IZC_UNIT_SLACK; return p; }
// A stream of n bytes in entropy units. A single raw unit is borrowed when enough input follows it for vector reads.
static const uint8_t* izc_read_stream(izc_streams* s, uint32_t stream, uint8_t** at, size_t n) {
    uint8_t* out = izc_room(at, n); izc_input peek = s->in; uint64_t head; if (!n) return out;
    if (!izc_varint(&peek, &head) && head == IZC_UNIT_RAW && izc_left(&peek) >= n + 64) { s->in = peek; return izc_take(&s->in, n); }
    for (size_t i = 0; i < n;) { uint32_t k; if (izc_read_unit(s, stream, out + i, n - i, &k)) return NULL; i += k; }
    return out;
}

// GCC would not vectorize the loops over tokens and planes at -O2, at a third of the speed of entropy decoding.
#if defined(__OPTIMIZE__) && defined(__GNUC__) && !defined(__clang__)
#pragma GCC push_options
#pragma GCC optimize("O3")
#endif
// Raw tokens without a match have `more` literals more. In entropy blocks, whose fields are wanted, only the token 0 has: 16.
IZC_INLINE uint32_t izc_read_tokens(const uint8_t* __restrict tokens, uint32_t n, uint32_t more, uint8_t* __restrict fields, uint32_t* literals) {
    uint32_t total = 0, matched = 0, i = 0;
#if IZC_X86  // Twice as fast as what GCC and Clang make of the loop below, and MSVC makes nothing of it.
    const __m128i zero = _mm_setzero_si128(), extra = _mm_set1_epi8((char)more); __m128i counts = zero, lengths = zero;
    for (; i + 16 <= n; i += 16) {
        const __m128i x = _mm_loadu_si128((const __m128i*)(tokens + i)), length = _mm_and_si128(x, _mm_set1_epi8(31)), count = _mm_or_si128(_mm_and_si128(_mm_srli_epi16(x, 5), _mm_set1_epi8(7)), _mm_and_si128(_mm_cmpeq_epi8(fields ? x : length, zero), extra));
        if (fields) _mm_storeu_si128((__m128i*)(fields + 2 * (size_t)i), _mm_unpacklo_epi8(length, count)), _mm_storeu_si128((__m128i*)(fields + 2 * (size_t)i + 16), _mm_unpackhi_epi8(length, count));
        counts = _mm_add_epi64(counts, _mm_sad_epu8(count, zero)); lengths = _mm_add_epi64(lengths, _mm_sad_epu8(length, zero));
    }
    total = (uint32_t)_mm_cvtsi128_si32(_mm_add_epi32(counts, _mm_srli_si128(counts, 8))); matched = (uint32_t)_mm_cvtsi128_si32(_mm_add_epi32(lengths, _mm_srli_si128(lengths, 8)));
#endif
    for (; i < n; ++i) { const uint8_t x = tokens[i], length = x & 31, count = (uint8_t)((x >> 5) + ((fields ? x : length) ? 0 : more)); if (fields) fields[2 * (size_t)i] = length, fields[2 * (size_t)i + 1] = count; total += count; matched += length; }
    *literals = total; return matched;
}
static uint32_t izc_sum_tokens(const uint8_t* tokens, uint32_t n, uint32_t more, uint32_t* literals) { return izc_read_tokens(tokens, n, more, NULL, literals); }
static uint32_t izc_unpack_tokens(const uint8_t* tokens, uint32_t n, uint8_t* fields, uint32_t* literals) { return izc_read_tokens(tokens, n, 16, fields, literals); }
static void izc_interleave2(uint8_t* __restrict out, const uint8_t* a, const uint8_t* b, uint32_t n) { for (size_t i = 0; i < n; ++i) out[2 * i] = a[i], out[2 * i + 1] = b[i]; }
static void izc_interleave3(uint8_t* __restrict out, const uint8_t* a, const uint8_t* b, const uint8_t* c, uint32_t n) { for (size_t i = 0; i < n; ++i) out[3 * i] = a[i], out[3 * i + 1] = b[i], out[3 * i + 2] = c[i]; }
#if defined(__OPTIMIZE__) && defined(__GNUC__) && !defined(__clang__)
#pragma GCC pop_options
#endif

enum { IZC_AT_FRAME, IZC_AT_BLOCK, IZC_AT_CHECK, IZC_IN_PAYLOAD, IZC_IN_SKIPPED, IZC_DONE, IZC_FAILED };  // Stages.

// Executes one LZ block. after: readable bytes behind the payload; room: writable bytes at out, at least the block's.
static izc_error izc_decode_lz(izc_decoder* d, const izc_block* b, const uint8_t* payload, size_t after, size_t room) {
    izc_lz* s = &d->lz; const uint32_t n = b->commands; const bool raw = b->mode == IZC_LZ; uint32_t count[4], literals, matched; izc_streams from; const bool tiny = d->frame.window <= IZC_SMALL_WINDOW && !d->frame.dictionary; const uint32_t near_ = IZC_NEAR_BYTES(tiny);
    if (!raw && !d->booked && !(d->booked = izc_first_books(d->books, d->frame.dictionary ? d->dictionary : NULL, tiny, &d->common))) return IZC_MEMORY;
    from.in.p = payload; from.in.end = payload + b->payload; from.books = d->books; from.assembly = d->kernel->cpu != 0;
    s->layout = b->layout | (tiny ? IZC_SMALL : 0);
    if (raw) {
        // Tokens come last, so every other stream may be read past its end.
        if (!(s->classes = izc_take(&from.in, izc_class_bytes(n))) || !izc_count_classes(s->classes, n, count) || !(s->fars = izc_take(&from.in, (size_t)count[IZC_FAR] * (near_ + 1))) || !(s->nears = izc_take(&from.in, (size_t)count[IZC_NEAR] * near_)) || izc_left(&from.in) < n) return IZC_CORRUPT;
        s->tokens = from.in.end - n; s->literals = from.in.p; matched = izc_sum_tokens(s->tokens, n, b->layout == IZC_LONG ? 8 : 0, &literals);
    } else {
        const size_t spare = 3 * (size_t)n + 5 * IZC_UNIT_SLACK, keep = izc_class_bytes(n) + 2 * (size_t)n + b->bytes + 3 * (size_t)n + 5 * IZC_UNIT_SLACK;
        if (!izc_reserve(&d->scratch, spare + keep + b->payload + 65)) return IZC_MEMORY;
        from.spare = d->scratch.data; from.keep = from.spare + spare; IZC_TRY(izc_open_lanes(&from, after, from.keep + keep)); uint8_t* const again = from.spare; const uint8_t* token[4];
        if (!(s->classes = izc_read_stream(&from, 0, &from.keep, izc_class_bytes(n))) || !izc_count_classes(s->classes, n, count)) return IZC_CORRUPT;
        for (uint32_t k = 0; k < 4; ++k) if (!(token[k] = izc_read_stream(&from, 1 + k, &from.spare, count[k]))) return IZC_CORRUPT;
        uint8_t *merged = izc_room(&from.spare, n), *fields = izc_room(&from.keep, 2 * (size_t)n); d->kernel->merge(s->classes, n, token, merged); s->tokens = fields; matched = izc_unpack_tokens(merged, n, fields, &literals); from.spare = again;
    }
    if ((uint64_t)literals + matched > b->bytes) return IZC_CORRUPT;
    const uint32_t stored = b->bytes - matched, last = stored - literals;
    if (raw) { if ((size_t)(s->tokens - s->literals) != stored) return IZC_CORRUPT; }
    else {
        const uint8_t *x, *y, *z = NULL; const uint32_t f = count[IZC_FAR], c = count[IZC_NEAR]; uint8_t* again = from.spare;
        if (!(s->literals = izc_read_stream(&from, b->layout == IZC_SUBTRACTED ? 11 : 5, &from.keep, stored)) || !(x = izc_read_stream(&from, 6, &from.spare, f)) || !(y = izc_read_stream(&from, 7, &from.spare, f)) || (!tiny && !(z = izc_read_stream(&from, 8, &from.spare, f)))) return IZC_CORRUPT;
        uint8_t* fars = izc_room(&from.keep, 3 * (size_t)f); if (tiny) izc_interleave2(fars, x, y, f); else izc_interleave3(fars, x, y, z, f);
        s->fars = fars; from.spare = again; uint8_t* nears = tiny ? NULL : izc_room(&from.keep, 2 * (size_t)c);
        if (!(x = izc_read_stream(&from, 9, tiny ? &from.keep : &from.spare, c)) || (!tiny && !(y = izc_read_stream(&from, 10, &from.spare, c))) || izc_left(&from.in) || !izc_lanes_used_up(&from)) return IZC_CORRUPT;
        if (!tiny) izc_interleave2(nears, x, y, c);
        s->nears = tiny ? x : nears;
    }
    // The kernel overruns output by up to 31 bytes and raw streams by up to 16: finish with exact copies.
    uint32_t fast = raw && n + after < 32 ? 0 : n;
    for (size_t tail = room - b->bytes + last; fast && tail < IZC_COPY;) { --fast; const uint32_t x = izc_fields(s, fast); tail += (x >> 8) + (x & 255); }
    const uint32_t groups = fast / 4;
    if ((groups && !d->kernel->execute[s->layout](s, groups)) || !izc_execute_exact(s, n - groups * 4)) return IZC_CORRUPT;
    memcpy(s->out, s->literals, last); s->out += last; return IZC_OK;
}

static izc_error izc_decode_block(izc_decoder* d, const izc_block* b, const uint8_t* payload, size_t after, size_t room) {
    if (b->mode >= IZC_LZ) return izc_decode_lz(d, b, payload, after, room);
    uint8_t* const out = d->lz.out; d->lz.out += b->bytes;
    if (b->mode == IZC_RAW) { memcpy(out, payload, b->bytes); return IZC_OK; }
    if (b->distance > (size_t)(out - d->lz.low)) return IZC_CORRUPT;
    size_t done = izc_min(b->distance, b->bytes); memcpy(out, out - b->distance, done);
    for (size_t k; done < b->bytes; done += k) memcpy(out + done, out, k = izc_min(done, b->bytes - done));
    return IZC_OK;
}

// What a frame starts with, and what follows a restart.
static void izc_forget(izc_decoder* d) {
    d->lz.rep0 = d->lz.rep1 = IZC_CODES; d->booked = false;
}
static void izc_start(izc_decoder* d, uint8_t* out) {
    memset(&d->lz, 0, sizeof d->lz); d->lz.out = out; d->lz.low = out; d->lz.window = ~((1u << izc_min(d->frame.window, IZC_MAX_WINDOW)) - 1) & IZC_CODES; d->check = 0; izc_forget(d);
}
static bool izc_overlap(const void* a, size_t n, const void* b, size_t m) { return n && m && (uintptr_t)a < (uintptr_t)b + m && (uintptr_t)b < (uintptr_t)a + n; }

static izc_error izc_read_check(izc_decoder* d, izc_input* in) { const uint8_t* p = izc_take(in, 4); return !p ? IZC_TRUNCATED : izc_load32(p) == d->check >> 32 ? IZC_OK : IZC_CHECKSUM; }

// ---------------------------------------------------------------- Streams

static void izc_free_history(izc_decoder* d) {
#if defined(MFD_CLOEXEC)
    if (d->mirror) munmap(d->history.data, d->history.size), d->history.data = NULL;
#endif
    free(d->history.data); d->history.data = NULL; d->history.size = d->mirror = d->primed = 0;
}
// History precedes every block, and room for the largest follows. Past the limit it moves: `reach` bytes of it to the front, or, where two
// adjacent views of the same pages can be had, only the pointer.
static bool izc_make_history(izc_decoder* d) {
    const size_t reach = ((size_t)1 << d->frame.window) + 32, block = izc_largest(d->frame.window), room = block + 64, before = d->frame.dictionary ? izc_min(d->dictionary->size, reach) : 0; const uint64_t bytes = d->frame.size == IZC_UNKNOWN ? IZC_UNKNOWN : d->frame.size + before; d->reach = reach; d->limit = reach + izc_max(reach, block);
#if defined(MFD_CLOEXEC)
    if (bytes > d->limit) {
        const size_t grain = reach >> 21 ? (size_t)1 << 21 : (size_t)1 << 16, n = (reach + room + grain - 1) / grain * grain;  // Whole pages, huge ones if they are few.
        if (n > d->mirror) {
            const int fd = memfd_create("izc", MFD_CLOEXEC); void* map = fd < 0 || ftruncate(fd, (off_t)n) ? MAP_FAILED : mmap(NULL, 2 * n, PROT_NONE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0); bool ok = map != MAP_FAILED;
            for (size_t i = 0; i < 2 && ok; ++i) ok = mmap((uint8_t*)map + i * n, n, PROT_READ | PROT_WRITE, MAP_SHARED | MAP_FIXED, fd, 0) != MAP_FAILED;
            if (fd >= 0) close(fd);
            if (ok) { if (reach >> 21) madvise(map, 2 * n, MADV_HUGEPAGE); izc_free_history(d); d->history.data = (uint8_t*)map; d->history.size = 2 * n; d->mirror = n; }
            else if (map != MAP_FAILED) munmap(map, 2 * n);
        }
        if (n <= d->mirror) { d->limit = reach + d->mirror; return true; }
    }
#endif
    if (d->limit > bytes) d->limit = (size_t)bytes;
    if (d->mirror) { if (d->limit + room <= d->mirror) return true; izc_free_history(d); }
    if (d->history.size < d->limit + room) d->primed = 0;
    return izc_reserve(&d->history, d->limit + room);
}

static void izc_restart(izc_decoder* d) { d->stage = IZC_AT_FRAME; d->header_size = 0; d->pended = 0; }
static izc_error izc_parse(izc_decoder* d, izc_input* in) { return d->stage == IZC_AT_FRAME ? izc_read_frame(in, &d->frame) : d->stage == IZC_AT_BLOCK ? izc_read_block(in, d->left, d->frame.window, &d->block) : izc_read_check(d, in); }
// Reads a header from the input, or from its pieces, which are collected until they suffice.
static izc_error izc_parse_pieces(izc_decoder* d, izc_input* src) {
    if (!d->header_size) {
        const izc_input start = *src; const izc_error error = izc_parse(d, src); if (error != IZC_TRUNCATED) return error;
        d->header_size = (uint32_t)izc_left(&start); memcpy(d->header, start.p, d->header_size); src->p = src->end; return error;
    }
    while (src->p < src->end) {
        d->header[d->header_size++] = *src->p++; izc_input in = {d->header, d->header + d->header_size}; const izc_error error = izc_parse(d, &in);
        if (error != IZC_TRUNCATED) { d->header_size = 0; return error; }
    }
    return IZC_TRUNCATED;
}
static izc_error izc_push(izc_decoder* d, izc_input* src, izc_step* step) {
    if (d->stage == IZC_FAILED || izc_overlap(src->p, izc_left(src), d->history.data, d->history.size)) return IZC_MISUSE;
    while (d->stage < IZC_IN_PAYLOAD) {
        const izc_error error = izc_left(src) ? izc_parse_pieces(d, src) : IZC_TRUNCATED; if (error) return error == IZC_TRUNCATED ? IZC_OK : error;
        if (d->stage == IZC_AT_CHECK) d->stage = IZC_DONE;
        else if (d->stage == IZC_AT_BLOCK && !d->block.bytes && d->block.mode) izc_forget(d);
        else if (d->stage == IZC_AT_BLOCK) d->stage = d->block.bytes ? IZC_IN_PAYLOAD : d->frame.checksum ? IZC_AT_CHECK : IZC_DONE;
        else if (!d->frame.window) d->left = d->frame.skip, d->stage = IZC_IN_SKIPPED;
        else {
            const izc_dictionary* const known = d->frame.dictionary ? d->dictionary : NULL; if (d->frame.dictionary && (!known || known->id != d->frame.dictionary)) return IZC_DICTIONARY;
            if (d->frame.window > d->widest || !izc_make_history(d)) return IZC_MEMORY;
            // One frame after another finds the dictionary still there.
            const size_t before = known ? izc_min(known->size, d->reach) : 0; if (before && before != d->primed) memcpy(d->history.data, known->content + known->size - before, before);
            d->primed = before; izc_start(d, d->history.data + before); d->left = d->frame.size; d->stage = d->left ? IZC_AT_BLOCK : d->frame.checksum ? IZC_AT_CHECK : IZC_DONE;
        }
    }
    if (d->stage == IZC_IN_SKIPPED) { const size_t n = izc_min(d->left, izc_left(src)); src->p += n; d->left -= n; if (!d->left) d->stage = IZC_DONE; return IZC_OK; }
    if (d->stage == IZC_DONE) return IZC_OK;
    const uint8_t* payload = src->p; const uint32_t need = d->block.payload, bytes = d->block.bytes; size_t after = 0;
    if (!d->pended && izc_left(src) >= need) src->p += need, after = izc_left(src);
    else {
        if (!d->pended && !izc_reserve(&d->pending, need)) return IZC_MEMORY;
        const size_t n = izc_min(izc_left(src), need - d->pended); if (n) memcpy(d->pending.data + d->pended, payload, n); src->p += n; d->pended += n; if (d->pended < need) return IZC_OK;
        payload = d->pending.data; d->pended = 0;
    }
    uint8_t* const base = d->history.data; if ((size_t)(d->lz.out - base) >= d->limit) { d->primed = 0; if (d->mirror) d->lz.out -= d->mirror; else memcpy(base, d->lz.out - d->reach, d->reach), d->lz.out = base + d->reach; }
    uint8_t* const out = d->lz.out; d->lz.low = out - izc_min((size_t)(out - base), d->reach);
    IZC_TRY(izc_decode_block(d, &d->block, payload, after, bytes + 64)); if (d->frame.checksum) d->check = izc_check(d->check, out, bytes, d->kernel->cpu);
    if (d->mirror && (size_t)(d->lz.out - base) + 64 > d->mirror) d->primed = 0;  // The second view's pages are those of the first.
    if (d->frame.size != IZC_UNKNOWN) d->left -= bytes;
    d->stage = d->left ? IZC_AT_BLOCK : d->frame.checksum ? IZC_AT_CHECK : IZC_DONE; step->output = out; step->size = bytes; return IZC_OK;
}

static izc_error izc_decode_frame(izc_decoder* d, uint8_t* dst, size_t capacity, izc_input* in, size_t* written) {
    izc_info* const f = &d->frame; const izc_input frame = *in; izc_restart(d); if (izc_overlap(dst, capacity, in->p, izc_left(in))) return IZC_MISUSE;
    IZC_TRY(izc_read_frame(in, f)); if (f->skip && !izc_take(in, f->skip)) return IZC_TRUNCATED;
    const bool sized = f->size != IZC_UNKNOWN; if (sized && f->size > capacity) return IZC_CAPACITY;
    if (f->dictionary) {
        // Matches need the dictionary right before the output.
        *in = frame;
        for (size_t n = 0;; *written = n) {
            const izc_step step = izc_decoder_push(d, in->p, izc_left(in)); IZC_TRY(step.error); in->p += step.read; if (step.size > capacity - n) return IZC_CAPACITY;
            if (step.size) memcpy(dst + n, step.output, step.size), n += step.size; else if (!step.done) return IZC_TRUNCATED;
            if (step.done) { *written = n; return IZC_OK; }
        }
    }
    izc_start(d, dst);
    for (uint8_t* const end = dst + (sized ? (size_t)f->size : capacity); !sized || d->lz.out < end;) {
        uint8_t* const out = d->lz.out; const size_t room = (size_t)(end - out); izc_block b; IZC_TRY(izc_read_block(in, sized ? room : IZC_UNKNOWN, f->window, &b)); if (!b.bytes && !b.mode) break;
        if (!b.bytes) { izc_forget(d); continue; }
        if (b.bytes > room) return IZC_CAPACITY;
        const uint8_t* payload = izc_take(in, b.payload); if (!payload) return IZC_TRUNCATED;
        IZC_TRY(izc_decode_block(d, &b, payload, izc_left(in), room)); if (f->checksum) d->check = izc_check(d->check, out, b.bytes, d->kernel->cpu);
    }
    if (f->checksum) IZC_TRY(izc_read_check(d, in));
    *written = (size_t)(d->lz.out - dst); return IZC_OK;
}

// ---------------------------------------------------------------- Encoder: Huffman coding

// GCC leaves much of the encoder scalar at -O2. Multiplications and additions stay apart, so that all processors get the same output.
#if defined(__clang__)
#pragma STDC FP_CONTRACT OFF
#elif defined(__OPTIMIZE__) && defined(__GNUC__)
#pragma GCC push_options
#pragma GCC optimize("O3", "fp-contract=off")
#endif

IZC_INLINE uint8_t* izc_put_varint(uint8_t* p, uint64_t x) { for (; x > 127; x >>= 7) *p++ = (uint8_t)(x | 128); *p++ = (uint8_t)x; return p; }

static uint64_t izc_length_cost(const uint8_t* lengths, const uint64_t* count) { uint64_t cost = 0; for (uint32_t s = 0; s < 256; ++s) cost += count[s] * lengths[s]; return cost; }

// Huffman's algorithm fixes how many codes have each length; where some are longer than `bits`, pairs of them make room for each other below
// the longest code that is short enough. That gives up some 0.01% against package-merge, which takes several times as long.
typedef struct { uint64_t weight[257]; uint32_t inner[65], n; uint8_t symbol[256]; } izc_tree;  // Weights ascend; inner nodes by depth.
static void izc_tree_lengths(const izc_tree* t, uint32_t bits, uint8_t lengths[256]) {
    uint32_t count[65] = {0}, slots = 0, i = 0; for (uint32_t d = 1; d < 65; ++d) count[izc_min(d, bits)] += 2 * t->inner[d - 1] - t->inner[d];
    for (uint32_t b = 1; b <= bits; ++b) slots += count[b] << (bits - b);
    // Lengthen the code that costs least per slot it frees until all fit, then give what is left over to those that gain most.
    for (int32_t excess = (int32_t)slots - (1 << bits); excess;) {
        const bool over = excess > 0; const uint32_t size = (uint32_t)(over ? excess : -excess); double best = over ? 1e300 : -1; uint32_t from = 0;
        for (uint32_t b = bits, end = 0; b; --b) {
            const uint32_t begin = end, moved = 1u << (bits - b) >> (int)over; end += count[b]; if (!count[b] || !moved || (!over && moved > size)) continue;
            const double value = (double)t->weight[over ? begin : end - 1] / (double)izc_min(moved, size); if (over ? value < best : value > best) best = value, from = b;
        }
        --count[from]; ++count[over ? from + 1 : from - 1]; excess += over ? -(int32_t)(1u << (bits - from) >> 1) : (int32_t)(1u << (bits - from));
    }
    memset(lengths, 0, 256); for (uint32_t b = bits; b; --b) for (uint32_t k = count[b]; k--;) lengths[t->symbol[i++]] = (uint8_t)b;
}
// Two symbols or more.
static void izc_make_tree(izc_tree* t, const uint64_t* count) {
    uint64_t node[257], all = 0, *const leaf = t->weight; uint32_t n = 0, r = 0; uint16_t parent[257]; uint8_t depth[256];
    for (uint32_t s = 0; s < 256; ++s) { leaf[n] = count[s] << 8 | s; n += count[s] != 0; all |= count[s]; }
    // Radix sort: comparing random counts would mispredict half the time.
    for (uint32_t shift = 8; all; all >>= 8, shift += 8) {
        uint32_t start[257] = {0}; for (uint32_t i = 0; i < n; ++i) ++start[(uint8_t)(leaf[i] >> shift) + 1];
        for (uint32_t b = 1; b < 256; ++b) start[b] += start[b - 1];
        for (uint32_t i = 0; i < n; ++i) node[start[(uint8_t)(leaf[i] >> shift)]++] = leaf[i];
        memcpy(leaf, node, n * sizeof *leaf);
    }
    for (uint32_t i = 0; i < n; ++i) t->symbol[i] = (uint8_t)leaf[i], leaf[i] >>= 8, node[i] = UINT64_MAX;
    // Join the two lightest of the remaining leaves and nodes, both of which come in order of weight.
    leaf[n] = UINT64_MAX - 1; const uint64_t* l = leaf;
    for (uint32_t i = 0; i + 1 < n; ++i) {
        uint64_t sum = 0; for (uint32_t k = 0; k < 2; ++k) { const uint64_t x = *l, y = node[r]; const bool first = x <= y; sum += first ? x : y; parent[r] = (uint16_t)i; l += first; r += !first; }
        node[i] = sum;
    }
    memset(t->inner, 0, sizeof t->inner); t->inner[0] = 1; if (n < 2) return; // Never.
    depth[n - 2] = 0; for (uint32_t i = n - 2; i--;) ++t->inner[depth[i] = (uint8_t)(depth[parent[i]] + 1)];
    t->n = n;
}

// Returns how many nibbles describe the lengths.
static uint32_t izc_length_nibbles(const uint8_t* lengths, uint8_t nibble[256]) {
    uint32_t n = 0;
    for (uint32_t s = 0; s < 256;) {
        const uint8_t l = lengths[s]; uint32_t run = 1; while (s + run < 256 && lengths[s + run] == l) ++run;
        if (!l && run >= 19) { nibble[n++] = 13; nibble[n++] = (run - 19) & 15; nibble[n++] = (uint8_t)((run - 19) >> 4); s += run; continue; }
        if (!l && run >= 3) { nibble[n++] = 12; nibble[n++] = (uint8_t)(run - 3); s += run; continue; }
        nibble[n++] = l; ++s;
        if (run >= 5) { run = (uint32_t)izc_min(run - 1, 19); nibble[n++] = 14; nibble[n++] = (uint8_t)(run - 4); s += run; }
    }
    return n;
}

// How a unit is coded: zeros for raw. `bytes` includes the table, not the unit head.
typedef struct { uint8_t lengths[256], only; uint32_t used, bytes; uint64_t bits; const izc_symbol* symbols; } izc_code;
static void izc_plan_code(izc_code* c, const uint32_t* count) {
    uint64_t wide[256]; memset(c, 0, sizeof *c); for (uint32_t s = 0; s < 256; ++s) { wide[s] = count[s]; if (count[s]) ++c->used, c->only = (uint8_t)s; }
    if (c->used < 2) { c->bytes = c->used; return; }
    izc_tree tree; uint8_t nine[256], nibble[256]; izc_make_tree(&tree, wide); izc_tree_lengths(&tree, IZC_BITS, c->lengths); c->bits = izc_length_cost(c->lengths, wide);
    // A nine-bit table decodes a sixth symbol per refill; accept it within one percent.
    if (tree.inner[9]) { izc_tree_lengths(&tree, 9, nine); const uint64_t other = izc_length_cost(nine, wide); if (other * 100 <= c->bits * 101) memcpy(c->lengths, nine, 256), c->bits = other; }
    c->bytes = (uint32_t)(c->bits / 8) + (izc_length_nibbles(c->lengths, nibble) + 1) / 2 + 1;
}

static void izc_make_symbols(izc_symbol* code, const uint8_t* lengths) {
    uint32_t next[IZC_BITS + 2] = {0}, first = 0; for (uint32_t s = 0; s < 256; ++s) ++next[lengths[s] + 1];
    next[1] = 0; for (uint32_t b = 1, count; b <= IZC_BITS; ++b) count = next[b], first = (first + count) << 1, next[b] = first;
    for (uint32_t s = 0; s < 256; ++s) { const uint32_t l = lengths[s]; code[s].length = (uint16_t)l; code[s].bits = l ? (uint16_t)izc_reverse(next[l]++, l) : 0; }
}

// A block's lanes: where each starts and ends, `room` bytes apart, and up to seven bits that are not there yet.
typedef struct { uint64_t bits[IZC_LANES]; uint32_t held[IZC_LANES]; uint8_t *start, *to[IZC_LANES]; size_t room; } izc_writer;
static bool izc_lanes_fit(const izc_writer* w, uint32_t n) { size_t most = 0; for (uint32_t s = 0; s < IZC_LANES; ++s) most = izc_max(most, (size_t)(w->to[s] - (w->start + s * w->room))); return most + (size_t)n / IZC_LANES * IZC_BITS / 8 + 16 <= w->room; }
static void izc_open_writer(izc_writer* w, uint8_t* start, size_t room) { memset(w, 0, sizeof *w); w->start = start; w->room = room; for (uint32_t s = 0; s < IZC_LANES; ++s) w->to[s] = start + s * room; }
// Appends n bytes as a unit, whose table may be the stream's last one so far. What is not in the lanes goes to out.
static uint8_t* izc_write_unit(uint8_t* out, izc_writer* w, const uint8_t* src, uint32_t n, const izc_code* c, bool again, bool last) {
    const uint64_t count = last ? 0 : (uint64_t)n << 2;
    if (!c->used || n < c->bytes) { out = izc_put_varint(out, count | IZC_UNIT_RAW); memcpy(out, src, n); return out + n; }
    if (c->used == 1) { out = izc_put_varint(out, count | IZC_UNIT_SINGLE); *out++ = c->only; return out; }
    out = izc_put_varint(out, count | (again ? IZC_UNIT_AGAIN : IZC_UNIT_CODED));
    uint8_t nibble[257]; const uint32_t nibbles = again ? 0 : izc_length_nibbles(c->lengths, nibble); nibble[nibbles] = 0; for (uint32_t i = 0; i < nibbles; i += 2) *out++ = (uint8_t)(nibble[i] | nibble[i + 1] << 4);
    izc_symbol made[256]; const izc_symbol* const code = c->symbols ? c->symbols : made; if (!c->symbols) izc_make_symbols(made, c->lengths);
    // Cores with registers to spare write two lanes at a time.
    enum { some = IZC_NEON ? 2 : 1 };
    for (uint32_t s = 0; s < IZC_LANES; s += some) {
        uint64_t bits[some]; uint32_t held[some]; uint8_t* to[some]; size_t i = s; memcpy(bits, w->bits + s, sizeof bits); memcpy(held, w->held + s, sizeof held); memcpy(to, w->to + s, sizeof to);
#define IZC_PUT(k, x) do { const uint8_t izc_x = (x); bits[k] |= (uint64_t)code[izc_x].bits << held[k]; held[k] += code[izc_x].length; } while (0)
#define IZC_SPILL(k) do { izc_store64(to[k], bits[k]); to[k] += held[k] >> 3; bits[k] >>= held[k] & ~7u; held[k] &= 7; } while (0)
        // Five codes occupy at most 55 bits; at most seven bits remain from the previous store.
        for (; i + 4 * IZC_LANES + some - 1 < n; i += 5 * IZC_LANES) {
            for (uint32_t k = 0; k < some; ++k) { IZC_PUT(k, src[i + k]); IZC_PUT(k, src[i + 1 * IZC_LANES + k]); IZC_PUT(k, src[i + 2 * IZC_LANES + k]); IZC_PUT(k, src[i + 3 * IZC_LANES + k]); IZC_PUT(k, src[i + 4 * IZC_LANES + k]); }
            for (uint32_t k = 0; k < some; ++k) IZC_SPILL(k);
        }
        for (uint32_t k = 0; k < some; ++k) for (size_t rest = i + k; rest < n; rest += IZC_LANES) { IZC_PUT(k, src[rest]); IZC_SPILL(k); }
#undef IZC_PUT
#undef IZC_SPILL
        memcpy(w->bits + s, bits, sizeof bits); memcpy(w->held + s, held, sizeof held); memcpy(w->to + s, to, sizeof to);
    }
    return out;
}
// Completes the lanes and moves them together, behind their sizes.
static uint8_t* izc_close_writer(izc_writer* w, uint8_t* out) {
    uint32_t size[IZC_LANES], least = UINT32_MAX, most = 0; for (uint32_t s = 0; s < IZC_LANES; ++s) { if (w->held[s]) *w->to[s]++ = (uint8_t)w->bits[s]; size[s] = (uint32_t)(w->to[s] - (w->start + s * w->room)); IZC_ASSERT(size[s] <= w->room); least = (uint32_t)izc_min(least, size[s]); most = size[s] > most ? size[s] : most; }
    const uint32_t bits = izc_width(most - least); uint64_t held = 0; uint32_t n = 0; out = izc_put_varint(out, (uint64_t)least << 5 | bits);
    for (uint32_t s = 0; s < IZC_LANES; ++s) for (held |= (uint64_t)(size[s] - least) << n, n += bits; n >= 8 || (s == IZC_LANES - 1 && n); held >>= 8, n -= (uint32_t)izc_min(n, 8)) *out++ = (uint8_t)held;
    for (uint32_t s = 0; s < IZC_LANES; ++s) memmove(out, w->start + s * w->room, size[s]), out += size[s];
    return out;
}

// ---------------------------------------------------------------- Encoder: blocks

// Where a block's streams end. Matchers hold it in a local: stores through a member could alias its own pointers, and interleaved with a search
// the work fills cycles that otherwise wait for mispredicted branches.
typedef struct {
    uint8_t *tokens[4], *classes, *nears, *fars, *literals; size_t subtracted; uint32_t commands, most, room, longest, held, repeat[2]; bool entropy, extended, tiny;
} izc_cursor;

IZC_INLINE void izc_command(izc_cursor* c, uint32_t count, uint32_t length, uint32_t kind) {
    c->held = (c->held & 0xff) >> 2 | kind << 6; c->classes[c->commands++ >> 2] = (uint8_t)c->held; *c->tokens[c->entropy ? kind : 0]++ = (uint8_t)(count << 5 | length);
}
// What a command without a match takes from a run too long for a token with one.
IZC_INLINE uint32_t izc_link(const izc_cursor* c, uint32_t run) { return c->entropy && run >= IZC_LINK ? IZC_LINK : (uint32_t)izc_min(run, c->extended ? 15 : IZC_LITERALS); }
IZC_INLINE void izc_match(izc_cursor* c, uint32_t count, uint32_t length, uint32_t offset, bool tiny) {
    for (uint32_t n; count > IZC_LITERALS; count -= n) n = izc_link(c, count), izc_command(c, n & 7, 0, IZC_REP0);
    const bool same = offset == c->repeat[0], carries = !same & (offset != c->repeat[1]), close = offset < IZC_NEARER(tiny); const uint32_t code = IZC_BIAS(tiny) - offset;
    izc_store32(c->nears, code); izc_store32(c->fars, code); c->nears += IZC_NEAR_BYTES(tiny) * (carries & close); c->fars += (IZC_NEAR_BYTES(tiny) + 1) * (carries & !close);
    c->repeat[1] = same ? c->repeat[1] : c->repeat[0]; c->repeat[0] = offset; izc_command(c, count, length, carries ? (close ? IZC_NEAR : IZC_FAR) : (same ? IZC_REP0 : IZC_REP1));
}
// Entropy blocks choose at their end between literals and their differences from the last command's source.
IZC_INLINE void izc_copy_literals(izc_cursor* c, const uint8_t* src, uint32_t count) {
    const ptrdiff_t back = (ptrdiff_t)izc_max(c->repeat[0], 16); uint32_t k = 0;
    do {
        uint8_t x[16], y[16]; memcpy(x, src + k, 16); memcpy(c->literals + k, x, 16);
        if (c->entropy) { memcpy(y, src + k - back, 16); for (uint32_t j = 0; j < 16; ++j) x[j] = (uint8_t)(x[j] - y[j]); memcpy(c->literals + c->subtracted + k, x, 16); }
    } while ((k += 16) < count);
    c->literals += count;
}

// Symbols that share a table, and what they cost. Tables are priced above their size, since building one takes as long as coding some ten
// thousand symbols.
typedef struct { uint32_t count[256], bytes; float cost, least, symbols; } izc_part;  // Least: its entropy in bytes.

// Prices in 1/256 bit. By literals before a command: their token field, and what one more adds. By match length: the links after its first
// token.
typedef struct { int32_t token[4][256], literal[256], plane[5][256], another[256], rest[256]; uint8_t field[256]; bool entropy, tiny, subtract; uint32_t coding; int32_t fresh; } izc_prices;
typedef struct { uint64_t kinds[4], tokens[4][256], literals[2][256], planes[5][256]; } izc_counts;  // Planes: low and high bytes of near offsets, then of far ones.
typedef struct { uint32_t length, offset; } izc_found;
typedef struct { uint32_t begin, end, triple; } izc_list;  // Triple: distance of a nearer three-byte match.

enum { IZC_NEAREST_COPY = 22, IZC_SAMPLED = 4096 };
typedef struct { uint32_t at, tag; } izc_far;  // A position and more of its hash.

struct izc_encoder {
    // Decoding time has a price: Huffman coding must save `coding` of the bytes it codes, and an LZ block `storing` of its own, or they are
    // stored. Units start as parts of `grid` bytes. A run of more than `run` literals ends a block. Raw blocks have long tokens when `extended`.
    bool entropy, extended, tiny, full; uint32_t block, grid, run; float coding, storing;
    uint32_t reach, reach_bits, far_bits, known;  // How far copies go back, slots for what is beyond the window, if any, and how much of history is a dictionary's.
    uint32_t cpu, level, window_bits, window, hash_bits, slots, triple_bits, nodes, passes;  // Cpu: 1 with AVX2, 2 with AVX-512. Tree nodes per search, pricing passes.
    izc_cursor at, base; uint32_t saved[2];
    uint8_t *out, *limit, *coded; izc_writer writer; size_t lane_room;
    // Matchers know input by 32-bit positions behind `source`. `start` is the first byte of history, `begin` that of the current block, `end` is
    // behind all input and `last` behind all that can be read.
    const uint8_t *source, *start, *begin, *end, *last; uint32_t position; bool fresh, stale;  // Fresh: there are no statistics yet. Stale: prices do not follow them.
    size_t stored;  // Input before the block that awaits raw blocks.
    izc_codebook books[2 * IZC_STREAMS];  // By stream, and as they were before the current block.
    izc_part* tally;  // For training: all symbols by stream.
    size_t table_size, recent_size;
    // Tables that know the dictionary and nothing else, whose they are, and how much came after it since.
    izc_buffer kept; uint64_t primed; size_t primed_size, used; const izc_dictionary* dictionary; izc_dictionary* common;
    bool checksum, active, headed, padded; uint64_t check, factor, left;  // Check goes with what `factor` makes of the check before. Active: in the middle of a stream, of which `left` bytes are to come. Headed: its header is in the output.
    izc_buffer streams, payload, parts, table, links, recent, far_, copies, parse, matches, history, output;
    // Threads, the bytes of a job, those it knows from before, or no job at all; and an encoder for each thread. Running: not the frame's first.
    uint32_t threads, job, overlap; bool running; izc_encoder** crew; izc_buffer done; izc_options options;
    // Per position of a segment, for the optimal parser. A step is the length of a match above its offset, or a literal and the repeat it leaves.
    int32_t* cost; uint32_t *far_step, *second, *step, *path; izc_list* lists; uint32_t path_size; izc_prices prices; izc_counts seen;
};

static void izc_emit(izc_encoder* e, const uint8_t* p, size_t n) { if ((size_t)(e->limit - e->out) < n) e->full = true; else if (n) memcpy(e->out, p, n), e->out += n; }

// Exponent plus a cubic in the mantissa: within 0.001 bit, and it vectorizes.
IZC_INLINE float izc_log2(float x) {
    uint32_t i; float m; memcpy(&i, &x, 4); const float exponent = (float)((int32_t)(i >> 23) - 127); i = (i & 0x7fffff) | 0x3f800000; memcpy(&m, &i, 4);
    return exponent + (m - 1) * (1 + (m - 2) * (-0.577251f + 0.156386f * m));
}
IZC_INLINE void izc_price_any(izc_part* p, float coding) {
    float bits[16] = {0}, used[16] = {0}, sum = 0, symbols = 0; const float bytes = (float)p->bytes, total = izc_log2(bytes);
    for (uint32_t s = 0; s < 256; s += 16) for (uint32_t k = 0; k < 16; ++k) { const float c = (float)p->count[s + k]; bits[k] += c * (total - izc_log2(c + 1e-9f)); used[k] += c > 0 ? 1.f : 0.f; }
    for (uint32_t k = 0; k < 16; ++k) sum += bits[k], symbols += used[k];
    const float coded = sum / 8 + coding * bytes, tabled = coded + 240 + symbols * .6f; p->least = sum / 8; p->symbols = symbols; p->cost = bytes < tabled ? bytes : tabled;
}
#if IZC_X86
IZC_FLATTEN IZC_WITH_AVX2 static void izc_price_avx2(izc_part* p, float coding) { izc_price_any(p, coding); }
IZC_FLATTEN IZC_WITH_AVX512 static void izc_price_avx512(izc_part* p, float coding) { izc_price_any(p, coding); }
#endif
static void izc_price_part(const izc_encoder* e, izc_part* p) {
#if IZC_X86
    if (e->cpu) { (e->cpu == 2 ? izc_price_avx512 : izc_price_avx2)(p, e->coding); return; }
#endif
    izc_price_any(p, e->coding);
}
static void izc_count(izc_part* part, const uint8_t* p, uint32_t n) {
    const uint8_t* const e = p + n; uint32_t more[3][256] = {{0}};
    for (; e - p >= 8; p += 8) { uint64_t x = izc_load64(p); for (uint32_t k = 0; k < 2; ++k, x >>= 32) ++part->count[(uint8_t)x], ++more[0][(uint8_t)(x >> 8)], ++more[1][(uint8_t)(x >> 16)], ++more[2][(uint8_t)(x >> 24)]; }
    for (; p < e; ++p) ++part->count[*p];
    for (uint32_t s = 0; s < 256; ++s) part->count[s] += more[0][s] + more[1][s] + more[2][s];
    part->bytes += n;
}
static void izc_join(const izc_encoder* e, izc_part* a, const izc_part* b) { for (uint32_t s = 0; s < 256; ++s) a->count[s] += b->count[s]; a->bytes += b->bytes; izc_price_part(e, a); }

// Partitions a stream greedily: starts from a grid and merges neighbours while one table is cheaper than two.
static void izc_units(izc_encoder* e, uint32_t stream, const uint8_t* src, uint32_t n) {
    izc_codebook* const book = e->books + stream;
    izc_part* const parts = (izc_part*)e->parts.data; uint16_t order[IZC_PARTS]; float gain[IZC_PARTS]; uint32_t m = 0; if (!n) return;
    IZC_ASSERT((n - 1) / e->grid < IZC_PARTS && (n - 1) / e->grid < e->parts.size / sizeof *parts);
    for (uint32_t i = 0; i < n; i += e->grid, ++m) { memset(parts + m, 0, sizeof *parts); izc_count(parts + m, src + i, (uint32_t)izc_min(n - i, e->grid)); izc_price_part(e, parts + m); order[m] = (uint16_t)m; }
#define IZC_GAIN(i) do { izc_part both = parts[order[i]]; const izc_part* right = parts + order[(i) + 1]; izc_join(e, &both, right); gain[i] = parts[order[i]].cost + right->cost - both.cost; } while (0)
    for (uint32_t i = 0; i + 1 < m; ++i) IZC_GAIN(i);
    while (m > 1) {
        uint32_t at = 0; for (uint32_t i = 1; i + 1 < m; ++i) if (gain[i] >= gain[at]) at = i;
        if (gain[at] < 0) break;
        izc_join(e, parts + order[at], parts + order[at + 1]); --m; memmove(order + at + 1, order + at + 2, (m - at - 1) * sizeof *order); memmove(gain + at, gain + at + 1, (m - at) * sizeof *gain);
        if (at) IZC_GAIN(at - 1);
        if (at + 1 < m) IZC_GAIN(at);
    }
#undef IZC_GAIN
    for (uint32_t i = 0; i < m; ++i) {
        const izc_part* p = parts + order[i]; izc_code code; memset(&code, 0, sizeof code); const float bytes = (float)p->bytes;
        // Starting a unit takes time as well, above all if its table has to be made. Bytes are the price.
        const float fresh = 24, ready = book->table ? 8 : fresh, least = p->least + p->symbols * .4f + fresh;
        uint32_t bits = 0, missing = 0; for (uint32_t s = 0; s < 256; ++s) { const uint32_t length = book->lengths[s]; bits += p->count[s] * length; missing |= length ? 0 : p->count[s]; }
        const uint32_t old = bits / 8 + 1; bool again = book->longest && p->symbols > 1 && !missing;
        // Plan a new code only where it might be better than the last one and than none.
        if (p->symbols < 2 || (least + e->coding * bytes < bytes && !(again && (float)old + ready <= least))) izc_plan_code(&code, p->count);
        again = again && (!code.used || (float)old + ready <= (float)code.bytes + fresh);
        if (again) memcpy(code.lengths, book->lengths, 256), code.used = 2, code.bytes = old, code.symbols = book->symbols;
        if ((float)code.bytes + (code.used < 2 ? 0 : again ? ready : fresh) + e->coding * bytes > bytes || (code.used > 1 && !izc_lanes_fit(&e->writer, p->bytes))) code.used = 0;
        if (code.used > 1 && !again) { memcpy(book->lengths, code.lengths, 256); book->longest = 1; book->table = NULL; book->symbols = NULL; }
        e->coded = izc_write_unit(e->coded, &e->writer, src, p->bytes, &code, again, i + 1 == m); src += p->bytes; IZC_ASSERT(e->coded <= e->writer.start);
    }
}
static void izc_planes(izc_encoder* e, uint32_t stream, const uint8_t* src, uint32_t bytes, uint32_t width) {
    const uint32_t n = bytes / width; uint8_t* const plane = e->streams.data;
    for (uint32_t k = 0; k < width; ++k) { for (uint32_t i = 0; i < n; ++i) plane[i] = src[i * width + k]; izc_units(e, stream + k, plane, n); }
}

static void izc_note(izc_encoder* e, const uint8_t* p, size_t n) { if (e->checksum) e->check = izc_check(e->check, p, n, e->cpu), e->factor *= IZC_P1; }
static void izc_store(izc_encoder* e) {
    for (const uint8_t* p = e->begin - e->stored; e->stored;) { uint8_t head[10]; const size_t n = izc_min(e->stored, izc_largest(e->reach_bits)); izc_emit(e, head, (size_t)(izc_put_varint(head, n << 2 | IZC_RAW) - head)); izc_emit(e, p, n); izc_note(e, p, n); p += n; e->stored -= n; }
}
static void izc_block_header(izc_encoder* e, uint32_t mode, uint32_t bytes, uint32_t x, uint32_t y) {
    uint8_t head[30], *p = izc_put_varint(izc_put_varint(head, (uint64_t)bytes << 2 | mode), x); if (mode >= IZC_LZ) p = izc_put_varint(p, y);
    izc_store(e); izc_emit(e, head, (size_t)(p - head)); izc_note(e, e->begin, bytes);
}
static void izc_repeat(izc_encoder* e, uint32_t length, uint32_t offset) { for (uint32_t n; length; length -= n) n = (uint32_t)izc_min(length, izc_largest(e->reach_bits)), izc_block_header(e, IZC_REPEAT, n, offset, 0), e->begin += n; }
// Whether the streams have room for all commands and literals that may still come.
static bool izc_sound(const izc_encoder* e, const izc_cursor* c) {
    const izc_cursor* const b = &e->base; const size_t most = (size_t)c->most + IZC_STEP, left = most - c->commands, room = (size_t)c->room + 16; if (c->commands > most) return false;
    for (uint32_t k = 0; k < (c->entropy ? 4 : 1); ++k) if ((size_t)((c->entropy && k < 3 ? b->tokens[k + 1] : b->classes) - c->tokens[k]) < left) return false;
    return (size_t)(b->nears - b->classes) > most / 4 && (size_t)(b->fars - c->nears) >= 2 * left + 4 && (size_t)(b->literals - c->fars) >= 3 * left + 4
        && (!c->entropy || (size_t)(b->literals + b->subtracted - c->literals) >= room) && (size_t)(e->streams.data + e->streams.size - c->literals) >= c->subtracted + room;
}
static void izc_clear(izc_encoder* e) { e->begin += e->base.room - e->at.room; memcpy(e->saved, e->at.repeat, sizeof e->saved); e->at = e->base; memcpy(e->at.repeat, e->saved, sizeof e->saved); }

static void izc_flush(izc_encoder* e) {
    izc_cursor *const c = &e->at, *const b = &e->base; const uint32_t bytes = b->room - c->room, part = c->commands & 3; if (!bytes) return;
    IZC_ASSERT(izc_sound(e, c));
    if (part) c->classes[c->commands >> 2] = (uint8_t)((c->held & 0xff) >> 2 * (4 - part));
    const uint32_t classes = (uint32_t)izc_class_bytes(c->commands), nears = (uint32_t)(c->nears - b->nears), fars = (uint32_t)(c->fars - b->fars), plain = (uint32_t)(c->literals - b->literals);
    uint32_t size = classes + nears + fars + plain + c->commands; bool subtract = false; uint8_t* lanes = NULL;
    if (c->entropy) {
        if (e->tally) {
            izc_count(e->tally, b->classes, classes); for (uint32_t k = 0; k < 4; ++k) izc_count(e->tally + 1 + k, b->tokens[k], (uint32_t)(c->tokens[k] - b->tokens[k]));
            izc_count(e->tally + 5, b->literals, plain); izc_count(e->tally + 11, b->literals + b->subtracted, plain);
            for (uint32_t i = 0; i < fars; ++i) ++e->tally[6 + i % 3].count[b->fars[i]];
            for (uint32_t i = 0; i < nears; ++i) ++e->tally[9 + i % 2].count[b->nears[i]];
        }
        e->coded = e->payload.data; izc_open_writer(&e->writer, e->payload.data + e->payload.size - IZC_LANES * e->lane_room, e->lane_room); memcpy(e->books + IZC_STREAMS, e->books, IZC_STREAMS * sizeof *e->books); izc_units(e, 0, b->classes, classes); for (uint32_t k = 0; k < 4; ++k) izc_units(e, 1 + k, b->tokens[k], (uint32_t)(c->tokens[k] - b->tokens[k]));
        // An eighth of the literals shows whether differences are cheaper.
        izc_part sample[2]; memset(sample, 0, sizeof sample); for (uint32_t k = 0; k < 2; ++k) { for (uint32_t i = 0; i < plain; i += 4096) izc_count(sample + k, b->literals + k * b->subtracted + i, (uint32_t)izc_min(plain - i, 512)); izc_price_part(e, sample + k); }
        subtract = sample[1].cost < sample[0].cost; izc_units(e, subtract ? 11 : 5, b->literals + (subtract ? b->subtracted : 0), plain);
        izc_planes(e, 6, b->fars, fars, 1 + IZC_NEAR_BYTES(c->tiny)); izc_planes(e, 9, b->nears, nears, IZC_NEAR_BYTES(c->tiny)); lanes = e->coded; e->coded = izc_close_writer(&e->writer, lanes); size = (uint32_t)(e->coded - e->payload.data);
    }
    // An LZ block that saves too little is stored, and its commands never happened.
    if ((!c->commands && !c->entropy) || (float)(size + 16) + e->storing * (float)bytes >= (float)bytes) { e->stored += bytes; memcpy(c->repeat, e->saved, sizeof e->saved); if (c->entropy) memcpy(e->books, e->books + IZC_STREAMS, IZC_STREAMS * sizeof *e->books); izc_clear(e); return; }
    izc_block_header(e, c->entropy ? IZC_ENTROPY : IZC_LZ, bytes, size, 2 * c->commands + (c->entropy ? subtract : c->extended));
    if (c->entropy) izc_emit(e, lanes, (size_t)(e->coded - lanes)), izc_emit(e, e->payload.data, (size_t)(lanes - e->payload.data));
    else { izc_emit(e, b->classes, classes); izc_emit(e, b->fars, fars); izc_emit(e, b->nears, nears); izc_emit(e, b->literals, plain); izc_emit(e, b->tokens[0], c->commands); }
    izc_clear(e);
}

// Literals of a command, or those that end a block and stay as they are.
static void izc_append(izc_encoder* e, const uint8_t* src, uint32_t n, bool command) {
    izc_cursor* const c = &e->at; const uint32_t back = (uint32_t)izc_max(c->repeat[0], 16); if (command && (size_t)(src - e->start) >= back && (size_t)(e->last - src) >= (size_t)n + 16) { izc_copy_literals(c, src, n); return; }
    if (n) memcpy(c->literals, src, n);
    if (n && c->entropy) memcpy(c->literals + c->subtracted, src, n);
    if (command && c->entropy) for (uint32_t k = 0; k < n; ++k) if ((size_t)(src + k - e->start) >= back) c->literals[c->subtracted + k] = (uint8_t)(src[k] - *(src + k - back));
    c->literals += n;
}
// Ends the current block with n further literals, in as many blocks as they need.
static void izc_finish(izc_encoder* e, const uint8_t* literals, size_t n) {
    do { const uint32_t k = (uint32_t)izc_min(n, e->at.room); izc_append(e, literals, k, false); e->at.room -= k; literals += k; n -= k; izc_flush(e); } while (n);
}

// Long sequences, those that cross into another block, and those at the end of the input. By value: a cursor whose address escapes leaves its
// registers.
IZC_NOINLINE izc_cursor izc_split(izc_encoder* e, izc_cursor from, const uint8_t* literals, uint32_t count, uint32_t length, uint32_t offset) {
    izc_cursor* const c = &e->at; const bool young = (size_t)(literals - e->start) + count + length < 16; *c = from; c->longest = e->base.longest; if (c->commands > c->most) izc_flush(e);
    // Literals that end a block need no commands; a long run is worth a block of its own.
    if (count > e->run) { izc_finish(e, literals, count); literals += count; count = 0; }
    if (length > (c->entropy ? 32768u : 512u)) { if (count) izc_finish(e, literals, count); else izc_flush(e); izc_repeat(e, length, offset); return *c; }
    while (count + length) {
        // Flushing may drop a block's commands, and with them its repeats: izc_match classifies afterwards.
        const uint32_t rest = c->room; if (count >= rest) { izc_finish(e, literals, rest); literals += rest; count -= rest; continue; }
        const uint32_t part = (uint32_t)izc_min((length - 1) % IZC_MATCH + 1, rest - count); c->room -= count + part;
        izc_append(e, literals, count, true); literals += count; izc_match(c, count, part, offset, c->tiny); count = 0; length -= part;
    }
    if (young) c->longest = 0;  // Differences still have nothing to refer to.
    return *c;
}
// Reads up to 16 bytes past the literals, all within the input if as many follow the start of the match.
IZC_INLINE void izc_sequence(izc_encoder* e, izc_cursor* c, const uint8_t* literals, uint32_t count, uint32_t length, uint32_t offset, bool tiny) {
    const uint32_t total = count + length; if (!IZC_LIKELY(total <= c->room && total <= c->longest && c->commands <= c->most)) { *c = izc_split(e, *c, literals, count, length, offset); return; }
    c->room -= total; izc_copy_literals(c, literals, count);
    // The remainder comes first: its cost hardly depends on where it is, and the links that follow are then all alike.
    const uint32_t links = (length - 1) / IZC_MATCH; izc_match(c, count, length - links * IZC_MATCH, offset, tiny);
    for (uint32_t k = 0; k < links; ++k) izc_command(c, 0, IZC_MATCH, IZC_REP0);
}

// ---------------------------------------------------------------- Encoder: matching

// How many of the first 32 bytes are equal, without branches where there are vectors.
IZC_INLINE uint32_t izc_prefix32(const uint8_t* a, const uint8_t* b) {
#if IZC_X86 && defined(__AVX2__) && defined(__BMI__)
    return _tzcnt_u32(~(uint32_t)_mm256_movemask_epi8(_mm256_cmpeq_epi8(_mm256_loadu_si256((const __m256i*)a), _mm256_loadu_si256((const __m256i*)b))));
#elif IZC_X86
#define IZC_EQUAL(i) (uint64_t)_mm_movemask_epi8(_mm_cmpeq_epi8(_mm_loadu_si128((const __m128i*)(a + i)), _mm_loadu_si128((const __m128i*)(b + i))))
    return izc_trailing_zeros(~(IZC_EQUAL(0) | IZC_EQUAL(16) << 16));
#undef IZC_EQUAL
#elif IZC_NEON
    const uint8x16_t bit = vreinterpretq_u8_u64(vdupq_n_u64(0x8040201008040201)), x = vbicq_u8(bit, vceqq_u8(vld1q_u8(a), vld1q_u8(b))), y = vbicq_u8(bit, vceqq_u8(vld1q_u8(a + 16), vld1q_u8(b + 16)));
    uint8x16_t z = vpaddq_u8(x, y); z = vpaddq_u8(z, z); return izc_trailing_zeros(vgetq_lane_u32(vreinterpretq_u32_u8(vpaddq_u8(z, z)), 0) | (uint64_t)1 << 32);
#else
    for (uint32_t i = 0; i < 32; i += 8) { const uint64_t x = izc_load64(a + i) ^ izc_load64(b + i); if (x) return i + izc_trailing_zeros(x) / 8; }
    return 32;
#endif
}
IZC_NOINLINE uint32_t izc_prefix_from(uint32_t i, const uint8_t* a, const uint8_t* b, uint32_t n) {
    for (; i + 32 <= n; i += 32) { const uint32_t x = izc_prefix32(a + i, b + i); if (x < 32) return i + x; }
    for (; i + 8 <= n; i += 8) { const uint64_t x = izc_load64(a + i) ^ izc_load64(b + i); if (x) return i + izc_trailing_zeros(x) / 8; }
    while (i < n && a[i] == b[i]) ++i;
    return i;
}
IZC_INLINE uint32_t izc_prefix(const uint8_t* a, const uint8_t* b, uint32_t n) {
    if (n < 8) return izc_prefix_from(0, a, b, n);
    const uint64_t x = izc_load64(a) ^ izc_load64(b); return x ? izc_trailing_zeros(x) / 8 : izc_prefix_from(8, a, b, n);
}
// The same for lengths that vary from call to call: only 32 equal bytes or a nearby end cost a branch.
IZC_INLINE uint32_t izc_extension(const uint8_t* a, const uint8_t* b, uint32_t n) {
    if (!IZC_LIKELY(n >= 32)) return izc_prefix(a, b, n);
    const uint32_t x = izc_prefix32(a, b); return x < 32 ? x : izc_prefix_from(32, a, b, n);
}
IZC_INLINE bool izc_in_reach(uint32_t offset, uint32_t least, uint32_t window) { return offset - least <= window - least; }

// Without entropy coding, matches pay for the time that they cost decoders. One of the last few bytes has to wait until these are in the cache,
// and one of long ago may not be there anymore.
enum { IZC_FRESH = 64, IZC_STALE = 1 << 20 };

// A table whose slots hold the latest one, two or four positions whose first bytes hash to them, the newest lowest.
typedef struct { const uint8_t* src; uint32_t *slots, shift, unused, ways; } izc_direct;
typedef struct { uint64_t low, high; } izc_slot;
#define IZC_WAY(s, k) ((uint32_t)(((k) < 2 ? (s).low : (s).high) >> 32 * ((k) % 2)))
IZC_INLINE uint64_t izc_direct_hash(const izc_direct* t, uint64_t key) { return key * (0x9e3779b185ebca87u << t->unused) >> t->shift; }  // A shift of the constant is free.
IZC_INLINE izc_slot izc_direct_get(const izc_direct* t, uint64_t h) {
    izc_slot s = {0, 0}; if (t->ways == 1) s.low = t->slots[h]; else memcpy(&s.low, t->slots + t->ways * h, 8);
    if (t->ways == 4) memcpy(&s.high, t->slots + 4 * h + 2, 8);
    return s;
}
IZC_INLINE void izc_direct_set(const izc_direct* t, uint64_t h, izc_slot s) {
    if (t->ways == 1) t->slots[h] = (uint32_t)s.low; else memcpy(t->slots + t->ways * h, &s.low, 8);
    if (t->ways == 4) memcpy(t->slots + 4 * h + 2, &s.high, 8);
}
IZC_INLINE void izc_direct_push(const izc_direct* t, uint64_t h, izc_slot s, uint32_t p) { const izc_slot next = {s.low << 32 | p, s.high << 32 | s.low >> 32}; izc_direct_set(t, h, next); }
IZC_INLINE void izc_direct_insert(const izc_direct* t, uint32_t p) { const uint64_t h = izc_direct_hash(t, izc_load64(t->src + p)); izc_direct_push(t, h, izc_direct_get(t, h), p); }

// Matchers find sequences for [begin, n) and return where the literals after the last one start. The last position worth a search has `margin`
// readable bytes.
IZC_INLINE uint32_t izc_last(const izc_encoder* e, const uint8_t* src, uint32_t n, uint32_t margin) { return (uint32_t)izc_min(n - 8, (size_t)(e->last - src) - margin); }
//
// Takes the first match, or a longer one at the next `looks` positions. Slots go by the first `prefix` bytes. The stride grows after every
// 2^skip strides' worth of bytes without a match.
IZC_INLINE uint32_t izc_greedy(izc_encoder* e, const uint8_t* src, uint32_t begin, uint32_t n, uint32_t prefix, uint32_t skip, uint32_t looks, uint32_t stride, uint32_t ways, bool tiny) {
    const uint32_t least = IZC_LEAST(tiny);
    const bool picky = prefix < 8 && !tiny && !e->entropy; const uint32_t last = izc_last(e, src, n, 48), window = e->window, unused = 64 - 8 * prefix; uint32_t pos = (uint32_t)izc_max(begin, least), anchor = begin;
    const izc_direct t = {src, (uint32_t*)(void*)izc_aligned(e->table.data), 64 - e->hash_bits, unused, ways}; izc_cursor out = e->at;
#define IZC_EXTEND(p, offset) izc_extension(src + (p), src + (p) - (offset), n - (p))
    while (pos <= last) {
        uint64_t key = izc_load64(src + pos), h = izc_direct_hash(&t, key); izc_slot slot = izc_direct_get(&t, h); uint32_t offset, length, step = stride, limit = (uint32_t)izc_min(last, pos + (stride << skip)); const uint8_t* const repeated = src + 1 - out.repeat[0];
        for (;;) {
            const uint32_t next = pos + step;
            if (!IZC_LIKELY(next <= limit)) {
                if (next > last) { e->at = out; return anchor; }
                step = (uint32_t)izc_min(step + 1, 32); limit = (uint32_t)izc_min(last, next + (stride << skip));
            }
            const uint64_t next_key = izc_load64(src + next), g = izc_direct_hash(&t, next_key); izc_direct_push(&t, h, slot, pos); izc_slot next_slot = izc_direct_get(&t, g);
            // Larger tables miss the cache more, and the candidates' own misses fill the window of instructions that could hide it.
            if (ways > 1) IZC_PREFETCH(t.slots + ways * izc_direct_hash(&t, izc_load64(src + izc_min(next + 8 * step, last))));
            // A repeat costs no offset: four bytes one position ahead beat most table matches.
            if (izc_load32(repeated + pos) == (uint32_t)(key >> 8)) { ++pos; offset = out.repeat[0]; length = IZC_EXTEND(pos, offset); break; }
            bool hit = false; for (uint32_t k = 0; k < ways; ++k) { uint64_t x = izc_load64(src + IZC_WAY(slot, k)); if (ways > 1) IZC_SCALAR(x); hit |= !((x ^ key) << unused); }
            if (hit) {
                offset = pos - IZC_WAY(slot, 0); length = 0;
                // Retain a near equal prefix until its distance permits a 32-byte copy.
                if (!IZC_LIKELY(offset >= least)) izc_direct_set(&t, h, slot), next_slot = izc_direct_get(&t, g);
                else if (IZC_LIKELY(offset <= window)) length = IZC_EXTEND(pos, offset);
                for (uint32_t k = 1; k < ways; ++k) { const uint32_t o = pos - IZC_WAY(slot, k); if (izc_in_reach(o, least, window)) { const uint32_t l = IZC_EXTEND(pos, o); if (l > length) length = l, offset = o; } }
                // Matches that decode slowly have to save more.
                if (length >= prefix + (picky && (offset < IZC_FRESH || offset >= IZC_STALE) ? 4 : 0)) {
                    if (looks && step == 1) {
                        izc_slot rivals = next_slot; uint64_t i = g;
                        for (uint32_t p = next, look = 1;; ++look) {
                            // One compare that ends past the current match rejects most rivals.
                            const uint32_t tail = (uint32_t)izc_min(length, 40) - 2, end = izc_load32(src + p + tail);
                            for (uint32_t k = 0; k < ways; ++k) { const uint32_t q = IZC_WAY(rivals, k); if (izc_load32(src + q + tail) == end && izc_in_reach(p - q, least, window)) { const uint32_t l = IZC_EXTEND(p, p - q); if (l > length + 1) izc_direct_push(&t, i, rivals, p), pos = p, offset = p - q, length = l; } }
                            if (look == looks || p == last) break;
                            i = izc_direct_hash(&t, izc_load64(src + ++p)); rivals = izc_direct_get(&t, i);
                        }
                    }
                    break;
                }
            }
            pos = next; key = next_key; h = g; slot = next_slot;
        }
        // Extend backwards: how far is unpredictable, but rarely eight bytes.
        const uint32_t found = pos; uint32_t back = 8;
        if (IZC_LIKELY(pos >= offset + 8)) { const uint64_t x = izc_load64(src + pos - 8) ^ izc_load64(src + pos - offset - 8); back = (uint32_t)izc_min(x ? izc_leading_zeros(x) / 8 : 8, pos - anchor); pos -= back; length += back; }
        if (!IZC_LIKELY(back != 8)) while (pos > anchor && pos > offset && src[pos - 1] == src[pos - 1 - offset]) --pos, ++length;
        izc_sequence(e, &out, src + anchor, pos - anchor, length, offset, tiny); anchor = pos += length;
        if (pos > last) break;
        izc_direct_insert(&t, pos - 2); izc_direct_insert(&t, found + 2); izc_direct_insert(&t, found + 4);
        // A record with one changed field returns to the offset before last.
        while (pos <= last && izc_load32(src + pos) == izc_load32(src + pos - out.repeat[1])) {
            length = IZC_EXTEND(pos, out.repeat[1]); izc_direct_insert(&t, pos); izc_sequence(e, &out, src + pos, 0, length, out.repeat[1], tiny); anchor = pos += length;
        }
    }
#undef IZC_EXTEND
    e->at = out; return anchor;
}

// Recent positions by five-byte prefix. A row is a cache line of twelve, modulo the greatest window, with a tag for the bytes that follow the
// prefix on top. Of the candidates only the nearest and those that match seven bytes are worth a visit, so most cost no cache miss. Callers
// that alternate a prefix between two neighbouring rows, its sides, remember twice as many. Both the tables and the window are larger than
// the L2 cache, so callers prefetch rows well before they probe or insert.
enum { IZC_ROW = 12, IZC_ROWS_AHEAD = 32 };
typedef struct { uint32_t position[IZC_ROW]; uint8_t tag[IZC_ROW]; uint32_t newest; } izc_row;
// A row, a tag for the same five bytes, and one for the two that follow.
typedef struct { izc_row* row; uint8_t tag, next; } izc_place;
IZC_INLINE izc_place izc_find_row(izc_row* rows, uint32_t bits, const uint8_t* p, uint32_t side) {
    const uint64_t key = izc_load64(p), h = (key << 24) * 0x9e3779b185ebca87u; const izc_place at = {rows + (h >> (64 - bits) ^ side), (uint8_t)(h >> (56 - bits)), (uint8_t)((uint32_t)(key >> 40 & 0xffff) * 0x9e3779b1u >> 24)}; return at;
}
IZC_INLINE void izc_row_store(izc_place at, uint32_t p, uint32_t least) {
    // An equal prefix too close to copy from would only displace a usable one. Distance first: unlike tags it is predictable, and a select
    // would make each store to a row wait for the one before.
    izc_row* const r = at.row; const uint32_t newest = r->newest, to = newest ? newest - 1 : IZC_ROW - 1; if (((p - r->position[newest]) & 0xffffff) < least && r->tag[newest] == at.tag) return;
    r->newest = to; r->position[to] = (p & 0xffffff) | (uint32_t)at.next << 24; r->tag[to] = at.tag;
}
#if IZC_X86
IZC_WITH_AVX512 static inline uint32_t izc_row_find_avx512(izc_place at, uint32_t p, uint32_t found[16]) {
    const __m512i k = _mm512_add_epi32(_mm512_set1_epi32((int)at.row->newest), _mm512_setr_epi32(0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15)), row = _mm512_loadu_si512(at.row);
    const uint32_t first = at.row->newest, tags = (uint32_t)_mm_movemask_epi8(_mm_cmpeq_epi8(_mm512_extracti32x4_epi32(row, 3), _mm_set1_epi8((char)at.tag))) & 0xfff, m = (tags >> first | tags << (IZC_ROW - first)) & 0xfff;
    const __m512i q = _mm512_permutexvar_epi32(_mm512_min_epu32(k, _mm512_sub_epi32(k, _mm512_set1_epi32(IZC_ROW))), row); const uint32_t hits = m & (_mm512_cmpeq_epi32_mask(_mm512_srli_epi32(q, 24), _mm512_set1_epi32(at.next)) | (m & (~m + 1)));
    _mm512_storeu_si512(found, _mm512_maskz_compress_epi32((__mmask16)hits, _mm512_and_si512(_mm512_sub_epi32(_mm512_set1_epi32((int)p), q), _mm512_set1_epi32(0xffffff)))); return (uint32_t)_mm_popcnt_u32(hits);
}
#endif
// Returns how many offsets of candidates it wrote, nearest first. At least four are set, unused ones to zero.
IZC_INLINE uint32_t izc_row_find(izc_place at, uint32_t p, uint32_t found[16], bool avx512) {
#if IZC_X86
    if (avx512) return izc_row_find_avx512(at, p, found);
#else
    (void)avx512;
#endif
    const izc_row* const r = at.row; const uint32_t first = r->newest; uint32_t n = 0; memset(found, 0, 16);
#if IZC_NEON
    // Newest first, with four mask bits for each.
#define IZC_MASK(x) vget_lane_u64(vreinterpret_u64_u8(vshrn_n_u16(vreinterpretq_u16_u8(x), 4)), 0)
    static const uint8_t count[16] = {0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11}; enum { bits = 4 };
    const uint8x16_t k = vaddq_u8(vdupq_n_u8((uint8_t)first), vld1q_u8(count)), from = vminq_u8(k, vsubq_u8(k, vdupq_n_u8(IZC_ROW)));
    uint64_t m = IZC_MASK(vceqq_u8(vqtbl1q_u8(vld1q_u8(r->tag), from), vdupq_n_u8(at.tag))) & 0x111111111111;
    m &= IZC_MASK(vceqq_u8(vqtbl3q_u8(vld1q_u8_x3((const uint8_t*)r->position), vorrq_u8(vshlq_n_u8(from, 2), vdupq_n_u8(3))), vdupq_n_u8(at.next))) | (m & (~m + 1));
#undef IZC_MASK
#else
    enum { bits = 1 }; uint32_t tags, nexts;
#if IZC_X86
#define IZC_TOP(i) _mm_srli_epi32(_mm_loadu_si128((const __m128i*)(r->position + i)), 24)
    tags = (uint32_t)_mm_movemask_epi8(_mm_cmpeq_epi8(_mm_loadu_si128((const __m128i*)r->tag), _mm_set1_epi8((char)at.tag))) & 0xfff;
    nexts = (uint32_t)_mm_movemask_epi8(_mm_cmpeq_epi8(_mm_packus_epi16(_mm_packs_epi32(IZC_TOP(0), IZC_TOP(4)), _mm_packs_epi32(IZC_TOP(8), _mm_setzero_si128())), _mm_set1_epi8((char)at.next))) & 0xfff;
#undef IZC_TOP
#else
    tags = nexts = 0; for (uint32_t i = 0; i < IZC_ROW; ++i) tags |= (uint32_t)(r->tag[i] == at.tag) << i, nexts |= (uint32_t)(r->position[i] >> 24 == at.next) << i;
#endif
    uint32_t m = (tags >> first | tags << (IZC_ROW - first)) & 0xfff; m &= (nexts >> first | nexts << (IZC_ROW - first)) | (m & (~m + 1));
#endif
    for (; m; m &= m - 1) { const uint32_t i = first + izc_trailing_zeros(m) / bits; found[n++] = (p - r->position[i < IZC_ROW ? i : i - IZC_ROW]) & 0xffffff; }
    return n;
}

// Approximate bits a match saves: byte per byte, less command and its offset. One that starts later has to save patience more per position.
typedef struct { int32_t bits; uint32_t length, offset; } izc_choice;
typedef struct { const uint8_t* src; izc_row* rows; uint32_t *recent, bits, n, last, window, sides, least, nearest; int32_t byte, command, nearer, farther, patience, fresh, stale; } izc_lazy_state;  // Nearest: the first offset of the far class.
IZC_INLINE void izc_offer(const izc_lazy_state* s, izc_choice* best, uint32_t length, uint32_t offset, int32_t cost) { const int32_t bits = s->byte * (int32_t)length - s->command - cost - (offset < IZC_FRESH ? s->fresh : 0); if (bits > best->bits) best->bits = bits, best->length = length, best->offset = offset; }
IZC_INLINE uint32_t* izc_recent(const izc_lazy_state* s, uint32_t p) { return s->recent + (izc_load32(s->src + p) * 2654435761u >> 17); }
IZC_INLINE void izc_prefetch_rows(const izc_lazy_state* s, uint32_t p) { for (uint32_t side = 0; side < s->sides; ++side) IZC_PREFETCH(izc_find_row(s->rows, s->bits, s->src + izc_min(p + IZC_ROWS_AHEAD, s->last), side).row); }
// The match at p that saves most among both repeats, the rows' and, if there is a table of them, the latest nearby with four equal bytes.
IZC_INLINE izc_choice izc_search(const izc_lazy_state* s, const uint32_t* repeat, uint32_t p, bool avx512) {
    const uint8_t* const here = s->src + p; const uint32_t limit = (uint32_t)izc_min(s->n - p, 1u << 20);  // Scores stay small; a repeat continues the match.
    izc_choice best = {0, 0, 0}; uint32_t found[2][16], merged[32], count, *from = found[0];
    for (uint32_t k = 0; k < 2; ++k) { const uint32_t length = izc_prefix(here, here - repeat[k], limit); if (length > 1) izc_offer(s, &best, length, repeat[k], 0); }
    if (s->recent) {
        *izc_recent(s, p - s->least) = p - s->least; const uint32_t offset = p - *izc_recent(s, p);
        if (izc_in_reach(offset, s->least, (uint32_t)izc_min(s->window, s->nearest - s->least))) { const uint32_t length = izc_prefix(here, here - offset, limit); if (length > 3) izc_offer(s, &best, length, offset, s->nearer); }
    }
    izc_prefetch_rows(s, p); const izc_place at = izc_find_row(s->rows, s->bits, here, p % s->sides); count = izc_row_find(at, p, found[0], avx512); izc_row_store(at, p, s->least);
    if (s->sides == 2) {
        const uint32_t more = izc_row_find(izc_find_row(s->rows, s->bits, here, ~p % 2), p, found[1], avx512); uint32_t i = 0, j = 0;
        for (uint32_t k = 0; k < count + more; ++k) { const bool second = i == count || (j < more && found[1][j] < found[0][i]); merged[k] = second ? found[1][j] : found[0][i]; j += second; i += !second; }
        from = merged; count += more;
    }
    // Each candidate that matches more than every nearer one, and more than what is there. One compare that ends with the first byte that
    // would improve rejects most.
    uint32_t beat = best.length > 4 ? best.length : 4, tail = (uint32_t)izc_min(beat, limit - 1) - 3;
    for (uint32_t k = 0; k < count; ++k) {
        const uint32_t offset = from[k]; if (!izc_in_reach(offset, s->least, s->window) || izc_load32(here - offset + tail) != izc_load32(here + tail)) continue;
        const uint32_t length = izc_prefix(here, here - offset, limit); if (length > beat) beat = length, tail = (uint32_t)izc_min(beat, limit - 1) - 3, izc_offer(s, &best, length, offset, offset < s->nearest ? s->nearer : offset < IZC_STALE ? s->farther : s->stale);
    }
    return best;
}
// Takes the best match at a position, unless one of the next `looks` does better or it has `enough` bytes. Positions inside a match are stored
// `stride` apart.
IZC_INLINE uint32_t izc_lazy(izc_encoder* e, const uint8_t* src, uint32_t begin, uint32_t n, uint32_t looks, uint32_t stride, uint32_t enough, bool nearby, uint32_t sides, bool avx512, bool tiny) {
    izc_lazy_state s = {src, (izc_row*)izc_aligned(e->table.data), nearby ? (uint32_t*)e->recent.data : NULL, e->hash_bits, n, izc_last(e, src, n, 16), e->window, sides, IZC_LEAST(tiny), IZC_NEARER(tiny), 8, 10, tiny ? 8 : 16, tiny ? 16 : 24, 0, 8, 0};
    if (e->entropy) s.byte = 6, s.command = 6, s.nearer = tiny ? 7 : 13, s.farther = s.stale = tiny ? 13 : 19, s.patience = 3, s.fresh = 0;
    uint32_t pos = (uint32_t)izc_max(begin, s.least), anchor = begin; izc_cursor out = e->at;
    while (pos <= s.last) {
        // Doing without a far match saves a command, unless the literals before it nearly fill one anyway.
        if (!e->entropy && !tiny) { const int32_t more = (pos - anchor) % IZC_LITERALS < 4 ? 8 : 0; s.farther = 24 + more; s.stale = s.farther + more; }
        izc_choice best = izc_search(&s, out.repeat, pos, avx512); if (!best.bits) { pos += (uint32_t)izc_min(1 + ((pos - anchor) >> 8), 32); continue; }
        uint32_t skip = 0, look = 1;
        for (; look <= skip + looks && best.length < enough && pos + look <= s.last; ++look) { const izc_choice other = izc_search(&s, out.repeat, pos + look, avx512); if (other.bits > best.bits + (int32_t)(look - skip) * s.patience) best = other, skip = look; }
        const uint32_t offset = best.offset; uint32_t length = best.length, start = pos + skip; const uint32_t next = start + length;
        while (start > anchor && start > offset && src[start - 1] == src[start - 1 - offset]) --start, ++length;
        izc_sequence(e, &out, src + anchor, start - anchor, length, offset, tiny);
        for (uint32_t p = pos + look, stop = (uint32_t)izc_min(next, s.last + 1); p < stop; p += stride) { izc_prefetch_rows(&s, p); izc_row_store(izc_find_row(s.rows, s.bits, src + p, p % sides), p, s.least); if (nearby) *izc_recent(&s, p - s.least) = p - s.least; }
        anchor = pos = next;
    }
    e->at = out; return anchor;
}

// ---------------------------------------------------------------- Encoder: optimal parsing

enum { IZC_SEGMENT = 1 << 16, IZC_LONGEST = 255 };

// Binary trees of suffixes, one per four-byte hash, newest at the root. A node's second child leads to greater suffixes. Concurrent walks span
// fewer positions than IZC_DRIFT, so none reads a node another is rewriting.
enum { IZC_DRIFT = 4096, IZC_WALKS = 8 };
#define IZC_NO_NODE UINT32_MAX
#define IZC_BUSY (UINT32_MAX - 1)
typedef struct { uint32_t *cursor[2], known[2], pos, span, hash, node, left, limit, best, count; izc_found found[64]; } izc_walk;
typedef struct { const uint8_t* src; uint32_t *heads, (*links)[2], mask, reach, bits, nodes, next, to, end; } izc_forest;
IZC_INLINE uint32_t izc_forest_hash(const izc_forest* t, uint32_t p) { return izc_load32(t->src + p) * 2654435761u >> (32 - t->bits); }
IZC_INLINE void izc_visit(const izc_forest* t, uint32_t node) { IZC_PREFETCH((const void*)((uintptr_t)t->src + node)); IZC_PREFETCH(t->links + (node & t->mask)); }
IZC_INLINE bool izc_launch(izc_forest* t, izc_walk* w, uint32_t skip) {
    if (t->next < skip) t->next = (uint32_t)izc_min(skip, t->to);
    if (t->next >= t->to) return false;
    const uint32_t h = izc_forest_hash(t, t->next), node = t->heads[h]; uint32_t* const child = t->links[t->next & t->mask]; if (node == IZC_BUSY) return false;
    t->heads[h] = IZC_BUSY; w->cursor[1] = child; w->cursor[0] = child + 1; w->known[0] = w->known[1] = w->count = 0; w->pos = t->next; w->span = (uint32_t)izc_min(t->next, t->reach); w->hash = h; w->node = node; w->best = 3; w->left = t->nodes; w->limit = (uint32_t)izc_min(t->end - t->next, IZC_LONGEST);
    izc_visit(t, node); if (++t->next + 12 < t->to) IZC_PREFETCH(t->heads + izc_forest_hash(t, t->next + 12));
    return true;
}
// Searches and inserts every position in [from, to), listing each one's successively longer matches, nearest first. Positions with different
// hashes walk disjoint trees, so many walks proceed together in any order and hide each other's cache misses; one whose tree is busy waits.
// Positions that a longest match covers are not searched, but for the last eight.
static void izc_collect_trees(izc_encoder* e, const uint8_t* src, uint32_t from, uint32_t to, uint32_t n, uint32_t* skip) {
    const uint32_t mask = (1u << (e->window_bits > 16 ? e->window_bits : 16)) - 1, reach = (uint32_t)izc_min(e->window, mask - IZC_DRIFT); izc_found* const matches = (izc_found*)e->matches.data; const uint32_t least = IZC_LEAST(e->tiny);
    izc_forest t = {src, (uint32_t*)(void*)izc_aligned(e->table.data), (uint32_t(*)[2])(void*)e->links.data, mask, reach, e->hash_bits, e->nodes, from, (uint32_t)izc_min(to, n - 3), n}; izc_walk walk[IZC_WALKS]; uint32_t active = 0, total = 0, skipper = 0;
#define IZC_LAUNCH(i) izc_launch(&t, walk + (i), *skip > 8 ? *skip - 8 : 0)
    for (;;) {
        while (active < IZC_WALKS && IZC_LAUNCH(active)) ++active;
        if (!active) return;
        for (uint32_t i = 0; i < active;) {
            izc_walk* const w = walk + i; const uint8_t* const here = src + w->pos; const uint32_t node = w->node, offset = w->pos - node;
            if (IZC_LIKELY((w->left-- != 0) & (offset - 1 < w->span))) {
                const uint8_t* const there = src + node; uint32_t length = (uint32_t)izc_min(w->known[0], w->known[1]); length += izc_extension(here + length, there + length, w->limit - length);
                const bool better = (length > w->best) & (offset >= least); w->found[w->count].length = length; w->found[w->count].offset = offset; w->count += better; w->best = better ? length : w->best;
                if (IZC_LIKELY(length < w->limit)) {
                    // Indexing by the comparison keeps its outcome, a coin toss, out of the branch predictor.
                    const uint32_t greater = there[length] < here[length]; uint32_t* const child = t.links[node & mask];
                    *w->cursor[greater] = node; w->cursor[greater] = child + greater; w->known[greater] = length; w->node = child[greater]; izc_visit(&t, w->node); ++i; continue;
                }
                // Equal up to the limit: keep the older node below this one, and look past it only for a legal distance.
                // Near the end of the input so far, though, their order is not known yet: there the older ones go.
                *w->cursor[0] = w->limit < IZC_LONGEST ? IZC_NO_NODE : node; *w->cursor[1] = IZC_NO_NODE;
                // Nodes nearer than that do not count: there are at most 31, and in a run of one byte they come first.
                for (uint32_t q = node, next; w->best < w->limit && w->left; q = next) {
                    next = t.links[q & mask][1]; if (next >= q || w->pos - next > reach || izc_prefix(here, src + next, w->limit) != w->limit) break;
                    if (w->pos - next >= least) w->best = w->limit, w->found[w->count].length = w->limit, w->found[w->count++].offset = w->pos - next;
                }
            } else *w->cursor[0] = *w->cursor[1] = IZC_NO_NODE;
            t.heads[w->hash] = w->pos; izc_list* const list = e->lists + (w->pos - from); list->begin = total; IZC_ASSERT(w->count <= 64 && (total + w->count + 3) * sizeof *matches <= e->matches.size);
            for (uint32_t k = 0; k < w->count; k += 4) memcpy(matches + total + k, w->found + k, 4 * sizeof *matches);
            list->end = total += w->count;
            // The parser takes the earliest long match, so only that one may suppress searches. Walks can finish out of order.
            if (w->count && w->found[w->count - 1].length == IZC_LONGEST && (w->pos >= *skip || w->pos < skipper)) skipper = w->pos, *skip = w->pos + IZC_LONGEST;
            if (IZC_LAUNCH(i)) ++i; else if (--active != i) *w = walk[active];
        }
    }
#undef IZC_LAUNCH
}
// Lists the nearest and the longest match in the rows. Probes a batch, whose candidates arrive in the cache meanwhile, then compares.
// It selects with masks, as GCC would make branches of anything else, and mispredict them.
IZC_INLINE void izc_collect_rows(izc_encoder* e, const uint8_t* src, uint32_t from, uint32_t to, uint32_t n, uint32_t* skip, bool avx512) {
    izc_row* const rows = (izc_row*)izc_aligned(e->table.data); izc_found* const matches = (izc_found*)e->matches.data; uint32_t total = 0; const uint32_t least = IZC_LEAST(e->tiny);
    for (uint32_t end, p = (uint32_t)izc_max(from, least); p < to && p + 48 <= n; p = end) {
        uint32_t found[IZC_ROWS_AHEAD][16] = {{0}}, count[IZC_ROWS_AHEAD]; end = (uint32_t)izc_min(izc_min(p + IZC_ROWS_AHEAD, to), n - 32);
        for (uint32_t q = p; q < end; ++q) {
            IZC_PREFETCH(izc_find_row(rows, e->hash_bits, src + izc_min(q + IZC_ROWS_AHEAD, n - 9), 0).row); const izc_place at = izc_find_row(rows, e->hash_bits, src + q, 0); uint32_t* const f = found[q - p];
            if (q >= *skip) { count[q - p] = izc_row_find(at, q, f, avx512); for (uint32_t k = 0; k < 16; ++k) f[k] &= (uint32_t)(f[k] > e->window) - 1; for (uint32_t k = 0; k < 4; ++k) IZC_PREFETCH(src + q - f[k]), IZC_PREFETCH(src + q - f[k] + 31); }
            izc_row_store(at, q, least);
        }
        for (uint32_t q = p; q < end; ++q) {
            if (q < *skip) continue;
            const uint32_t *const f = found[q - p], c = count[q - p]; izc_found nearest = {0, 0}, best = {0, 0};
            for (uint32_t k = 0; k < 4 || k < c; ++k) {
                uint32_t length = izc_prefix32(src + q, src + q - f[k]); length &= (uint32_t)!((length >= 4) & izc_in_reach(f[k], least, e->window)) - 1;
                const uint32_t first = (uint32_t)(nearest.length > 0) - 1, longer = (uint32_t)(length <= best.length) - 1;
                nearest.offset ^= (nearest.offset ^ f[k]) & first; nearest.length |= length & first; best.offset ^= (best.offset ^ f[k]) & longer; best.length ^= (best.length ^ length) & longer;
            }
            if (!IZC_LIKELY(best.length < 32)) for (uint32_t k = 0; k < c; ++k) { if (!izc_in_reach(f[k], least, e->window)) continue; const uint32_t length = izc_prefix(src + q, src + q - f[k], (uint32_t)izc_min(n - q, IZC_LONGEST)); if (length > best.length) best.length = length, best.offset = f[k]; }
            izc_list* const list = e->lists + (q - from); list->begin = total; matches[total] = nearest; total += nearest.offset != best.offset; matches[total] = best; list->end = total += best.length > 0;
            if (best.length == IZC_LONGEST) *skip = q + IZC_LONGEST;
        }
    }
}
typedef void izc_collector(izc_encoder*, const uint8_t*, uint32_t, uint32_t, uint32_t, uint32_t*);
static void izc_collect_rows_any(izc_encoder* e, const uint8_t* src, uint32_t from, uint32_t to, uint32_t n, uint32_t* skip) { izc_collect_rows(e, src, from, to, n, skip, false); }
#if IZC_X86
IZC_FLATTEN IZC_WITH_AVX512 static void izc_collect_rows_avx512(izc_encoder* e, const uint8_t* src, uint32_t from, uint32_t to, uint32_t n, uint32_t* skip) { izc_collect_rows(e, src, from, to, n, skip, true); }
#endif
// The nearest three-byte match matters only when nearer than every longer one.
IZC_NOINLINE void izc_collect_triples(izc_encoder* e, const uint8_t* src, uint32_t from, uint32_t to, uint32_t n) {
    uint32_t* const slots = (uint32_t*)e->recent.data; const uint32_t shift = 32 - e->triple_bits, least = IZC_LEAST(e->tiny), reach = (uint32_t)izc_min(e->window, IZC_NEARER(e->tiny) - least); const izc_found* const matches = (const izc_found*)e->matches.data;
#define IZC_KEY(q) (izc_load32(src + (q)) & 0xffffff)
    for (uint32_t p = (uint32_t)izc_max(from, least), end = (uint32_t)izc_min(to, n - 3); p < end; ++p) {
        const uint32_t key = IZC_KEY(p); slots[IZC_KEY(p - least) * 2654435761u >> shift] = p - least; const uint32_t q = slots[key * 2654435761u >> shift], offset = p - q; izc_list* const list = e->lists + (p - from);
        const izc_found nearest = matches[list->begin]; const bool nearer = (list->begin == list->end) | (nearest.length == 0) | (nearest.offset > offset), usable = izc_in_reach(offset, least, reach) && IZC_KEY(q) == key;
        list->triple = (usable & nearer) ? offset : 0;
    }
#undef IZC_KEY
}

// How n literals split into links of 16, links of 7, and what is left for the match's token.
typedef struct { uint32_t sixteens, sevens, rest; } izc_run;
IZC_INLINE izc_run izc_split_run(uint32_t n, bool entropy) { const uint32_t a = entropy ? n / IZC_LINK : 0, m = n - a * IZC_LINK, b = m ? (m - 1) / IZC_LITERALS : 0; const izc_run r = {a, b, m - b * IZC_LITERALS}; return r; }
static int32_t izc_link_price(const izc_prices* p, uint32_t n) { const izc_run r = izc_split_run(n, p->entropy); return (int32_t)r.sixteens * p->token[IZC_REP0][0] + (int32_t)r.sevens * p->token[IZC_REP0][IZC_LITERALS << 5]; }
static void izc_chain_prices(izc_prices* p) {
    for (uint32_t n = 0; n < 256; ++n) p->field[n] = (uint8_t)(izc_split_run(n, p->entropy).rest << 5), p->another[n] = izc_link_price(p, n + 1) - izc_link_price(p, n), p->rest[n] = n ? (int32_t)((n - 1) / IZC_MATCH) * p->token[IZC_REP0][IZC_MATCH] : 0;
}
// Each coded byte costs `price` bytes in decoding time. Another far offset also displaces a repeat.
static void izc_reset_prices(izc_prices* p, bool entropy, bool tiny, float price) {
    p->entropy = entropy; p->tiny = tiny; p->coding = (uint32_t)(price * 2048); p->subtract = false; p->fresh = entropy ? 0 : 10 * 256;
    for (uint32_t s = 0; s < 256; ++s) { for (uint32_t k = 0; k < 4; ++k) p->token[k][s] = 10 * 256; for (uint32_t k = 0; k < 5; ++k) p->plane[k][s] = (entropy || k < 4 ? 8 : s < 256 - (IZC_STALE >> 16) ? 14 : 10) * 256; p->literal[s] = 8 * 256; }
    izc_chain_prices(p);
}
IZC_INLINE int32_t izc_offset_price(const izc_prices* p, uint32_t distance) {
    const uint32_t code = IZC_BIAS(p->tiny) - distance; const int32_t far_ = -(int32_t)(distance >= IZC_NEARER(p->tiny)), a = p->plane[0][code & 255] + (p->tiny ? 0 : p->plane[1][code >> 8 & 255]), b = p->plane[2][code & 255] + p->plane[3][code >> 8 & 255] + (p->tiny ? 0 : p->plane[4][code >> 16]);
    return (a & ~far_) | (b & far_);  // Near or far is a coin toss, hence no branch.
}
static uint64_t izc_learn_price(int32_t* to, const uint64_t* seen, uint32_t coding, bool may_store) {
    uint64_t count[256], n = 0; for (uint32_t s = 0; s < 256; ++s) n += count[s] = seen[s] + 1;
    izc_tree tree; uint8_t lengths[256]; izc_make_tree(&tree, count); izc_tree_lengths(&tree, IZC_BITS, lengths); const uint64_t cost = 256 * izc_length_cost(lengths, count) + n * coding; const bool store = may_store && cost > n * 2048;
    for (uint32_t s = 0; s < 256; ++s) to[s] = store ? 2048 : (int32_t)(256 * lengths[s] + coding);
    return store ? n * 2048 : cost;
}
IZC_NOINLINE void izc_learn(izc_prices* p, const izc_counts* seen) {
    int32_t difference[256]; double n = 4; for (uint32_t k = 0; k < 4; ++k) n += (double)seen->kinds[k];
    for (uint32_t k = 0; k < 4; ++k) {
        izc_learn_price(p->token[k], seen->tokens[k], p->coding, false); const int32_t kind = (int32_t)(256 * izc_log2((float)(n / ((double)seen->kinds[k] + 1))));
        for (uint32_t s = 0; s < 256; ++s) p->token[k][s] += kind;
    }
    const uint64_t subtracted = izc_learn_price(difference, seen->literals[1], p->coding, true); p->subtract = subtracted < izc_learn_price(p->literal, seen->literals[0], p->coding, true); if (p->subtract) memcpy(p->literal, difference, sizeof difference);
    for (uint32_t k = 0; k < 5; ++k) izc_learn_price(p->plane[k], seen->planes[k], p->coding, true);
    izc_chain_prices(p);
}

// What the next 32 positions cost so far, by the step that reaches them, and the matches at the current position. This stays in registers that
// slide along: in memory, overlapping vectors would make each position wait for the last. So every access is by vectors of one width.
typedef struct { int32_t first[32], price[32]; uint32_t match[32], step[32]; } izc_front;
#define IZC_END(k) (k) << 24, ((k) + 1) << 24, ((k) + 2) << 24, ((k) + 3) << 24
static const int32_t izc_ends[32] = {IZC_END(0), IZC_END(4), IZC_END(8), IZC_END(12), IZC_END(16), IZC_END(20), IZC_END(24), IZC_END(28)};  // Matches' lengths, as in steps.
#undef IZC_END
// Vectors of W: all, load, store, add, less, both, pick, and slide, which moves a down by one and the first of b in.
#if IZC_X86
#define IZC_V4(op, ...) IZC_V4_##op(__VA_ARGS__)
#define IZC_V4_all(x) _mm_set1_epi32(x)
#define IZC_V4_load(p) _mm_loadu_si128((const __m128i*)(p))
#define IZC_V4_store(p, x) _mm_storeu_si128((__m128i*)(p), x)
#define IZC_V4_add(a, b) _mm_add_epi32(a, b)
#define IZC_V4_less(a, b) _mm_cmplt_epi32(a, b)
#define IZC_V4_both(m, n) _mm_and_si128(m, n)
#define IZC_V4_pick(m, a, b) _mm_or_si128(_mm_and_si128(m, a), _mm_andnot_si128(m, b))
#define IZC_V4_slide(a, b) _mm_or_si128(_mm_srli_si128(a, 4), _mm_slli_si128(b, 12))
#define IZC_V4_first(a) _mm_cvtsi128_si32(a)
#define IZC_V8(op, ...) IZC_V8_##op(__VA_ARGS__)
#define IZC_V8_all(x) _mm256_set1_epi32(x)
#define IZC_V8_load(p) _mm256_loadu_si256((const __m256i*)(p))
#define IZC_V8_store(p, x) _mm256_storeu_si256((__m256i*)(p), x)
#define IZC_V8_add(a, b) _mm256_add_epi32(a, b)
#define IZC_V8_less(a, b) _mm256_cmpgt_epi32(b, a)
#define IZC_V8_both(m, n) _mm256_and_si256(m, n)
#define IZC_V8_pick(m, a, b) _mm256_blendv_epi8(b, a, m)
#define IZC_V8_slide(a, b) _mm256_alignr_epi8(_mm256_permute2x128_si256(a, b, 0x21), a, 4)
#define IZC_V8_first(a) _mm_cvtsi128_si32(_mm256_castsi256_si128(a))
#define IZC_V16(op, ...) IZC_V16_##op(__VA_ARGS__)
#define IZC_V16_all(x) _mm512_set1_epi32(x)
#define IZC_V16_load(p) _mm512_loadu_si512(p)
#define IZC_V16_store(p, x) _mm512_storeu_si512(p, x)
#define IZC_V16_add(a, b) _mm512_add_epi32(a, b)
#define IZC_V16_less(a, b) _mm512_cmplt_epi32_mask(a, b)
#define IZC_V16_both(m, n) (__mmask16)((m) & (n))
#define IZC_V16_pick(m, a, b) _mm512_mask_blend_epi32(m, b, a)
#define IZC_V16_slide(a, b) _mm512_alignr_epi32(b, a, 1)
#define IZC_V16_first(a) _mm_cvtsi128_si32(_mm512_castsi512_si128(a))
#elif IZC_NEON
#define IZC_V4(op, ...) IZC_V4_##op(__VA_ARGS__)
#define IZC_V4_all(x) vdupq_n_s32(x)
#define IZC_V4_load(p) vld1q_s32((const int32_t*)(p))
#define IZC_V4_store(p, x) vst1q_s32((int32_t*)(p), x)
#define IZC_V4_add(a, b) vaddq_s32(a, b)
#define IZC_V4_less(a, b) vcltq_s32(a, b)
#define IZC_V4_both(m, n) vandq_u32(m, n)
#define IZC_V4_pick(m, a, b) vbslq_s32(m, a, b)
#define IZC_V4_slide(a, b) vextq_s32(a, b, 1)
#define IZC_V4_first(a) vgetq_lane_s32(a, 0)
#else
#define IZC_V1(op, ...) IZC_V1_##op(__VA_ARGS__)
#define IZC_V1_all(x) (x)
#define IZC_V1_load(p) (*(const int32_t*)(p))
#define IZC_V1_store(p, x) (*(int32_t*)(p) = (x))
#define IZC_V1_add(a, b) ((a) + (b))
#define IZC_V1_less(a, b) ((a) < (b))
#define IZC_V1_both(m, n) ((m) & (n))
#define IZC_V1_pick(m, a, b) ((m) ? (a) : (b))
#define IZC_V1_slide(a, b) (b)
#define IZC_V1_first(a) (a)
#endif
// Compilers will not force a function into one of another target.
#if IZC_GNU
#define IZC_FRONT_INLINE(TARGET) static inline TARGET
#else
#define IZC_FRONT_INLINE(TARGET) IZC_INLINE TARGET
#endif
#define IZC_FRONT(W, V, M, TARGET) \
    /* Matches of up to `end` bytes at the current position. */ \
    IZC_FRONT_INLINE(TARGET) void izc_front_offer##W(izc_front* f, const int32_t* token, int32_t base, int32_t end, uint32_t distance) { \
        for (uint32_t k = 0; k < 32; k += W) { \
            const V x = IZC_V##W(add, IZC_V##W(load, token + k), IZC_V##W(all, base)), y = IZC_V##W(load, f->first + k), i = IZC_V##W(load, izc_ends + k); const M better = IZC_V##W(both, IZC_V##W(less, x, y), IZC_V##W(less, i, IZC_V##W(all, (end + 1) << 24))); \
            IZC_V##W(store, f->first + k, IZC_V##W(pick, better, x, y)); IZC_V##W(store, f->match + k, IZC_V##W(pick, better, IZC_V##W(add, i, IZC_V##W(all, (int32_t)distance)), IZC_V##W(load, f->match + k))); } } \
    /* They join earlier ones: only this waits for the position before. */ \
    IZC_FRONT_INLINE(TARGET) void izc_front_join##W(izc_front* f, int32_t here) { \
        for (uint32_t k = 0; k < 32; k += W) { \
            const V x = IZC_V##W(add, IZC_V##W(load, f->first + k), IZC_V##W(all, here)), y = IZC_V##W(load, f->price + k); const M better = IZC_V##W(less, x, y); \
            IZC_V##W(store, f->price + k, IZC_V##W(pick, better, x, y)); IZC_V##W(store, f->step + k, IZC_V##W(pick, better, IZC_V##W(load, f->match + k), IZC_V##W(load, f->step + k))); } } \
    IZC_FRONT_INLINE(TARGET) void izc_front_slide##W(izc_front* f, const int32_t* price, const uint32_t* step) { \
        for (uint32_t k = 0; k < 32; k += W) { \
            const V y = IZC_V##W(load, k + W < 32 ? f->price + k + W : price), t = IZC_V##W(load, k + W < 32 ? f->step + k + W : step), x = IZC_V##W(load, f->price + k), s = IZC_V##W(load, f->step + k); (void)x; (void)s; \
            IZC_V##W(store, f->price + k, IZC_V##W(slide, x, y)); IZC_V##W(store, f->step + k, IZC_V##W(slide, s, t)); } } \
    IZC_FRONT_INLINE(TARGET) int32_t izc_front_first##W(const izc_front* f, uint32_t* step) { *step = (uint32_t)IZC_V##W(first, IZC_V##W(load, f->step)); return IZC_V##W(first, IZC_V##W(load, f->price)); } \
    IZC_FRONT_INLINE(TARGET) void izc_front_clear##W(izc_front* f, bool all) { \
        for (uint32_t k = 0; k < 32; k += W) { IZC_V##W(store, f->first + k, IZC_V##W(all, 1 << 30)); IZC_V##W(store, f->match + k, IZC_V##W(all, 0)); if (all) { IZC_V##W(store, f->price + k, IZC_V##W(all, INT32_MAX)); IZC_V##W(store, f->step + k, IZC_V##W(all, 0)); } } }
#if IZC_X86
IZC_FRONT(4, __m128i, __m128i, )
IZC_FRONT(8, __m256i, __m256i, IZC_WITH_AVX2)
IZC_FRONT(16, __m512i, __mmask16, IZC_WITH_AVX512)
#define IZC_BY(W, op, ...) (W == 16 ? izc_front_##op##16(__VA_ARGS__) : W == 8 ? izc_front_##op##8(__VA_ARGS__) : izc_front_##op##4(__VA_ARGS__))
#elif IZC_NEON
IZC_FRONT(4, int32x4_t, uint32x4_t, )
#define IZC_BY(W, op, ...) ((void)W, izc_front_##op##4(__VA_ARGS__))
#else
IZC_FRONT(1, int32_t, bool, )
#define IZC_BY(W, op, ...) ((void)W, izc_front_##op##1(__VA_ARGS__))
#endif
#undef IZC_FRONT
#undef IZC_FRONT_INLINE

// Cheapest path through a segment. The repeats and the literal run a path leaves behind are derived when the parser reaches a position. Matches
// too long for the front go through memory.
IZC_INLINE void izc_solve(izc_encoder* e, const uint8_t* src, uint32_t from, uint32_t to, uint32_t anchor, uint32_t width) {
    const uint32_t count = to - from; const izc_prices* const P = &e->prices; const uint32_t least = IZC_LEAST(P->tiny), nearest = IZC_NEARER(P->tiny); int32_t* const cost = e->cost; uint32_t *const far_step = e->far_step, *const second = e->second, *const steps = e->step; const izc_found* const matches = (const izc_found*)e->matches.data;
    for (uint32_t i = 0; i < count + 64; ++i) cost[i] = INT32_MAX;
    izc_front front; IZC_BY(width, clear, &front, true); uint32_t rep0 = e->at.repeat[0], rep1 = e->at.repeat[1], run = from - anchor, busy = 0, last = rep0; int32_t here = 0;
    for (uint32_t i = 0;; ++i) {
        steps[i] = last; second[i] = rep1; if (i == count) break;
        const uint8_t* const at = src + from + i; const uint32_t room = count - i, literals = run < 256 ? run : 240 + run % 16;  // Links repeat every 16.
        if (i >= busy) {
            const uint32_t row = P->field[literals]; uint32_t most = 0; IZC_BY(width, clear, &front, false);
            // A match may end anywhere in its second token's worth, beyond that only where it must.
#define IZC_REACH(l) do { const uint32_t izc_l = (l); const int32_t c = here + base + token[(izc_l - 1) % IZC_MATCH + 1] + P->rest[izc_l]; if (c < cost[i + izc_l]) cost[i + izc_l] = c, far_step[i + izc_l] = izc_l << 24 | distance; } while (0)
#define IZC_OFFER(N, KIND, DISTANCE, BASE) do { \
                const uint32_t length = (N), distance = (DISTANCE); const int32_t *const token = P->token[KIND] + row, base = (BASE) + (distance < IZC_FRESH ? P->fresh : 0); if (length > most) most = length; IZC_BY(width, offer, &front, token, base, (int32_t)izc_min(length, IZC_MATCH), distance); \
                if (!IZC_LIKELY(length <= IZC_MATCH)) { for (uint32_t izc_k = IZC_MATCH + 1; izc_k <= length && izc_k <= 2 * IZC_MATCH; ++izc_k) IZC_REACH(izc_k); IZC_REACH(length); } } while (0)
            const izc_list* const list = e->lists + i; const uint32_t triple = list->triple ? list->triple : least;
            IZC_OFFER(list->triple ? (uint32_t)izc_min(3u + (at[3] == at[3 - (int32_t)triple]), room) : 0, IZC_NEAR, triple, izc_offset_price(P, triple));
            for (uint32_t m = list->begin; m < list->end; ++m) { const uint32_t back = (uint32_t)izc_max(matches[m].offset, least); IZC_OFFER((uint32_t)izc_min(matches[m].length, room), back < nearest ? IZC_NEAR : IZC_FAR, back, izc_offset_price(P, back)); }
            // Known before the parser arrives, those above need no prediction. Repeats depend on the path, and guessing that they fail lets the
            // next position start.
            if ((run || last >> 24 == IZC_LONGEST) && rep0 <= from + i && at[0] == at[-(ptrdiff_t)rep0]) IZC_OFFER(izc_extension(at, at - rep0, (uint32_t)izc_min(room, IZC_LONGEST)), IZC_REP0, rep0, 0);
            if (rep1 <= from + i && at[0] == at[-(ptrdiff_t)rep1]) IZC_OFFER(izc_extension(at, at - rep1, (uint32_t)izc_min(room, IZC_LONGEST)), IZC_REP1, rep1, 0);
#undef IZC_OFFER
#undef IZC_REACH
            IZC_BY(width, join, &front, here); if (most == IZC_LONGEST) busy = i + most;
        }
        IZC_BY(width, slide, &front, cost + i + 32, far_step + i + 32);
        const int32_t literal = here + P->literal[(uint8_t)(*at - (P->subtract && from + i >= izc_max(rep0, 16) ? at[-(ptrdiff_t)izc_max(rep0, 16)] : 0))] + P->another[literals]; uint32_t step; const int32_t matched = IZC_BY(width, first, &front, &step);
        if (matched <= literal) {
            // Literals inherit the offset, so an unchanged offset means unchanged repeats.
            here = matched; last = step; const uint32_t source = i + 1 - (last >> 24), previous = steps[source] & 0xffffff; rep0 = last & 0xffffff; rep1 = rep0 == previous ? second[source] : previous; run = 0;
        } else here = literal, last = rep0, ++run;
    }
    e->path_size = 0; for (uint32_t i = count; i;) { const uint32_t length = steps[i] >> 24; if (length) e->path[e->path_size++] = i; i -= length ? length : 1; }
}
#if IZC_X86
IZC_FLATTEN IZC_WITH_AVX512 static void izc_solve_avx512(izc_encoder* e, const uint8_t* src, uint32_t from, uint32_t to, uint32_t anchor) { izc_solve(e, src, from, to, anchor, 16); }
IZC_FLATTEN IZC_WITH_AVX2 static void izc_solve_avx2(izc_encoder* e, const uint8_t* src, uint32_t from, uint32_t to, uint32_t anchor) { izc_solve(e, src, from, to, anchor, 8); }
#endif
IZC_FLATTEN static void izc_solve_any(izc_encoder* e, const uint8_t* src, uint32_t from, uint32_t to, uint32_t anchor) { izc_solve(e, src, from, to, anchor, 4); }
typedef void izc_solver(izc_encoder*, const uint8_t*, uint32_t, uint32_t, uint32_t);

// Counts what the path codes; older segments fade.
IZC_NOINLINE void izc_observe(izc_encoder* e, const uint8_t* src, uint32_t from, uint32_t anchor, bool again) {
    izc_counts* const seen = &e->seen; uint32_t r0 = e->at.repeat[0], r1 = e->at.repeat[1], last = anchor; if (!again) { uint64_t* const all = (uint64_t*)seen; for (size_t i = 0; i < sizeof *seen / 8; ++i) all[i] /= 2; }
    for (uint32_t k = e->path_size; k--;) {
        const uint32_t node = e->path[k], length = e->step[node] >> 24, offset = e->step[node] & 0xffffff, start = from + node - length, run = start - last;
        for (uint32_t p = last; p < start; ++p) ++seen->literals[0][src[p]], ++seen->literals[1][(uint8_t)(src[p] - (p >= izc_max(r0, 16) ? src[p - izc_max(r0, 16)] : 0))];
        const uint32_t kind = offset == r0 ? IZC_REP0 : offset == r1 ? IZC_REP1 : offset < IZC_NEARER(e->tiny) ? IZC_NEAR : IZC_FAR, code = IZC_BIAS(e->tiny) - offset;
        if (kind == IZC_NEAR) ++seen->planes[0][code & 255], ++seen->planes[1][code >> 8 & 255];
        if (kind == IZC_FAR) ++seen->planes[2][code & 255], ++seen->planes[3][code >> 8 & 255], ++seen->planes[4][code >> 16];
        if (kind != IZC_REP0) r1 = r0, r0 = offset;
        const izc_run s = izc_split_run(run, true); const uint32_t links = (length - 1) / IZC_MATCH; ++seen->kinds[kind]; seen->kinds[IZC_REP0] += s.sixteens + s.sevens + links;
        ++seen->tokens[kind][s.rest << 5 | (length - links * IZC_MATCH)]; seen->tokens[IZC_REP0][0] += s.sixteens; seen->tokens[IZC_REP0][IZC_LITERALS << 5] += s.sevens; seen->tokens[IZC_REP0][IZC_MATCH] += links; last = start + length;
    }
}

// Sets out from what a dictionary's code tables say of its samples: a code of n bits stands for 2^-n of the symbols.
static void izc_expect(izc_encoder* e, const izc_codebook* books) {
    izc_counts* const seen = &e->seen; uint64_t* const to[IZC_STREAMS] = {NULL, seen->tokens[0], seen->tokens[1], seen->tokens[2], seen->tokens[3], seen->literals[0], seen->planes[2], seen->planes[3], seen->planes[4], seen->planes[0], seen->planes[1], seen->literals[1]};
    for (uint32_t k = 0; k < IZC_STREAMS; ++k) if (books[k].longest) for (uint32_t s = 0; s < 256; ++s) {
        const uint32_t length = books[k].lengths[s]; const uint64_t n = length ? (uint64_t)1 << (IZC_BITS - length) : 0;
        if (k) to[k][s] = n; else for (uint32_t i = 0; i < 8; i += 2) seen->kinds[s >> i & 3] += n;
    }
    e->fresh = false; e->stale = true;
}

static uint32_t izc_optimal(izc_encoder* e, const uint8_t* src, uint32_t begin, uint32_t n) {
    uint32_t anchor = begin, skip = 0; izc_solver* solve = izc_solve_any; izc_collector* collect = e->nodes ? izc_collect_trees : izc_collect_rows_any;
#if IZC_X86
    if (e->cpu == 2) solve = izc_solve_avx512, collect = e->nodes ? collect : izc_collect_rows_avx512; else if (e->cpu) solve = izc_solve_avx2;
#endif
    for (uint32_t from = begin, to; from < n; from = to) {
        to = (uint32_t)izc_min(n, from + IZC_SEGMENT); memset(e->lists, 0, (to - from) * sizeof *e->lists); collect(e, src, from, to, (uint32_t)((e->nodes ? e->end : e->last) - src), &skip); if (e->entropy) izc_collect_triples(e, src, from, to, (uint32_t)(e->end - src));
        const uint32_t passes = !e->entropy ? 1 : e->passes < 2 && e->fresh ? 2 : e->passes; e->fresh = false;
        for (uint32_t pass = 0; pass < passes; ++pass) { if (e->stale) izc_learn(&e->prices, &e->seen); solve(e, src, from, to, anchor); if ((e->stale = e->entropy)) izc_observe(e, src, from, anchor, pass); }
        for (uint32_t k = e->path_size; k--;) {
            const uint32_t node = e->path[k], offset = e->step[node] & 0xffffff, start = from + node - (e->step[node] >> 24); uint32_t length = e->step[node] >> 24;
            // Rejoin what the search limit cut.
            for (uint32_t next; k && (next = e->step[e->path[k - 1]], (next & 0xffffff) == offset) && from + e->path[k - 1] - (next >> 24) == start + length; --k) length += next >> 24;
            if ((size_t)(e->last - src) >= start + 16) izc_sequence(e, &e->at, src + anchor, start - anchor, length, offset, e->tiny); else izc_split(e, e->at, src + anchor, start - anchor, length, offset);
            anchor = start + length;
        }
    }
    return anchor;
}

// ---------------------------------------------------------------- Encoder: frames

// Fuzzing sets these lower: log2 of the bytes in a thread's job, and how many bytes are encoded at a time.
#ifndef IZC_JOB
#define IZC_JOB 22
#define IZC_CHUNK IZC_BLOCK
#endif

// Direct tables hold `ways` positions by the first `prefix` bytes. Rows have as many sides.
static const struct { uint8_t window, hash, nodes, passes, prefix, ways; } izc_presets[IZC_MAX_LEVEL - IZC_MIN_LEVEL + 1] = {
    {20, 14, 0, 1, 8, 1}, {20, 15, 0, 1, 8, 1}, {20, 15, 0, 1, 8, 1}, {20, 15, 0, 1, 8, 1}, {20, 15, 0, 1, 7, 1}, {21, 16, 0, 1, 6, 1}, {21, 16, 0, 1, 5, 2}, {21, 17, 0, 1, 5, 4},
    {22, 16, 0, 1, 0, 1}, {22, 16, 0, 1, 0, 1}, {22, 18, 0, 1, 0, 1}, {22, 18, 0, 1, 0, 1}, {22, 18, 0, 1, 0, 2}, {22, 18, 0, 1, 0, 1}, {22, 20, 24, 1, 0, 0}, {24, 22, 32, 2, 0, 0}};

// How many positions a tree remembers.
static size_t izc_links(const izc_encoder* e, uint32_t n) { return izc_min(n, (size_t)1 << (e->window_bits > 16 ? e->window_bits : 16)); }
// Makes room for the positions of a frame of up to n bytes, dictionary included. Kept tables stay as they are.
static bool izc_size_tables(izc_encoder* e, uint64_t bytes) {
    const uint32_t n = bytes < 1u << 31 ? (uint32_t)bytes : 1u << 31, wide = izc_width(n | 512); const int32_t l = (int32_t)e->level + IZC_MIN_LEVEL; const bool rows = l > 4 && !e->nodes; const uint32_t ways = izc_presets[e->level].ways;
    // Twelve positions to a row.
    e->hash_bits = (uint32_t)izc_min(izc_presets[e->level].hash, rows ? wide - 2 : wide); e->slots = l > 4 ? 0 : ways << e->hash_bits;
    e->table_size = (rows ? sizeof(izc_row) : l > 4 ? 4 : 4 * ways) << e->hash_bits; if (!izc_reserve(&e->table, e->table_size + 64)) return false;
    e->triple_bits = l < 10 ? 15 : (uint32_t)izc_min(wide, 17); e->recent_size = l >= 10 ? (e->entropy ? (size_t)4 << e->triple_bits : 0) : l >= (e->tiny ? 5 : 7) ? 4u << 15 : 0; if (!izc_reserve(&e->recent, e->recent_size)) return false;
    if (l < 10) return true;
    if (e->nodes && !izc_reserve(&e->links, izc_links(e, n) * 8)) return false;
    const size_t m = IZC_SEGMENT; if (!izc_reserve(&e->parse, (5 * (m + 64)) * 4 + m * sizeof(izc_list)) || !izc_reserve(&e->matches, (m * (e->nodes ? e->nodes : 2) + 64) * sizeof(izc_found))) return false;
    e->cost = (int32_t*)e->parse.data; e->far_step = (uint32_t*)e->parse.data + (m + 64); e->second = e->far_step + (m + 64); e->step = e->second + (m + 64); e->path = e->step + (m + 64); e->lists = (izc_list*)(void*)(e->path + (m + 64)); return true;
}
static void izc_forget_positions(izc_encoder* e) {
    memset(izc_aligned(e->table.data), e->nodes ? 255 : 0, e->table_size); if (e->recent_size) memset(e->recent.data, 0, e->recent_size); if (e->far_bits) memset(e->far_.data, 255, sizeof(izc_far) << e->far_bits);
}

// Enters positions into the tables, or takes back what these did: every slot they can have changed becomes what was kept of it. Trees are
// entered by searching them.
static void izc_visit_slots(izc_encoder* e, uint32_t from, uint32_t to, bool restore) {
    const uint8_t *const src = e->source, *const kept = e->kept.data; uint8_t* const table = izc_aligned(e->table.data); const uint32_t prefix = izc_presets[e->level].prefix, ways = izc_presets[e->level].ways; izc_row* const rows = (izc_row*)table;
#define IZC_RESTORE(base, slot, bytes, at) memcpy(slot, kept + (at) + ((uint8_t*)(slot) - (uint8_t*)(base)), bytes)
    if (prefix) {
        const izc_direct t = {src, (uint32_t*)table, 64 - e->hash_bits, 64 - 8 * prefix, ways};
        for (uint32_t p = from; p < to; ++p) if (restore) { uint32_t* const slot = t.slots + ways * izc_direct_hash(&t, izc_load64(src + p)); for (uint32_t k = 0; k < ways; ++k) IZC_RESTORE(table, slot + k, 4, 0); } else izc_direct_insert(&t, p);
    } else if (!e->nodes) {
        for (uint32_t p = from; p < to; ++p) { const izc_place at = izc_find_row(rows, e->hash_bits, src + p, p % ways); if (restore) IZC_RESTORE(table, at.row, sizeof *at.row, 0); else izc_row_store(at, p, 32); }
    } else if (restore) {
        const izc_forest t = {src, (uint32_t*)table, NULL, 0, 0, e->hash_bits, 0, 0, 0, 0};
        for (uint32_t p = from; p < to; ++p) { uint32_t* const slot = t.heads + izc_forest_hash(&t, p); IZC_RESTORE(table, slot, 4, 0); }
    }
    if (e->recent_size) for (uint32_t p = from; p < to; ++p) {
        const uint32_t key = izc_load32(src + p); uint32_t* const slot = (uint32_t*)e->recent.data + ((prefix || e->level < 10 - IZC_MIN_LEVEL ? key : key & 0xffffff) * 2654435761u >> (32 - e->triple_bits));
        if (restore) IZC_RESTORE(e->recent.data, slot, 4, e->table_size); else *slot = p;
    }
#undef IZC_RESTORE
}
// Long matches from further back than most tables remember become copy blocks. Both sides are found by what they contain: one position in 64
// is sampled, by its first eight bytes, and known by the hash of 32.
static uint32_t izc_sample(const uint8_t* p, uint32_t n, uint32_t* at) {
    uint32_t count = 0;
    for (uint32_t i = 0; i < n; i += 32) {
        uint32_t flags[8] = {0}; uint64_t words[4];  // Each of the four alignments has its byte.
        for (uint32_t o = 0; o < 4; ++o) { uint32_t x[8], y[8]; memcpy(x, p + i + o, 32); memcpy(y, p + i + o + 4, 32); for (uint32_t k = 0; k < 8; ++k) flags[k] |= (uint32_t)((x[k] * 2654435761u + y[k] * 3266489917u) >> 26 == 1) << 8 * o; }
        memcpy(words, flags, 32); for (uint32_t k = 0; k < 4; ++k) for (uint64_t w = words[k]; w; w &= w - 1) at[count++] = i + 8 * k + izc_trailing_zeros(w) / 8;
    }
    while (count && at[count - 1] >= n) --count;
    return count;
}
#if IZC_X86
IZC_WITH_AVX2 static uint32_t izc_sample_avx2(const uint8_t* p, uint32_t n, uint32_t* at) {
    uint32_t count = 0; const __m256i a = _mm256_set1_epi32((int32_t)2654435761u), b = _mm256_set1_epi32((int32_t)3266489917u), one = _mm256_set1_epi32(1);
    for (uint32_t i = 0; i < n; i += 32) {
        __m256i flags = _mm256_setzero_si256();
#define IZC_LOAD(k) _mm256_loadu_si256((const __m256i*)(p + i + (k)))
#define IZC_ALIGNMENT(o) flags = _mm256_or_si256(flags, _mm256_and_si256(_mm256_cmpeq_epi32(_mm256_srli_epi32(_mm256_add_epi32(_mm256_mullo_epi32(IZC_LOAD(o), a), _mm256_mullo_epi32(IZC_LOAD((o) + 4), b)), 26), one), _mm256_set1_epi32((int32_t)(255u << 8 * (o)))))
        IZC_ALIGNMENT(0); IZC_ALIGNMENT(1); IZC_ALIGNMENT(2); IZC_ALIGNMENT(3);
#undef IZC_ALIGNMENT
#undef IZC_LOAD
        for (uint32_t m = (uint32_t)_mm256_movemask_epi8(flags); m; m &= m - 1) at[count++] = i + izc_trailing_zeros(m);
    }
    while (count && at[count - 1] >= n) --count;
    return count;
}
#endif
typedef struct { uint32_t start, length, offset; } izc_copy;
// Enters [begin, stop) into the far table, and lists what to copy unless it is a dictionary's.
static izc_copy* izc_find_copies(izc_encoder* e, uint32_t begin, uint32_t stop, izc_copy* to) {
    const uint8_t* const src = e->source; const size_t end = (size_t)(e->end - src); izc_far* const table = (izc_far*)(void*)e->far_.data; uint32_t at[IZC_SAMPLED], anchor = begin; uint64_t hash[IZC_SAMPLED];
    for (uint32_t from = begin, n; from < stop && from + 136 <= end; from += n) {
        n = (uint32_t)izc_min(izc_min(stop - from, IZC_SAMPLED), (end - from - 72) & ~(size_t)63); uint32_t count;
#if IZC_X86
        if (e->cpu) count = izc_sample_avx2(src + from, n, at); else
#endif
        count = izc_sample(src + from, n, at);
        for (uint32_t k = 0; k < count; ++k) { uint64_t h = 0; for (uint32_t i = 0; i < 32; i += 8) h = (h ^ izc_load64(src + from + at[k] + i)) * IZC_P1, h ^= h >> 32; hash[k] = h * IZC_P1; IZC_PREFETCH(table + (hash[k] >> (64 - e->far_bits))); }
        for (uint32_t k = 0; k < count; ++k) {
            izc_far* const slot = table + (hash[k] >> (64 - e->far_bits)); const izc_far old = *slot; const uint32_t p = from + at[k], offset = p - old.at; if (old.at >= e->known) slot->at = p, slot->tag = (uint32_t)hash[k];
            if (!to || old.tag != (uint32_t)hash[k] || old.at >= p || offset >> IZC_NEAREST_COPY == 0 || offset > e->reach || p < anchor) continue;
            uint32_t back = 0; while (p - back > anchor && old.at > back && src[p - back - 1] == src[old.at - back - 1]) ++back;
            const uint32_t start = p - back, length = back + izc_prefix(src + p, src + old.at, stop - p); if (length < (e->entropy ? 256u : 128u)) continue;
            to->start = start; to->length = length; to++->offset = offset; anchor = start + length;
        }
    }
    return to;
}

// Enters [from, to), after which nothing is known.
static void izc_index(izc_encoder* e, uint32_t from, uint32_t to) {
    izc_forget_positions(e); if (to > from + 8) izc_visit_slots(e, from, to - 8, false);
    if (e->nodes) for (uint32_t next, skip = 0; from < to; from = next, skip = 0) next = (uint32_t)izc_min(to, from + IZC_SEGMENT), izc_collect_trees(e, e->source, from, next, to, &skip);
}
// Tables that know the dictionary's first n positions, which are the first in history. Most frames are short, so they put right what the one
// before changed; else all comes from the copy.
static bool izc_prime(izc_encoder* e, const izc_dictionary* d, uint32_t n) {
    const uint64_t key = (uint64_t)d->id << 32 | e->level << 24 | e->window_bits << 16 | e->far_bits << 8 | (uint32_t)e->entropy << 7 | e->hash_bits; const uint32_t near_ = n > e->window ? n - e->window : 0; const size_t links = e->nodes ? izc_links(e, n) * 8 : 0, tables = e->table_size + e->recent_size; uint8_t* const table = izc_aligned(e->table.data);
    if (e->primed != key || e->primed_size != n) {
        e->primed = 0; if (!izc_reserve(&e->kept, tables + links)) return false;
        izc_index(e, near_, n); if (e->far_bits) izc_find_copies(e, 0, n, NULL);
        memcpy(e->kept.data, table, e->table_size); if (e->recent_size) memcpy(e->kept.data + e->table_size, e->recent.data, e->recent_size);
        if (links) memcpy(e->kept.data + tables, e->links.data, links);
        e->primed = key; e->primed_size = n; return true;
    }
    if (e->used < tables / 64) izc_visit_slots(e, n > 32 ? n - 32 : 0, n + (uint32_t)e->used, true);
    else { memcpy(table, e->kept.data, e->table_size); if (e->recent_size) memcpy(e->recent.data, e->kept.data + e->table_size, e->recent_size); }
    if (links) memcpy(e->links.data, e->kept.data + tables, links);
    return true;
}
static void izc_lower(uint32_t* p, size_t n, uint32_t by, uint32_t low) { for (size_t i = 0; i < n; ++i) p[i] = (p[i] < low ? low : p[i]) - by; }
static void izc_lower_nodes(uint32_t* p, size_t n, uint32_t by) { for (size_t i = 0; i < n; ++i) p[i] = p[i] < by || p[i] == IZC_NO_NODE ? IZC_NO_NODE : p[i] - by; }
// Lowers all positions by a multiple of 2^24, which leaves alone those that are stored modulo that. Slots of direct tables are read before their
// distance is known, so none may stay below `low`, where history begins.
static void izc_move_positions(izc_encoder* e, uint32_t by, uint32_t low) {
    izc_lower((uint32_t*)(void*)izc_aligned(e->table.data), e->slots, by, low); if (!by) return;
    if (e->nodes) izc_lower_nodes((uint32_t*)(void*)izc_aligned(e->table.data), (size_t)1 << e->hash_bits, by), izc_lower_nodes((uint32_t*)e->links.data, 2 * izc_links(e, UINT32_MAX), by);
    if (e->far_bits) { izc_far* const f = (izc_far*)(void*)e->far_.data; for (size_t i = 0; i < (size_t)1 << e->far_bits; ++i) f[i].at = f[i].at == UINT32_MAX ? UINT32_MAX : f[i].at >= by ? f[i].at - by : f[i].at < e->known ? 0 : UINT32_MAX; e->known = e->known > by ? e->known - by : e->known > 0; e->primed = 0; }  // What is a dictionary's keeps its slot.
    if (e->recent_size) izc_lower((uint32_t*)e->recent.data, e->recent_size / 4, by, by);
    e->source += by; e->position -= by;
}
typedef uint32_t izc_matcher(izc_encoder*, const uint8_t*, uint32_t, uint32_t);
#define IZC_MATCHER(name, search, ...) IZC_NOINLINE uint32_t name(izc_encoder* e, const uint8_t* src, uint32_t begin, uint32_t n) { return search(e, src, begin, n, __VA_ARGS__); }
IZC_MATCHER(izc_matcher_a, izc_greedy, 8, 5, 0, 17, 1, false)
IZC_MATCHER(izc_matcher_b, izc_greedy, 8, 5, 0, 9, 1, false)
IZC_MATCHER(izc_matcher_c, izc_greedy, 8, 5, 0, 3, 1, false)
IZC_MATCHER(izc_matcher0, izc_greedy, 8, 5, 0, 1, 1, false)
IZC_MATCHER(izc_matcher1, izc_greedy, 7, 5, 0, 1, 1, false)
IZC_MATCHER(izc_matcher2, izc_greedy, 6, 6, 1, 1, 1, false)
IZC_MATCHER(izc_matcher3, izc_greedy, 5, 6, 2, 1, 2, false)
IZC_MATCHER(izc_matcher4, izc_greedy, 5, 6, 2, 1, 4, false)
IZC_MATCHER(izc_matcher5, izc_lazy, 1, 2, 8, false, 1, false, false)
IZC_MATCHER(izc_matcher6, izc_lazy, 1, 2, 24, false, 1, false, false)
IZC_MATCHER(izc_matcher7, izc_lazy, 1, 1, 24, true, 1, false, false)
IZC_MATCHER(izc_matcher8, izc_lazy, 2, 1, 32, true, 1, false, false)
IZC_MATCHER(izc_matcher9, izc_lazy, 2, 1, 48, true, 2, false, false)
#if IZC_X86
IZC_FLATTEN IZC_WITH_AVX512 IZC_MATCHER(izc_matcher9_avx512, izc_lazy, 2, 1, 48, true, 2, true, false)
#endif
IZC_MATCHER(izc_small_a, izc_greedy, 6, 5, 0, 17, 1, true)
IZC_MATCHER(izc_small_b, izc_greedy, 6, 5, 0, 9, 1, true)
IZC_MATCHER(izc_small_c, izc_greedy, 5, 5, 0, 1, 1, true)
IZC_MATCHER(izc_small0, izc_greedy, 5, 6, 1, 1, 1, true)
IZC_MATCHER(izc_small3, izc_greedy, 4 + e->entropy, 6, 2, 1, 2, true)
IZC_MATCHER(izc_small4, izc_greedy, 4 + e->entropy, 6, 2, 1, 4, true)
IZC_MATCHER(izc_small5, izc_lazy, 1, 1, 24, true, 1, false, true)
IZC_MATCHER(izc_small9, izc_lazy, 2, 1, 48, true, 2, false, true)
#undef IZC_MATCHER
static izc_matcher* const izc_matchers[] = {izc_matcher_a, izc_matcher_b, izc_matcher_c, izc_matcher0, izc_matcher1, izc_matcher2, izc_matcher3, izc_matcher4, izc_matcher5, izc_matcher6, izc_matcher7, izc_matcher8, izc_matcher9, izc_optimal, izc_optimal, izc_optimal};
static izc_matcher* const izc_small_matchers[] = {izc_small_a, izc_small_b, izc_small_c, izc_small0, izc_small0, izc_small0, izc_small3, izc_small4, izc_small5, izc_small5, izc_small9, izc_small9, izc_small9, izc_optimal, izc_optimal, izc_optimal};
// Huffman coding takes a third of the time at the fastest levels and recovers part of what longer strides lose, so there it gets those of the
// level below.
static uint32_t izc_run_matcher(izc_encoder* e, const uint8_t* src, uint32_t begin, uint32_t n) {
    if (e->tiny) return izc_small_matchers[e->level](e, src, begin, n);
#if IZC_X86
    if (e->cpu == 2 && e->level == 9 - IZC_MIN_LEVEL) return izc_matcher9_avx512(e, src, begin, n);
#endif
    return izc_matchers[e->level + (e->entropy && !e->level)](e, src, begin, n);
}

// `total` is what the tables are made for.
static izc_error izc_begin(izc_encoder* e, uint64_t size, uint64_t total, const izc_options* o) {
    const bool fast = o->level < 0; if (o->level < IZC_MIN_LEVEL || o->level > IZC_MAX_LEVEL || (uint32_t)o->entropy > IZC_FULL || (o->block && (o->block < 256 || o->block > IZC_BLOCK)) || (o->window && (o->window < IZC_MIN_WINDOW || o->window >= IZC_MAX_HISTORY)) || (size != IZC_UNKNOWN && size > INT64_MAX)) return IZC_MISUSE;
    e->level = (uint32_t)(o->level - IZC_MIN_LEVEL); e->entropy = o->entropy != IZC_NONE; e->grid = o->level < 4 ? 1u << 15 : 1u << 11;
    e->run = e->entropy ? 4096 : fast ? 1024 : o->level ? 640 : 160; e->coding = o->entropy == IZC_LIGHT ? .25f : o->level < 4 ? .08f : .04f; e->storing = fast ? .125f : .04f; e->nodes = izc_presets[e->level].nodes; e->passes = izc_presets[e->level].passes;
    // The declared window never exceeds the input, so small frames need small streaming buffers.
    const uint32_t usual = izc_presets[e->level].window, fits = izc_width(total - (total > 0));
    // Asked to reach further, or into a dictionary that is larger than the level's window, commands go as far as they can and copies
    // beyond: twice the size of a dictionary suffices for another version of it.
    const bool wide = o->window ? o->window > IZC_MAX_WINDOW : o->dictionary && o->dictionary->size >> usual, far_ = wide && fits > IZC_NEAREST_COPY; const uint32_t bits = wide ? IZC_MAX_WINDOW : o->window ? o->window : usual;
    e->window_bits = (uint32_t)izc_min(bits, fits > IZC_MIN_WINDOW ? fits : IZC_MIN_WINDOW); e->window = (1u << e->window_bits) - 1;
    const uint32_t reach = e->reach_bits = far_ ? (uint32_t)izc_min(o->window ? o->window : izc_min(izc_width(o->dictionary->size) + 1, IZC_MAX_HISTORY - 1), fits) : e->window_bits; e->far_bits = far_ ? reach - 6 : 0; e->reach = reach > IZC_MAX_WINDOW ? 1u << reach : e->window; e->known = 0; e->tiny = reach <= IZC_SMALL_WINDOW && !o->dictionary; e->extended = !e->entropy && (fast || e->tiny);
    e->block = (uint32_t)izc_min(o->block ? o->block : e->entropy ? IZC_BLOCK : 1u << 17, izc_largest(reach));
    if (far_ && !izc_reserve(&e->far_, sizeof(izc_far) << e->far_bits)) return IZC_MEMORY;
    // A block ends once it has 2048 commands more than one for every four bytes; one step adds as many at most. Slack absorbs whole-word stores.
    // Lanes have room for blocks twice as large as those worth coding.
    const size_t n = size < e->block ? (size_t)size : e->block, slack = 64, most = n / 4 + 2048, m = most + IZC_STEP + slack, kinds = e->entropy ? 4 : 1; e->lane_room = n / 6 + 64;
    if (!izc_reserve_sparse(&e->streams, (kinds + 6) * m + kinds / 4 * (n + slack) + n + slack) || (e->entropy && (!izc_reserve_sparse(&e->payload, IZC_LANES * e->lane_room + 5 * m + n + 8 * n / 2048 + 8192) || !izc_reserve(&e->parts, (n / e->grid + 2) * sizeof(izc_part)))) || !izc_size_tables(e, total)) return IZC_MEMORY;
    if (o->level >= 10) izc_reset_prices(&e->prices, e->entropy, e->tiny, e->coding), memset(&e->seen, 0, sizeof e->seen);
    izc_cursor* const b = &e->base; uint8_t* p = e->streams.data; memset(b, 0, sizeof *b);
    for (uint32_t k = 0; k < kinds; ++k) b->tokens[k] = p, p += m;
    b->classes = p; p += m; b->nears = p; p += 2 * m; b->fars = p; p += 3 * m; b->literals = p; b->subtracted = e->entropy ? n + slack : 0; b->most = (uint32_t)most;
    b->room = (uint32_t)n; b->longest = 96; b->repeat[0] = b->repeat[1] = IZC_LEAST(e->tiny); b->tiny = e->tiny; b->entropy = e->entropy; b->extended = e->extended;
    IZC_ASSERT(izc_sound(e, b)); e->at = *b; memcpy(e->saved, b->repeat, sizeof e->saved); e->stored = 0; e->full = false; e->fresh = true; e->stale = false; e->check = 0; e->factor = 1; e->checksum = o->checksum; e->left = size; e->dictionary = o->dictionary;
    if (e->entropy && !izc_first_books(e->books, e->dictionary, e->tiny, &e->common)) return IZC_MEMORY;
    if (o->level >= 10 && e->entropy && e->books[1].longest) izc_expect(e, e->books);
    e->threads = o->threads < IZC_MOST_THREADS ? o->threads : IZC_MOST_THREADS; e->job = 1u << (e->window_bits > IZC_JOB ? e->window_bits : IZC_JOB); e->overlap = e->job >> (o->level < 5 ? 3 : 2); e->running = false; if (e->threads < 2 || size <= e->job) e->job = 0;
    return IZC_OK;
}
static void izc_header(izc_encoder* e, uint64_t size) {
    const bool sized = size != IZC_UNKNOWN; const izc_dictionary* const d = e->dictionary; uint8_t head[IZC_HEADER] = {'I', 'Z', 'C', IZC_VERSION, (uint8_t)((e->reach_bits - IZC_MIN_WINDOW) | (sized ? IZC_SIZED : 0) | (e->checksum ? IZC_CHECKED : 0) | (d ? IZC_PRIMED : 0))}, *q = sized ? izc_put_varint(head + 5, size) : head + 5;
    if (d) izc_store32(q, d->id), q += 4;
    izc_emit(e, head, (size_t)(q - head));
}
// Encodes the next n bytes, at most a block's worth, with matches among all that came before.
static void izc_encode_chunk(izc_encoder* e, uint32_t n) {
    const uint32_t begin = e->position, stop = begin + n; uint32_t anchor = begin; e->begin = e->source + begin; e->position = stop;
    if (begin < 32) e->at.longest = 0;  // The slow path, since the first literals have nothing before them to differ from.
    if (n >= 8 && e->last - e->begin >= 64) anchor = izc_run_matcher(e, e->source, begin, stop);
    izc_finish(e, e->source + anchor, stop - anchor); izc_store(e);
}
static void izc_encode_range(izc_encoder* e, uint32_t stop, const izc_copy* c, const izc_copy* end) {
    while (e->position < stop) {
        const uint32_t next = c < end ? c->start : stop; if (e->position < next) { izc_encode_chunk(e, (uint32_t)izc_min(next - e->position, IZC_CHUNK)); continue; }
        e->begin = e->source + next; izc_repeat(e, c->length, c->offset); e->position += c++->length;
    }
}

// Jobs know what is right before them, but neither the repeats nor the code tables that the one before ends with, hence a restart. They share
// the input and nothing else, and are joined before the call returns.
typedef struct { const izc_copy *copies, *end; uint8_t* out; size_t size; uint64_t check, factor; izc_error error; } izc_job;
typedef struct { izc_encoder* e; izc_job* jobs; uint32_t bytes, count, next; } izc_batch;
typedef struct { izc_batch* batch; izc_encoder* encoder; } izc_worker;
static izc_error izc_run_job(const izc_batch* b, uint32_t i, izc_encoder* w) {
    const izc_encoder* const e = b->e; izc_job* const job = b->jobs + i; izc_options o = e->options; o.window = e->window_bits; o.threads = 0;
    const uint32_t begin = e->position + i * e->job, n = (uint32_t)izc_min(b->bytes - i * e->job, e->job); const size_t known = izc_min((size_t)(e->source + begin - e->start), e->window);
    IZC_TRY(izc_begin(w, e->job, e->job + e->overlap, &o)); w->source = e->source; w->start = e->start; w->end = e->end; w->last = e->last; w->position = begin; w->primed = 0; izc_index(w, begin - (uint32_t)izc_min(known, e->overlap), begin);
    const ptrdiff_t low = e->start - e->source; if (low > 0) izc_move_positions(w, 0, (uint32_t)low);  // The source may lie before address zero.
    w->out = job->out; w->limit = job->out + izc_bound(e->job); if (i || e->running) *w->out++ = IZC_REPEAT;
    izc_encode_range(w, begin + n, job->copies, job->end); job->size = (size_t)(w->out - job->out); job->check = w->check; job->factor = w->factor; return IZC_OK;
}
static void izc_work(izc_worker* w) { for (uint32_t i; (i = IZC_NEXT(&w->batch->next)) < w->batch->count;) w->batch->jobs[i].error = izc_run_job(w->batch, i, w->encoder); }
#if defined(IZC_NO_THREADS)
#elif defined(_WIN32)
static unsigned __stdcall izc_thread(void* w) { izc_work((izc_worker*)w); return 0; }
#else
static void* izc_thread(void* w) { izc_work((izc_worker*)w); return NULL; }
#endif
static izc_error izc_encode_jobs(izc_encoder* e, uint32_t n) {
    const uint32_t count = (n - 1) / e->job + 1, threads = (uint32_t)izc_min(e->threads, count); const size_t room = izc_bound(e->job); izc_worker workers[IZC_MOST_THREADS]; uint32_t started = 0;
    if (!e->crew && !(e->crew = (izc_encoder**)calloc(IZC_MOST_THREADS, sizeof *e->crew))) return IZC_MEMORY;
    if (!izc_reserve(&e->done, count * (sizeof(izc_job) + room)) || (e->far_bits && !izc_reserve(&e->copies, (n / 128 + 1) * sizeof(izc_copy)))) return IZC_MEMORY;
    izc_job* const jobs = (izc_job*)(void*)e->done.data; uint8_t* const out = e->done.data + count * sizeof *jobs; izc_copy* copy = (izc_copy*)(void*)e->copies.data; izc_batch batch = {e, jobs, n, count, 0};
    for (uint32_t i = 0; i < count; ++i) {
        jobs[i].out = out + i * room; jobs[i].copies = copy; const uint32_t begin = e->position + i * e->job, stop = e->position + (uint32_t)izc_min(n, (i + 1) * (uint64_t)e->job);
        if (e->far_bits) for (uint32_t at = begin; at < stop; at += IZC_CHUNK) copy = izc_find_copies(e, at, (uint32_t)izc_min(stop, at + IZC_CHUNK), copy);
        jobs[i].end = copy;
    }
    for (uint32_t t = 0; t < threads; ++t) { if (!e->crew[t] && !(e->crew[t] = izc_encoder_new())) return IZC_MEMORY; workers[t].batch = &batch; workers[t].encoder = e->crew[t]; }
#if defined(IZC_NO_THREADS)
    (void)started;
#elif defined(_WIN32)
    HANDLE handles[IZC_MOST_THREADS]; for (; started + 1 < threads && (handles[started] = (HANDLE)_beginthreadex(NULL, 0, izc_thread, workers + started + 1, 0, NULL)); ++started) {}
#else
    pthread_t handles[IZC_MOST_THREADS]; for (; started + 1 < threads && !pthread_create(handles + started, NULL, izc_thread, workers + started + 1); ++started) {}
#endif
    izc_work(workers);
#if defined(IZC_NO_THREADS)
#elif defined(_WIN32)
    while (started) WaitForSingleObject(handles[--started], INFINITE), CloseHandle(handles[started]);
#else
    while (started) pthread_join(handles[--started], NULL);
#endif
    for (uint32_t i = 0; i < count; ++i) { IZC_TRY(jobs[i].error); izc_emit(e, jobs[i].out, jobs[i].size); e->check = e->check * jobs[i].factor + jobs[i].check; }
    e->position += n; e->running = true; return IZC_OK;
}
static izc_error izc_encode_next(izc_encoder* e, uint32_t n) {
    if (e->position >> 31) { const uint32_t by = ((e->position >> 24) - ((e->reach >> 24) + !(e->reach >> 24))) << 24; const ptrdiff_t low = e->start - e->source; izc_move_positions(e, by, low > (ptrdiff_t)by ? (uint32_t)low : by); }
    if (e->job) return izc_encode_jobs(e, n);
    if (!e->far_bits) { izc_encode_chunk(e, n); return IZC_OK; }
    if (!izc_reserve(&e->copies, (IZC_BLOCK / 128 + 1) * sizeof(izc_copy))) return IZC_MEMORY;
    izc_copy* const copies = (izc_copy*)(void*)e->copies.data; const izc_copy* const end = izc_find_copies(e, e->position, e->position + n, copies); izc_encode_range(e, e->position + n, copies, end); return IZC_OK;
}
// How much goes into one call of that. Two jobs per thread even out their times.
static size_t izc_share(const izc_encoder* e) { return e->job ? (size_t)izc_min(2 * e->threads * (uint64_t)e->job, (size_t)1 << 30) : IZC_CHUNK; }
static void izc_end(izc_encoder* e, bool sized) { uint8_t tail[5] = {0}; izc_store32(tail + 1, (uint32_t)(e->check >> 32)); izc_emit(e, tail + sized, !sized + 4 * (size_t)e->checksum); }

// Streams collect input behind their history: a chunk, and enough after it for matchers to see as much as if all input were there.
enum { IZC_AHEAD_OF_CHUNK = 256, IZC_PADDING = 64 };
static izc_error izc_begin_stream(izc_encoder* e, uint64_t size, const izc_options* o) {
    // Tables for a dictionary are the same for all sizes below its own, so that they need not be made again.
    const izc_dictionary* const d = o->dictionary; const uint64_t before = d ? d->size : 0, total = size == IZC_UNKNOWN ? size : before + (size > before ? size : before);
    e->active = false; IZC_TRY(izc_begin(e, size, total, o)); const uint32_t n = (uint32_t)izc_min(before, e->reach); e->options = *o;
    if (!e->out) { if (!izc_reserve(&e->output, izc_bound(izc_share(e)))) return IZC_MEMORY; e->out = e->output.data; e->limit = e->out + e->output.size; }
    izc_header(e, size); e->padded = d || size <= 1u << IZC_SMALL_WINDOW;
    const size_t room = izc_share(e) + IZC_AHEAD_OF_CHUNK + IZC_PADDING, most = e->reach + izc_max((size_t)e->reach, (size_t)1 << 17), capacity = n + (size < most ? (size_t)size : most) + room;
    if (e->history.size < capacity) e->primed = 0;
    if (!izc_reserve(&e->history, capacity)) return IZC_MEMORY;
    e->source = e->start = e->end = e->history.data; e->position = n; e->end += n;
    if (!d || e->job) e->primed = 0;
    if (!d) izc_forget_positions(e);
    else { if (e->primed >> 32 != d->id || e->primed_size != n || e->job) memcpy(e->history.data, d->content + d->size - n, n); if (e->job) { izc_forget_positions(e); if (e->far_bits) izc_find_copies(e, 0, n, NULL); } else if (!izc_prime(e, d, n)) return IZC_MEMORY; e->known = n; }
    e->used = 0; e->active = true; return IZC_OK;
}
static izc_error izc_push_input(izc_encoder* e, const uint8_t* src, size_t size, izc_ending ending, izc_step* step) {
    const bool sized = e->left != IZC_UNKNOWN; if (!e->active || size > e->left) return IZC_MISUSE;
    uint8_t* const base = e->history.data; const uint8_t* const next = e->source + e->position; size_t have = (size_t)(e->end - next); const size_t share = izc_share(e), full = share + IZC_AHEAD_OF_CHUNK, take = izc_min(size, full - have);
    if ((size_t)(e->end - base) + take + IZC_PADDING > e->history.size) {
        // Matchers compare the eight bytes before a match at once.
        const uint8_t* const from = next - e->reach - 8; const size_t by = (size_t)(from - base); memmove(base, from, (size_t)(e->end - from)); e->source -= by; e->end -= by; izc_move_positions(e, 0, (uint32_t)(base - e->source)); e->primed = 0;
    }
    uint8_t* const to = base + (e->end - base); if (take) memcpy(to, src, take);
    e->end += take; e->last = e->end; have += take; step->read = take; if (sized) e->left -= take;
    const bool all = take == size, closing = all && ending != IZC_MORE; if (closing && ending == IZC_END && sized && e->left) return IZC_MISUSE;
    // The last bytes of small frames matter.
    if (closing && (ending == IZC_FLUSH || e->padded)) memset(to + take, 0, IZC_PADDING), e->last += IZC_PADDING;
    e->used = ending == IZC_FLUSH ? SIZE_MAX / 2 : e->used + take;  // Input that follows a flush changes the hashes right before it.
    const size_t n = have >= full || closing ? izc_min(have, share) : 0; if (n) IZC_TRY(izc_encode_next(e, (uint32_t)n));
    step->done = all && (closing ? have == n : have - n < full); if (step->done && ending == IZC_END) izc_end(e, sized), e->active = false;
    return IZC_OK;
}
static izc_error izc_encode_frame(izc_encoder* e, uint8_t* dst, size_t capacity, const uint8_t* src, size_t size, const izc_options* o) {
    if (izc_overlap(dst, capacity, src, size)) return IZC_MISUSE;
    e->out = dst; e->limit = dst + capacity;
    if (o->dictionary || size <= 1u << IZC_SMALL_WINDOW) {
        IZC_TRY(izc_begin_stream(e, size, o)); for (izc_step step = {0, 0, NULL, false, IZC_OK}; !step.done; src += step.read, size -= step.read) IZC_TRY(izc_push_input(e, src, size, IZC_END, &step));
        return e->full ? IZC_CAPACITY : IZC_OK;
    }
    e->active = false; e->position = 0; e->source = e->start = src; e->end = e->last = src + size; IZC_TRY(izc_begin(e, size, size, o)); izc_header(e, size); izc_forget_positions(e); e->primed = 0; e->options = *o; const size_t share = e->job ? (size_t)1 << 30 : IZC_CHUNK;
    for (size_t at = 0, n; at < size; at += n) IZC_TRY(izc_encode_next(e, (uint32_t)(n = izc_min(size - at, share))));
    izc_end(e, true); return e->full ? IZC_CAPACITY : IZC_OK;
}
// ---------------------------------------------------------------- Training

// Content is made of segments of the samples, each the best of its stretch, by how many samples have its strings of eight bytes. What one covers
// counts for nothing in the next. The best come last, where offsets are short.
typedef struct { size_t at, size; uint64_t score; } izc_segment;
static int izc_by_score(const void* a, const void* b) { const izc_segment *const x = (const izc_segment*)a, *const y = (const izc_segment*)b; return x->score != y->score ? (x->score > y->score ? 1 : -1) : x->at > y->at ? 1 : -1; }  // No two are equal, as sorts differ on those.
enum { IZC_GRAM = 8, IZC_GRAM_BITS = 20 };
IZC_INLINE uint32_t izc_gram(const uint8_t* p) { return (uint32_t)(izc_load64(p) * IZC_P1 >> (64 - IZC_GRAM_BITS)); }
static size_t izc_choose_content(uint8_t* dst, size_t capacity, const uint8_t* src, size_t size, const uint32_t* seen, uint32_t* left, uint16_t* inside, izc_segment* segments, size_t length) {
    const size_t stretches = capacity / length ? capacity / length : 1, stretch = size / stretches; size_t n = 0, total = 0; memcpy(left, seen, sizeof *left << IZC_GRAM_BITS); if (stretch < length + IZC_GRAM) return 0;
    for (size_t s = 0; s < stretches; ++s) {
        const size_t from = s * stretch, to = from + stretch - IZC_GRAM; izc_segment best = {0, length, 0}; uint64_t score = 0; size_t tail = from;
        for (size_t p = from; p < to; ++p) {
            const uint32_t g = izc_gram(src + p); if (!inside[g]++) score += left[g];
            if (p - tail > length - IZC_GRAM) { const uint32_t h = izc_gram(src + tail++); if (!--inside[h]) score -= left[h]; }
            if (score > best.score) best.score = score, best.at = tail;
        }
        for (; tail < to; ++tail) inside[izc_gram(src + tail)] = 0;
        if (!best.score) continue;
        for (size_t p = best.at; p + IZC_GRAM <= best.at + length; ++p) left[izc_gram(src + p)] = 0;
        segments[n++] = best;
    }
    qsort(segments, n, sizeof *segments, izc_by_score);
    for (size_t k = 0; k < n; ++k) memcpy(dst + total, src + segments[k].at, segments[k].size), total += segments[k].size;
    return total;
}
// Compresses every `step`th sample with the dictionary.
static size_t izc_try_dictionary(izc_encoder* e, const izc_dictionary* d, const uint8_t* src, const size_t* sizes, size_t count, size_t step, uint8_t* out, size_t room) {
    size_t total = 0; const izc_options o = {IZC_DEFAULT_LEVEL, IZC_FULL, 0, 0, false, d, 0};
    for (size_t i = 0; i < count; src += sizes[i++]) if (i % step == 0) { const izc_error error = izc_encode_frame(e, out, room, src, sizes[i], &o); total += error ? sizes[i] : (size_t)(e->out - out); }
    return total;
}
static size_t izc_make_dictionary(uint8_t* dst, size_t capacity, const uint8_t* src, const size_t* sizes, size_t count) {
    enum { tables = 4 + IZC_STREAMS * 129 }; size_t size = 0, largest = 0, best = 0, least = SIZE_MAX, result = 0; for (size_t i = 0; i < count; ++i) size += sizes[i], largest = sizes[i] > largest ? sizes[i] : largest;
    if (capacity < tables + 256 || size < 1024) return 0;
    const size_t grams = (size_t)1 << IZC_GRAM_BITS, room = izc_bound(largest), content = capacity - tables; izc_part tally[IZC_STREAMS]; memset(tally, 0, sizeof tally);
    uint32_t *const seen = (uint32_t*)calloc(3 * grams, 4), *const last = seen + grams, *const left = last + grams; uint16_t* const inside = (uint16_t*)calloc(grams, 2); izc_segment* const segments = (izc_segment*)malloc((content / 32 + 1) * sizeof *segments);
    uint8_t *const out = (uint8_t*)malloc(room), *const text = (uint8_t*)malloc(2 * content); izc_encoder* const e = (izc_encoder*)calloc(1, sizeof *e); if (e) e->cpu = izc_best_kernel()->cpu;
    if (seen && inside && segments && out && text && e) {
        // A string that only one sample has is no use to others.
        const uint8_t* p = src; for (size_t i = 0; i < count; p += sizes[i++]) for (size_t k = 0; k + IZC_GRAM <= sizes[i]; ++k) { const uint32_t g = izc_gram(p + k); if (last[g] != i + 1) { seen[g] += last[g] != 0; last[g] = (uint32_t)i + 1; } }
        for (size_t length = 32; length <= 2048; length *= 2) {
            const size_t n = izc_choose_content(text + content, content, src, size, seen, left, inside, segments, length); if (!n) continue;
            izc_dictionary* const d = izc_dictionary_new(text + content, n); if (!d) continue;
            const size_t bytes = izc_try_dictionary(e, d, src, sizes, count, 1 + count / 1000, out, room); izc_dictionary_free(d); if (bytes < least) least = bytes, best = n, memcpy(text, text + content, n);
        }
        izc_dictionary* const d = best ? izc_dictionary_new(text, best) : NULL;
        if (d) {
            e->tally = tally; izc_try_dictionary(e, d, src, sizes, count, 1 + count / 10000, out, room); uint8_t* q = dst; izc_store32(q, IZC_TRAINED); q += 4;
            for (uint32_t k = 0; k < IZC_STREAMS; ++k) {
                izc_code code; uint8_t nibble[257]; izc_plan_code(&code, tally[k].count); if (code.used < 2) { *q++ = 255; continue; }
                const uint32_t n = izc_length_nibbles(code.lengths, nibble); nibble[n] = 0; for (uint32_t i = 0; i < n; i += 2) *q++ = (uint8_t)(nibble[i] | nibble[i + 1] << 4);
            }
            memcpy(q, text, best); result = (size_t)(q - dst) + best; izc_dictionary_free(d);
        }
    }
    izc_encoder_free(e); free(text); free(out); free(segments); free(inside); free(seen); return result;
}
#if defined(__clang__)
#pragma STDC FP_CONTRACT DEFAULT
#elif defined(__OPTIMIZE__) && defined(__GNUC__)
#pragma GCC pop_options
#endif

// ---------------------------------------------------------------- API

#ifdef __cplusplus
extern "C" {
#endif

IZC_API const char* izc_error_text(izc_error error) {
    switch (error) {
        case IZC_OK: return "success";
        case IZC_CORRUPT: return "corrupt input";
        case IZC_TRUNCATED: return "input ends too early";
        case IZC_CAPACITY: return "output does not fit";
        case IZC_MEMORY: return "out of memory";
        case IZC_MISUSE: return "invalid arguments, or no reset after an error";
        case IZC_CHECKSUM: return "checksum does not match";
        case IZC_DICTIONARY: return "needs another dictionary";
        case IZC_NEWER: return "needs a newer version of IZC";
    }
    return "unknown error";
}

// Raw blocks bound every encoding: one header per chunk of incompressible input.
IZC_API size_t izc_bound(size_t size) { return size + 32 + (size / izc_min(IZC_CHUNK, 1 << 17) + 1) * 8; }  // What is stored as it is ends with its chunk.
IZC_API izc_encoder* izc_encoder_new(void) { izc_encoder* e = (izc_encoder*)calloc(1, sizeof *e); if (e) e->cpu = izc_best_kernel()->cpu; return e; }
IZC_API void izc_encoder_free(izc_encoder* e) {
    if (e && e->crew) for (uint32_t t = 0; t < IZC_MOST_THREADS; ++t) izc_encoder_free(e->crew[t]);
    if (e) free(e->streams.data), free(e->payload.data), free(e->parts.data), free(e->table.data), free(e->links.data), free(e->far_.data), free(e->recent.data), free(e->parse.data), free(e->matches.data), free(e->history.data), free(e->output.data), free(e->kept.data), free(e->copies.data), free(e->done.data), free(e->crew), izc_dictionary_free(e->common), free(e);
}
IZC_API izc_result izc_encoder_run(izc_encoder* e, void* dst, size_t capacity, const void* src, size_t size, izc_options options) {
    izc_result r = {0, 0, IZC_OK}; r.error = izc_encode_frame(e, (uint8_t*)dst, capacity, (const uint8_t*)src, size, &options); if (!r.error) r.read = size, r.written = (size_t)(e->out - (uint8_t*)dst);
    return r;
}
IZC_API izc_error izc_encoder_begin(izc_encoder* e, uint64_t size, izc_options options) {
    e->out = NULL; e->headed = true; return izc_begin_stream(e, size, &options);
}
IZC_API izc_step izc_encoder_push(izc_encoder* e, const void* src, size_t size, izc_ending ending) {
    izc_step step = {0, 0, NULL, false, IZC_OK}; if (!e->headed) e->out = e->output.data;
    e->headed = false; step.error = izc_push_input(e, (const uint8_t*)src, size, ending, &step); if (step.error) e->active = false; else step.output = e->output.data, step.size = (size_t)(e->out - e->output.data);
    return step;
}
IZC_API izc_result izc_compress(void* dst, size_t capacity, const void* src, size_t size, izc_options options) {
    izc_encoder* const e = izc_encoder_new(); izc_result r = {0, 0, IZC_MEMORY}; if (e) r = izc_encoder_run(e, dst, capacity, src, size, options); izc_encoder_free(e); return r;
}

IZC_API izc_dictionary* izc_dictionary_new(const void* data, size_t size) {
    izc_dictionary* const d = (izc_dictionary*)calloc(1, sizeof *d); if (!d) return NULL;
    if (!(d->data = (uint8_t*)malloc(size + 1))) { free(d); return NULL; }
    if (size) memcpy(d->data, data, size);
    // A trained dictionary has code tables before its content; a stream without one has 255 there.
    d->content = d->data; d->size = size;
    if (size > 4 && izc_load32(d->data) == IZC_TRAINED) {
        izc_input in = {d->data + 4, d->data + size};
        for (uint32_t k = 0; k < IZC_STREAMS; ++k) {
            izc_codebook* const b = d->books + k; if (izc_left(&in) && *in.p == 255) { ++in.p; continue; }
            if (izc_read_lengths(&in, b)) { izc_dictionary_free(d); return NULL; }
            (b->longest <= 9 ? izc_table9 : izc_table11)(d->tables[k], b->lengths); izc_make_symbols(d->symbols[k], b->lengths); b->table = d->tables[k]; b->symbols = d->symbols[k];
        }
        d->content = in.p; d->size = izc_left(&in);
    }
    d->id = (uint32_t)((size > 240 ? izc_hash_long(d->data, size, izc_stripe) : izc_hash_short(d->data, size)) >> 32); if (!d->id) d->id = 1;
    return d;
}
IZC_API void izc_dictionary_free(izc_dictionary* d) { if (d) free(d->data), free(d); }
IZC_API uint32_t izc_dictionary_id(const izc_dictionary* d) { return d->id; }

IZC_API size_t izc_train(void* dst, size_t capacity, const void* samples, const size_t* sizes, size_t count) { return izc_make_dictionary((uint8_t*)dst, capacity, (const uint8_t*)samples, sizes, count); }

IZC_API izc_error izc_inspect(const void* src, size_t size, izc_info* info) { izc_input in = {(const uint8_t*)src, (const uint8_t*)src + size}; return izc_read_frame(&in, info); }

IZC_API izc_decoder* izc_decoder_new(void) { izc_decoder* d = (izc_decoder*)calloc(1, sizeof *d); if (d) d->kernel = izc_best_kernel(), d->widest = 27; return d; }

IZC_API izc_result izc_decoder_run(izc_decoder* d, void* dst, size_t capacity, const void* src, size_t size) {
    izc_input in = {(const uint8_t*)src, (const uint8_t*)src + size}; izc_result r = {0, 0, IZC_OK};
    r.error = izc_decode_frame(d, (uint8_t*)dst, capacity, &in, &r.written); if (!r.error) r.read = (size_t)(in.p - (const uint8_t*)src);
    return r;
}
IZC_API izc_result izc_decompress(void* dst, size_t capacity, const void* src, size_t size) {
    izc_decoder* const d = izc_decoder_new(); izc_result r = {0, 0, IZC_MEMORY}; if (d) r = izc_decoder_run(d, dst, capacity, src, size); izc_decoder_free(d); return r;
}

IZC_API void izc_decoder_free(izc_decoder* d) { if (d) izc_free_history(d), free(d->scratch.data), free(d->pending.data), izc_dictionary_free(d->common), free(d); }

IZC_API void izc_decoder_use(izc_decoder* d, const izc_dictionary* dictionary) { d->dictionary = dictionary; d->primed = 0; }
IZC_API void izc_decoder_allow(izc_decoder* d, uint32_t window) { d->widest = window; }
IZC_API void izc_decoder_reset(izc_decoder* d) { izc_restart(d); }

IZC_API izc_step izc_decoder_push(izc_decoder* d, const void* src, size_t size) {
    izc_input in = {(const uint8_t*)src, (const uint8_t*)src + size}; izc_step step = {0, 0, NULL, false, IZC_OK};
    step.error = izc_push(d, &in, &step); if (step.error) d->stage = IZC_FAILED;
    step.read = (size_t)(in.p - (const uint8_t*)src); step.done = d->stage == IZC_DONE; return step;
}

#ifdef __cplusplus
}
#endif
#endif
