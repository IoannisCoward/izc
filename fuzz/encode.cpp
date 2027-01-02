#define IZC_IMPLEMENTATION
#define IZC_ASSERT(x) ((x) ? (void)0 : __builtin_trap())
#define IZC_JOB 16
#define IZC_CHUNK (1 << 15)
#include "dictionary.hpp"
#include <algorithm>

// Input is a program that writes data, so that few bytes make enough of it for histories to slide and threads to have jobs.
static std::vector<uint8_t> generate(std::span<const uint8_t> code, size_t size, size_t window) {
    std::vector<uint8_t> out; out.reserve(size + 70000); uint32_t state = 1; size_t at = 0; auto next = [&] { return code[at++ % code.size()]; };
    while (out.size() < size) {
        const uint32_t op = next(), n = next() + 1u;
        if (op < 64) for (uint32_t i = 0; i < n % 40 + 1; ++i) out.push_back(next());
        else if (op < 176 && !out.empty()) {  // A copy: near, far or very far, with changes now and then.
            const size_t back = 1 + (next() + 256u * next() * (op & 1) + 65536u * (op & 2 ? next() % 32 : 0)) % out.size(); const uint32_t length = op & 4 ? n * (op & 8 ? 256 : 8) : n % 24 + 1, change = op & 16 ? 2 + next() : 0;
            for (uint32_t i = 0; i < length; ++i) out.push_back(uint8_t(out[out.size() - back] + (change && i % change == 0)));
        } else if (op < 200 && out.size() > window) {  // One from as far as commands reach, or almost, over the ends of chunks.
            const size_t back = window - next() % 10; for (uint32_t i = 0; i < n * 64; ++i) out.push_back(out[out.size() - back]);
        } else if (op < 212) {  // Samples of a few bytes, of which one is noise: they take the most commands.
            const uint32_t width = 2 + op % 3; uint8_t rest[4] = {}; for (uint32_t i = 0; i < n * 256; ++i) { state = state * 1664525 + 1013904223; if (i % width == 0 || i % (24 * width) < width) rest[i % width] = uint8_t(state >> 24); out.push_back(rest[i % width]); }
        } else for (uint32_t i = 0; i < n * (op & 1 ? 64 : 4); ++i) state = state * 1664525 + op + 1013904223, out.push_back(uint8_t((state >> 24) % (op % 3 * 90 + 3)));
    }
    out.resize(size); return out;
}
static void check(bool ok) { if (!ok) __builtin_trap(); }

// The first bytes choose options; everything round-trips within its bound.
extern "C" int LLVMFuzzerTestOneInput(const uint8_t* input, size_t length) {
    if (length < 6) return 0;
    const int32_t level = izc::minLevel + input[0] % 16; const std::span<const uint8_t> code(input + 5, length - 5);
    const izc::CompressOptions options{.level = level, .entropy = izc::Entropy(input[0] / 16 % 3), .windowBits = input[1] & 2 ? 10u + input[1] / 4 % 15 : 0, .blockBytes = input[2] ? 256 + 257u * input[2] : 0u, .checksum = bool(input[1] & 1), .dictionary = input[1] & 128 ? &dictionary() : nullptr, .threads = input[3] % 4u};
    // Either as it is, or as much as a program makes of it.
    const std::vector<uint8_t> data = input[3] & 4 ? std::vector<uint8_t>(code.begin(), code.end()) : generate(code, (256u + input[3]) << input[4] % (level < 10 ? 12 : 10), size_t(1) << (options.windowBits ? options.windowBits : 17)); const size_t size = data.size();
    static izc::Decoder decoder; decoder.use(&dictionary()); std::vector<uint8_t> out(size);
    auto frame = izc::compress(data, options);
    check(decoder.decompress(frame, out).written == size && out == data && frame.size() <= izc::compressBound(size));
    // In pieces, some flushed, of an unknown size.
    static izc::StreamCompressor stream; stream.reset(options); std::vector<uint8_t> streamed; const size_t piece = 1 + size / (1 + input[2] % 16u); size_t at = 0;
    do {
        std::span<const uint8_t> rest(data.data() + at, std::min(piece, size - at)); at += rest.size(); const auto ending = at == size ? izc::Ending::End : data[at] & 1 ? izc::Ending::Flush : izc::Ending::More;
        for (bool done = false; !done;) { auto s = stream.push(rest, ending); rest = rest.subspan(s.read); streamed.insert(streamed.end(), s.output.begin(), s.output.end()); done = s.done; }
    } while (at < size);
    std::ranges::fill(out, uint8_t(0)); check(decoder.decompress(streamed, out).written == size && out == data);
    static izc::StreamDecoder pieces; pieces.reset(); pieces.use(&dictionary()); at = 0; std::span<const uint8_t> rest(streamed);
    for (bool done = false; !done;) { auto s = pieces.push(rest.first(std::min<size_t>(rest.size(), 1 + input[4] * 97u))); rest = rest.subspan(s.read); check(s.output.size() <= size - at && std::ranges::equal(s.output, std::span(data).subspan(at, s.output.size()))); at += s.output.size(); done = s.done; }
    check(at == size && rest.empty()); return 0;
}
