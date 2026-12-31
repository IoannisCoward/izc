// Frames past 2 and 4 GiB: matcher restarts, also of threads, 64-bit sizes and long copy blocks.
#include "test.hpp"

struct Mapping {
    size_t size; uint8_t* data;
    explicit Mapping(size_t n) : size(n), data(static_cast<uint8_t*>(mmap(nullptr, n, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS | MAP_NORESERVE, -1, 0))) { require(data != MAP_FAILED, "mapping"); }
    Mapping(const Mapping&) = delete;
    ~Mapping() { munmap(data, size); }
};

int main(int argc, char** argv) { return run([&] {
    const size_t bytes = (size_t(1) << 31) + (3u << 20) + 65; Mapping input(bytes), packed(compressBound(bytes)), output(bytes);
    for (size_t i = 0; i < bytes; ++i) input.data[i] = uint8_t(i);
    std::mt19937 random(1); auto scramble = [&](size_t at) { for (size_t i = 0; i < 1u << 20; ++i) input.data[at + i] = i > 2000 && i / 16 & 1 ? input.data[at + i - 1024] : uint8_t(random() % 17); };
    scramble(0); scramble((size_t(1) << 31) - (1u << 19));  // Across the restart.
    for (int32_t level : {-3, 0, 4, 9, 10, 11}) for (auto entropy : {Entropy::Off, Entropy::On}) for (uint32_t window : {0, 28}) for (uint32_t threads : {1, 2}) {
        if ((argc > 1 && level != std::stoi(argv[1])) || (window && level % 9) || (threads > 1 && (window || level > 9))) continue;
        const CompressOptions options{.level = level, .entropy = entropy, .windowBits = window, .threads = threads};
        size_t n = compress(View(input.data, bytes), {packed.data, packed.size}, options).written; View frame(packed.data, n);
        require(decompress(frame, {output.data, bytes}).read == n && !std::memcmp(input.data, output.data, bytes), "direct");
        StreamDecoder s; izc_decoder_allow(s.get(), 28); size_t at = 0; for (bool done = false; !done;) { auto x = s.push(frame); frame = frame.subspan(x.read); require(!std::memcmp(x.output.data(), input.data + at, x.output.size()), "stream"); at += x.output.size(); done = x.done; } require(at == bytes && frame.empty(), "stream size");
        StreamCompressor c(options, bytes); size_t same = 0; for (View rest(input.data, bytes); same < n;) { auto x = c.push(rest, Ending::End); rest = rest.subspan(x.read); require(!std::memcmp(x.output.data(), packed.data + same, x.output.size()), "stream differs"); same += x.output.size(); }
        std::cout << "level " << level << " entropy " << int(entropy) << " window " << window << " threads " << threads << ": " << n << " bytes" << std::endl;
    }
    if (argc > 1 && std::stoi(argv[1])) return;
    // Six GiB of one byte.
    Data frame{'I', 'Z', 'C', IZC_VERSION, 0x20}; auto put = [&](uint64_t x) { uint8_t b[10]; frame.insert(frame.end(), b, izc_put_varint(b, x)); }; const uint64_t copy = 1u << 17, total = 49152 * copy + 1; put(total); put(1 << 2); frame.push_back('x');
    for (int i = 0; i < 49152; ++i) { put(copy << 2 | 1); put(1); }
    StreamDecoder s; View rest(frame); uint64_t at = 0; for (bool done = false; !done;) { auto x = s.push(rest); rest = rest.subspan(x.read); at += x.output.size(); done = x.done; } require(at == total, "copy frame");
}); }
