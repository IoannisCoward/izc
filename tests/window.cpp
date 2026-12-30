// Matches at, just within and just beyond the reach of every window up to the largest, 2^30: what is found, what is not, and histories that slide.
#include "test.hpp"
#include <map>

struct Maker {
    std::mt19937_64 random; uint64_t below(uint64_t n) { return random() % n; }
    // Unique bytes, copied later from an exact distance, between noise and runs. Tables forget nothing in runs, so there the lowest levels find
    // far matches too.
    Data operator()(uint32_t bits, size_t size) {
        Data out; out.reserve(size + 8); std::map<size_t, std::pair<size_t, size_t>> due; const size_t window = size_t(1) << bits, commands = size_t(1) << std::min(bits, 24u);
        auto noise = [&](size_t n) { const size_t at = out.size(); out.resize(at + n + 8); for (size_t i = 0; i < n; i += 8) { const uint64_t x = random(); std::memcpy(&out[at + i], &x, 8); } out.resize(at + n); };
        while (out.size() < size) {
            while (!due.empty() && due.begin()->first < out.size()) due.erase(due.begin());
            const size_t gap = std::min(due.empty() ? size : due.begin()->first, size) - out.size();
            if (!gap) { const auto [distance, n] = due.begin()->second; due.erase(due.begin()); for (size_t i = 0, k = std::min(n, size - out.size()); i < k; ++i) out.push_back(out[out.size() - distance]); continue; }
            const size_t at = out.size(), n = std::min<size_t>(gap, 20 + below(below(3) ? 200 : 6000)); noise(n);
            if (at + n < size) { const size_t edge = below(2) ? window : commands, distance = below(3) ? edge - 1 + below(2) : below(3) ? edge + below(68) - 34 : below(2) ? edge - below(edge / 8) : 1 + (window >> below(bits)) + below(1000); if (at + distance > out.size()) due[at + distance] = {distance, n}; }
            const size_t left = std::min(due.empty() ? size : due.begin()->first, size) - out.size(), rest = std::min<size_t>(left, below(1 + (window >> (4 + below(6))))); if (below(5)) out.insert(out.end(), rest, uint8_t(random())); else noise(std::min<size_t>(rest, 1 << 20));
        }
        return out;
    }
};

// The farthest that commands of raw blocks and copy blocks reach.
static std::pair<uint64_t, uint64_t> farthest(View frame) {
    izc_input in{frame.data(), frame.data() + frame.size()}; izc_info info; require(!izc_read_frame(&in, &info), "frame"); uint64_t left = info.size, command = 0, copy = 0; const bool tiny = info.window <= 16;
    while (left) {
        izc_block b; require(!izc_read_block(&in, left, info.window, &b), "block"); left -= b.bytes; if (b.mode == IZC_REPEAT) copy = std::max<uint64_t>(copy, b.distance);
        const uint8_t* p = izc_take(&in, b.mode == IZC_RAW ? b.bytes : b.mode == IZC_REPEAT ? 0 : b.payload); require(p, "payload"); if (b.mode != IZC_LZ) continue;
        uint32_t count[4]; require(izc_count_classes(p, b.commands, count), "classes"); p += izc_class_bytes(b.commands);
        for (uint32_t i = 0; i < count[IZC_FAR]; ++i, p += tiny ? 2 : 3) command = std::max<uint64_t>(command, IZC_BIAS(tiny) - izc_far_code(p, tiny));
    }
    return {command, copy};
}

// window LEVEL [BITS [SEED]]
int main(int argc, char** argv) { return run([&] {
    const int32_t level = argc > 1 ? std::stoi(argv[1]) : 6; const uint32_t only = argc > 2 ? uint32_t(std::stoi(argv[2])) : 0; const uint64_t seed = argc > 3 ? std::stoull(argv[3]) : 1;
    for (uint32_t bits = only ? only : 10; bits <= (only ? only : level < 10 ? 25 : 22); ++bits) {
        Maker make{std::mt19937_64(seed * 100 + bits)}; const size_t window = size_t(1) << bits, size = std::max<size_t>(2 * window + window / 4 + (3u << 20), 700'000); const Data data = make(bits, size);
        const CompressOptions options{.level = level, .entropy = bits > 25 || bits % 2 ? Entropy::Off : Entropy::On, .windowBits = bits, .checksum = bits % 3 == 0}; const std::string where = "level " + std::to_string(level) + " window " + std::to_string(bits) + " seed " + std::to_string(seed);
        {
            const Bytes frame = compress(data, options); Data out(size); Decoder decoder; require(decoder.decompress(frame, out).written == size && out == data, where);
            const auto [command, copy] = farthest(frame); const uint64_t reach = uint64_t(1) << std::min(bits, 24u);
            require(command < reach && copy <= window, "too far: " + where); if (bits > 24) require(copy == window, "farthest copy " + std::to_string(copy) + " " + where);
            // Trees enter a segment's positions in any order, over the oldest.
            if (bits < 25 && options.entropy == Entropy::Off) require(command == reach - 1 || (level > 10 && command > reach / 8 * 7) || (level < 0 && bits > 19), "farthest command " + std::to_string(command) + " " + where);
        }
        Bytes noise(3u << 20); for (auto& x : noise) x = uint8_t(make.random() >> 56); require(decompress(compress(noise, options)) == noise, "noise " + where);  // Within its bound.
        // Of unknown size, so that the history slides, and compared as it goes.
        StreamCompressor pipe(options); StreamDecoder back; izc_decoder_allow(back.get(), IZC_MAX_HISTORY); size_t sent = 0, seen = 0;
        for (bool done = false; !done;) {
            const size_t n = std::min<size_t>(size - sent, 1 + make.below(window)); const bool last = sent + n == size; auto s = pipe.push(View(data).subspan(sent, n), last ? Ending::End : make.below(4) ? Ending::More : Ending::Flush); sent += s.read; done = last && s.done;
            for (View rest = s.output;;) { auto d = back.push(rest); rest = rest.subspan(d.read); require(d.output.size() <= size - seen && std::ranges::equal(d.output, View(data).subspan(seen, d.output.size())), "stream " + where); seen += d.output.size(); if (d.done || (rest.empty() && d.output.empty())) break; }
        }
        require(seen == size, "stream size " + where);
    }
}); }
