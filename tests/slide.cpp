// Streams of far more than an encoder keeps, so that history slides away from under what its tables remember.
#include "test.hpp"

int main(int argc, char** argv) { return run([&] {
    // Lines of a log: every table slot is contested, and rows fill with candidates from everywhere. A pseudo-random fifth is noise.
    std::mt19937 random(7); std::string lines; while (lines.size() < 6'000'000) { lines += "Dec 29 19:" + std::to_string(10 + lines.size() % 50) + " host service[" + std::to_string(random() % 900) + "]: request " + std::to_string(random()) + " finished in " + std::to_string(random() % 100) + " ms\n"; if (random() % 40 == 0) for (int i = 0; i < 600; ++i) lines += char(random()); }
    const View data(reinterpret_cast<const uint8_t*>(lines.data()), lines.size()); Decoder decoder;
    for (int32_t level = -3; level <= 12; ++level) for (uint32_t threads : {1, 3}) {
        if (argc > 1 && level != std::stoi(argv[1])) continue;
        const int rounds = level < 11 ? 10 : 7; const std::string where = "level " + std::to_string(level) + ", threads " + std::to_string(threads);
        StreamCompressor pipe(CompressOptions{.level = level, .entropy = level % 2 ? Entropy::Off : Entropy::On, .checksum = true, .threads = threads}); Bytes sent;
        izc_encoder* const e = pipe.get(); const izc_buffer own = e->history; Guarded low(own.size, 1 << 24); e->history.data = low.bytes.data(); e->source = e->start = e->end = e->history.data;
        for (int k = 0; k < rounds; ++k) { View rest(data); for (bool done = false; !done;) { auto s = pipe.push(rest, k + 1 == rounds ? Ending::End : Ending::More); done = s.done; rest = rest.subspan(s.read); sent.insert(sent.end(), s.output.begin(), s.output.end()); } }
        e->history = own; Data all(rounds * data.size()); require(decoder.decompress(sent, all).written == all.size(), where); for (int k = 0; k < rounds; ++k) require(std::ranges::equal(View(all).subspan(size_t(k) * data.size(), data.size()), data), where);
    }
}); }
