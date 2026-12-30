// Long matches beyond the reach of commands: found, copied from no further than declared, the same from streams, and in dictionaries.
#include "test.hpp"

int main() { return run([] {
    std::mt19937 random(29); const size_t piece = 3'000'000, pieces = 14; auto noise = [&](size_t n) { Data d(n + 8); for (size_t i = 0; i < n; i += 8) { const uint64_t x = (uint64_t(random()) << 32 | random()) & 0x1f1f3f1f0f3f1f3f; std::memcpy(&d[i], &x, 8); } d.resize(n); return d; };
    // Pieces of noise, then edited copies of them in other places and orders, some within reach of commands and some not.
    Data data; std::vector<Data> known; for (size_t i = 0; i < pieces; ++i) known.push_back(noise(piece + random() % 1000)), data.insert(data.end(), known[i].begin(), known[i].end());
    for (size_t i = 0; i < 2 * pieces; ++i) { Data copy = known[random() % pieces]; for (int k = 0; k < 40; ++k) { const size_t at = random() % (copy.size() - 500); if (k % 2) copy[at] ^= 1; else copy.erase(copy.begin() + ptrdiff_t(at), copy.begin() + ptrdiff_t(at + random() % 300)); } data.insert(data.end(), copy.begin(), copy.end()); }
    size_t plain = 0; Data out(data.size()); Decoder decoder; StreamDecoder streaming; izc_decoder_allow(streaming.get(), 30);
    for (auto [level, entropy] : {std::pair{-3, Entropy::Off}, {0, Entropy::Off}, {3, Entropy::On}, {6, Entropy::On}}) for (uint32_t window : {0, 25, 27, 30}) {
        const CompressOptions options{.level = level, .entropy = entropy, .windowBits = window, .checksum = window == 25}; const std::string where = std::to_string(level) + " window " + std::to_string(window);
        const auto frame = compress(data, options); require(decoder.decompress(frame, out).written == data.size() && out == data, "decode " + where); require(inspect(frame).window == std::min(window ? window : level < 2 ? 20u : level < 5 ? 21u : 22u, 27u), "window " + where);
        if (!window) plain = frame.size(); else require(frame.size() * 5 < plain * (window > 26 ? 2 : 4), "no gain " + where + ": " + std::to_string(frame.size()) + " of " + std::to_string(plain));
        require(stream(streaming, frame, 100'000, random) == data, "stream decode " + where);
        // Of known and unknown size; the latter slides its history, and flushes.
        for (bool sized : {true, false}) {
            StreamCompressor pipe(options, sized ? data.size() : IZC_UNKNOWN); Bytes sent; View rest(data);
            for (bool done = false; !done;) { const size_t n = std::min<size_t>(rest.size(), 1 + random() % 5'000'000); auto s = pipe.push(rest.first(n), n == rest.size() ? Ending::End : !sized && random() % 4 == 0 ? Ending::Flush : Ending::More); done = s.done && n == rest.size(); rest = rest.subspan(s.read); sent.insert(sent.end(), s.output.begin(), s.output.end()); }
            if (sized) require(sent == frame, "stream differs " + where); else require(stream(streaming, sent, 0, random) == data, "unsized " + where);
        }
    }
    // An older version as a dictionary, larger than any window of commands.
    const View all(data); const Dictionary old(all.first(pieces * piece)); const Data next(data.end() - ptrdiff_t(2 * piece), data.end()); decoder.use(&old); streaming.use(&old); out.resize(next.size());
    for (int32_t level : {-3, 0, 4, 6, 10, 11}) {
        Compressor used({.level = level, .entropy = Entropy::On, .dictionary = &old}); const auto frame = compress(next, {.level = level, .entropy = Entropy::On, .dictionary = &old}); const std::string where = "patch at level " + std::to_string(level);
        require(frame.size() * 100 < next.size(), where + ": " + std::to_string(frame.size())); require(decoder.decompress(frame, out).written == next.size() && out == next, where); require(stream(streaming, frame, 0, random) == next, "streamed " + where);
        Bytes again(compressBound(next.size())); for (View m : {View(next).first(5000), View(next), View(next).last(100'000), View(next)}) { again.resize(compressBound(m.size())); again.resize(used.compress(m, again).written); } require(again == frame, "history shows in " + where);
    }
}); }
