// The C++20 face of izc.h: spans, owned buffers and exceptions. One source of the program still has to define IZC_IMPLEMENTATION before including
// izc.h, or link the library.
#pragma once
#include "izc.h"
#include <memory>
#include <new>
#include <span>
#include <stdexcept>
#include <string>
#include <utility>
#include <vector>

namespace izc {

inline constexpr int32_t minLevel = IZC_MIN_LEVEL, maxLevel = IZC_MAX_LEVEL, defaultLevel = IZC_DEFAULT_LEVEL;
enum class Entropy { Off = IZC_NONE, Light = IZC_LIGHT, On = IZC_FULL };
struct Error : std::runtime_error { izc_error code; explicit Error(izc_error e) : runtime_error(std::string("IZC: ") + izc_error_text(e)), code(e) {} };
namespace detail { template<auto F> struct Free { void operator()(auto* p) const { F(p); } }; }
// Any bytes that both sides know, or what `train` makes of samples. It copies them, and any number of threads can share it.
class Dictionary {
    std::unique_ptr<izc_dictionary, detail::Free<izc_dictionary_free>> dictionary_;
public:
    explicit Dictionary(std::span<const uint8_t> data) : dictionary_(izc_dictionary_new(data.data(), data.size())) { if (!dictionary_) throw Error(IZC_DICTIONARY); }
    const izc_dictionary* get() const { return dictionary_.get(); }
    uint32_t id() const { return izc_dictionary_id(get()); }
};
struct CompressOptions {
    int32_t level = defaultLevel; Entropy entropy = Entropy::Off; uint32_t windowBits = 0, blockBytes = 0; bool checksum = false; const Dictionary* dictionary = nullptr; uint32_t threads = 0;  // As in izc_options.
    operator izc_options() const { return {level, izc_entropy(entropy), windowBits, blockBytes, checksum, dictionary ? dictionary->get() : nullptr, threads}; }
};

namespace detail {
inline void check(izc_error e) { if (e) throw Error(e); }
template<class T> T* made(T* p) { if (!p) throw std::bad_alloc(); return p; }
// Default-initializes elements that a vector would otherwise zero.
template<class T> struct Uninitialized : std::allocator<T> {
    template<class U> struct rebind { using other = Uninitialized<U>; };
    Uninitialized() = default;
    template<class U> Uninitialized(const Uninitialized<U>&) noexcept {}
    template<class U> void construct(U* p) noexcept { ::new (static_cast<void*>(p)) U; }
    template<class U, class... A> void construct(U* p, A&&... a) { ::new (static_cast<void*>(p)) U(std::forward<A>(a)...); }
};
}
using Bytes = std::vector<uint8_t, detail::Uninitialized<uint8_t>>; using View = std::span<const uint8_t>;

struct Result { size_t read, written; };

inline size_t compressBound(size_t bytes) { return izc_bound(bytes); }
using Info = izc_info;
inline Info inspect(View frame) { Info f; detail::check(izc_inspect(frame.data(), frame.size(), &f)); return f; }

// Contexts keep their memory from one frame to the next. Each is for one thread at a time.
class Compressor {
    std::unique_ptr<izc_encoder, detail::Free<izc_encoder_free>> encoder_{detail::made(izc_encoder_new())}; izc_options options_;
public:
    explicit Compressor(const CompressOptions& options = {}) : options_(options) {}
    izc_encoder* get() { return encoder_.get(); }
    Result compress(View src, std::span<uint8_t> dst) { auto r = izc_encoder_run(get(), dst.data(), dst.size(), src.data(), src.size(), options_); detail::check(r.error); return {r.read, r.written}; }
};
class Decoder {
    std::unique_ptr<izc_decoder, detail::Free<izc_decoder_free>> decoder_{detail::made(izc_decoder_new())};
public:
    izc_decoder* get() { return decoder_.get(); }
    void use(const Dictionary* dictionary) { izc_decoder_use(get(), dictionary ? dictionary->get() : nullptr); }  // For frames that name it.
    Result decompress(View src, std::span<uint8_t> dst) { auto r = izc_decoder_run(get(), dst.data(), dst.size(), src.data(), src.size()); detail::check(r.error); return {r.read, r.written}; }
};
// Both streams: push pieces of any size, repeating with what was not read until `done`. Output stays valid until the next push.
struct Step { size_t read; View output; bool done; };
enum class Ending { More = IZC_MORE, Flush = IZC_FLUSH, End = IZC_END };
class StreamCompressor : Compressor {
public:
    using Compressor::get;
    explicit StreamCompressor(const CompressOptions& options = {}, uint64_t size = IZC_UNKNOWN) { reset(options, size); }
    Step push(View src, Ending ending = Ending::More) { auto s = izc_encoder_push(get(), src.data(), src.size(), izc_ending(ending)); detail::check(s.error); return {s.read, {s.output, s.size}, s.done}; }
    void reset(const CompressOptions& options = {}, uint64_t size = IZC_UNKNOWN) { detail::check(izc_encoder_begin(get(), size, options)); }
};
// Done at the end of the frame. Reset to start a new one, or after an exception.
class StreamDecoder : Decoder {
public:
    using Decoder::use;
    using Decoder::get;
    Step push(View src) { auto s = izc_decoder_push(get(), src.data(), src.size()); detail::check(s.error); return {s.read, {s.output, s.size}, s.done}; }
    void reset() { izc_decoder_reset(get()); }
};

inline Bytes train(View samples, std::span<const size_t> sizes, size_t capacity = 100 << 10) {
    Bytes out(capacity); out.resize(izc_train(out.data(), capacity, samples.data(), sizes.data(), sizes.size())); if (out.empty()) throw Error(IZC_MISUSE); return out;
}
inline Result compress(View src, std::span<uint8_t> dst, const CompressOptions& options = {}) { return Compressor(options).compress(src, dst); }
inline Bytes compress(View src, const CompressOptions& options = {}) { Bytes out(compressBound(src.size())); out.resize(compress(src, out, options).written); return out; }
inline Result decompress(View src, std::span<uint8_t> dst) { return Decoder().decompress(src, dst); }
// No block has more than 2^20 bytes: a frame that claims more than that for each of its own is not worth the memory.
inline Bytes decompress(View src) {
    Bytes out; const auto size = inspect(src).size; if (size != IZC_UNKNOWN) { if (size >> 20 > src.size()) throw Error(IZC_TRUNCATED); out.resize(size); decompress(src, out); return out; }
    StreamDecoder stream; for (bool done = false; !done;) { const auto s = stream.push(src); if (src.empty() && !s.done && s.output.empty()) throw Error(IZC_TRUNCATED); out.insert(out.end(), s.output.begin(), s.output.end()); src = src.subspan(s.read); done = s.done; }
    return out;
}

}
