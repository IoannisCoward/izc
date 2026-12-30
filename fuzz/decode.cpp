#include "../tests/test.hpp"
#include "dictionary.hpp"

// Any input: every kernel and the stream decoder agree on acceptance and output.
extern "C" int LLVMFuzzerTestOneInput(const uint8_t* data, size_t size) {
    View src(data, size); izc_info info; if (izc_inspect(data, size, &info) || info.window > 27 || (info.size != IZC_UNKNOWN && info.size > 4u << 20)) return 0;
    const size_t bytes = info.size == IZC_UNKNOWN ? 1u << 20 : size_t(info.size);
    static StreamDecoder streaming; static Decoder decoder; static std::mt19937 random; std::optional<Data> first; bool compared = false;
    decoder.use(&dictionary()); streaming.use(&dictionary());
    for (auto [name, kernel] : kernels()) {
        decoder.get()->kernel = streaming.get()->kernel = kernel; std::optional<Data> direct(bytes), streamed; size_t read = size;
        try { const auto r = decoder.decompress(src, *direct); read = r.read; direct->resize(r.written); } catch (const Error& e) { if (e.code == IZC_CAPACITY) return 0; direct.reset(); }
        if (compared && direct != first) __builtin_trap();
        first = direct; compared = true;
        (void)rejects([&] { streamed = stream(streaming, src.first(read), size ? data[size - 1] * 64u : 0u, random); });
        if (streamed != direct) __builtin_trap();
    }
    return 0;
}
