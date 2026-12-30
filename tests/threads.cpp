// Jobs on any number of threads, from inputs that arrive in any pieces, write the same bytes, and those decode.
#include "test.hpp"

int main(int argc, char** argv) { return run([&] {
    std::mt19937 random(31); Data data(23'000'001); for (size_t i = 0; i < data.size(); ++i) { const size_t back = 40 + (i >> 14) * 2654435761u % 9'000'000; data[i] = i > back && random() % 24 ? data[i - back] : uint8_t(random() % 60); }
    const Dictionary tiny(View(data).subspan(5'000'000, 70'000)), large(View(data).first(9'000'000)); Data out(data.size()); Decoder decoder; StreamDecoder streaming;
    for (int32_t level : {-3, 0, 4, 6, 9, 10, 11}) for (int shape = 0; shape < 4; ++shape) {
        if (argc > 1 && level != std::stoi(argv[1])) continue;
        const Dictionary* const dictionary = shape == 1 ? &tiny : shape == 2 ? &large : nullptr; decoder.use(dictionary); streaming.use(dictionary); const View input = level > 9 ? View(data).first(9'500'000) : View(data);
        CompressOptions options{.level = level, .entropy = Entropy(shape == 3 ? 0 : 2), .windowBits = shape == 3 ? 25u : 0, .checksum = shape != 1, .dictionary = dictionary, .threads = 2}; const std::string where = "level " + std::to_string(level) + " shape " + std::to_string(shape);
        const auto frame = compress(input, options); require(decoder.decompress(frame, out).written == input.size() && std::ranges::equal(input, View(out).first(input.size())), "decode " + where); require(std::ranges::equal(stream(streaming, frame, 60'000, random), input), "stream decode " + where);
        auto single = options; single.threads = 1; require(frame.size() < compress(input, single).size() * 1.15 + 1000, "size " + where);
        options.threads = 5; Compressor used(options); Bytes again(compressBound(input.size())); used.compress(input.first(4'500'000), again); again.resize(used.compress(input, again).written); require(again == frame, "threads differ " + where);
        for (int kind = 0; kind < 3; ++kind) {  // Sized, unsized, flushed.
            options.threads = 2 + random() % 4; StreamCompressor pipe(options, kind ? IZC_UNKNOWN : input.size()); Bytes sent; View rest = input;
            for (bool done = false; !done;) { const size_t n = std::min<size_t>(rest.size(), 1 + random() % 6'000'000); auto s = pipe.push(rest.first(n), n == rest.size() ? Ending::End : kind == 2 && random() % 2 ? Ending::Flush : Ending::More); done = s.done && n == rest.size(); rest = rest.subspan(s.read); sent.insert(sent.end(), s.output.begin(), s.output.end()); }
            if (!kind) require(sent == frame, "stream differs " + where); else require(std::ranges::equal(stream(streaming, sent, 0, random), input), "unsized " + where);
        }
    }
    // Restarts where none is due are harmless; one cannot replace an end.
    Bytes frame = compress(View(data).first(1000), CompressOptions{}); frame.insert(frame.begin() + 7, 300, uint8_t(1)); require(decompress(frame) == Bytes(data.begin(), data.begin() + 1000), "restarts"); frame.resize(300); require(rejects([&] { decompress(frame); }), "only restarts");
}); }
