// Everything the encoder writes decodes to its input, within its bound, at every boundary size and every level, or the one given.
#include "test.hpp"

static std::vector<std::pair<std::string, Data>> corpora() {
    std::mt19937 random(7); std::vector<std::pair<std::string, Data>> all; auto add = [&](std::string name, Data d) { all.emplace_back(std::move(name), std::move(d)); };
    for (uint32_t n : {0, 1, 2, 7, 8, 31, 32, 33, 47, 48, 49, 63, 64, 65, 100, 255, 256, 257, 1000}) { Data zero(n), noise(n), text(n); for (uint32_t i = 0; i < n; ++i) noise[i] = uint8_t(random()), text[i] = uint8_t("the cat sat on a mat, then ran "[i % 31]); auto s = std::to_string(n); add("zero" + s, zero); add("noise" + s, noise); add("text" + s, text); }
    Data words; std::vector<std::string> dictionary; for (int i = 0; i < 3000; ++i) { std::string w; for (uint32_t k = 2 + random() % 9; k--;) w += char('a' + random() % 26); dictionary.push_back(w); }
    while (words.size() < 700'000) { uint32_t r = uint32_t(random() % 3000); auto& w = dictionary[r * uint64_t(r) / 3000]; words.insert(words.end(), w.begin(), w.end()); words.push_back(' '); }
    add("words", words);
    Data records; for (uint32_t i = 0; i < 40'000; ++i) for (uint32_t x : {i, uint32_t(random() % 100), uint32_t(i / 7 * 3)}) for (int k = 0; k < 4; ++k) records.push_back(uint8_t(x >> 8 * k));
    add("records", records);
    Data mixed; while (mixed.size() < 2'500'000) switch (random() % 5) {
        case 0: mixed.insert(mixed.end(), random() % 3000, uint8_t(random())); break;
        case 1: for (uint32_t n = random() % 5000; n--;) mixed.push_back(uint8_t(random())); break;
        case 2: for (uint32_t n = random() % 5000, p = 1 + random() % 40; n--;) mixed.push_back(mixed.size() < p ? 1 : mixed[mixed.size() - p]); break;
        default: { size_t n = std::min<size_t>(random() % 20000, words.size()), at = random() % (words.size() - n + 1); mixed.insert(mixed.end(), words.begin() + ptrdiff_t(at), words.begin() + ptrdiff_t(at + n)); }
    }
    add("mixed", mixed);
    // What no file is made of. Samples of a few bytes, of which one is noise, take the most commands.
    for (uint32_t width : {2, 3, 4}) for (uint32_t n : {20'000, 65'000, 300'000}) { Data samples(n); uint8_t rest[4] = {}; for (uint32_t i = 0; i < n; ++i) { if (i % width == 0 || i % (24 * width) < width) rest[i % width] = uint8_t(random()); samples[i] = rest[i % width]; } add("samples" + std::to_string(width) + "x" + std::to_string(n), samples); }
    const uint32_t n = 1'200'000; Data byte(n, 7), noise(n), pair(n), bits(n), rare(n), counter(n);
    for (uint32_t i = 0; i < n; ++i) noise[i] = uint8_t(random()), pair[i] = i & 1, bits[i] = random() & 1, rare[i] = random() % 50 ? 0 : uint8_t(random()), counter[i] = uint8_t(i / 4 >> 8 * (i % 4));
    add("byte", byte); add("noise", noise); add("pair", pair); add("bits", bits); add("rare", rare); add("counter", counter);
    return all;
}

int main(int argc, char** argv) { return run([&] {
    auto all = corpora(); std::mt19937 random(3); StreamDecoder streaming; StreamCompressor encoding; Decoder direct;
    const int32_t only = argc > 1 ? std::stoi(argv[1]) : maxLevel + 1;
    for (int32_t level = minLevel; level <= maxLevel; ++level) if (only > maxLevel || level == only) for (auto entropy : {Entropy::Off, Entropy::Light, Entropy::On}) for (uint32_t block : {256u, 5000u, uint32_t(IZC_BLOCK)}) for (uint32_t window : {0u, 10u, 16u}) {
        if (window && block == 5000) continue;
        const CompressOptions options{.level = level, .entropy = entropy, .windowBits = window, .blockBytes = block, .checksum = block != 5000}; Compressor compressor(options);
        for (auto& [name, data] : all) {
            std::string where = name + " level " + std::to_string(level) + " entropy " + std::to_string(int(entropy)) + " block " + std::to_string(block) + " window " + std::to_string(window);
            Guarded src{View(data)}, dst(compressBound(data.size())); compressor.get()->cpu = level < 9 ? 0 : random() % (izc_best_kernel()->cpu + 1); auto e = compressor.compress(src.bytes, dst.bytes); require(e.read == data.size() && e.written <= dst.bytes.size(), "encode " + where);
            Guarded frame{View(dst.bytes.first(e.written))}, out(data.size()); auto d = direct.decompress(frame.bytes, out.bytes);
            require(d.read == e.written && d.written == data.size() && std::ranges::equal(out.bytes, data), "decode " + where);
            require(stream(streaming, frame.bytes, random() % 2 ? 0 : 20000, random) == data, "stream " + where);
            // Streams write the same as long as nobody flushes.
            const bool sized = random() % 4; const uint32_t flushes = random() % 3 ? 0 : 1 + random() % 8; const auto streamed = stream(encoding, options, data, sized, data.size() < 2000 ? 1 + random() % 300 : random() % 3 ? 200'000 : 0, flushes, random);
            if (sized && !flushes) require(std::ranges::equal(streamed, frame.bytes), "streams differ " + where); else require(std::ranges::equal(decompress(streamed), data), "streamed " + where);
            // The fastest levels rather store what they can hardly compress.
            if (data.size() > 600'000 && name != "noise" && name != "bits" && name != "counter" && block > 5000 && window != 10 && (level >= 0 || (name == "mixed" && !window))) require(e.written * 3 < data.size() * 2, "ratio " + where);
        }
    }
    Data text(100'000, 'x'); for (auto& x : text) x = uint8_t('a' + random() % 4); auto frame = compress(text);
    require(std::ranges::equal(decompress(frame), text) && inspect(frame).size == text.size(), "owned"); require(frame == compress(text), "deterministic");
    for (int32_t level = 9; level <= maxLevel; ++level) if (only > maxLevel || level == only) for (auto entropy : {Entropy::Off, Entropy::On}) {
        std::optional<Bytes> first; for (uint32_t cpu = 0; cpu <= izc_best_kernel()->cpu; ++cpu) for (auto& [name, data] : all) if (name == "mixed") { Compressor c({.level = level, .entropy = entropy}); c.get()->cpu = cpu; Bytes out(compressBound(data.size())); out.resize(c.compress(data, out).written); if (!first) first = out; require(*first == out, "processors differ at level " + std::to_string(level)); }
    }
    Data tiny(frame.size() - 1); require(rejects([&] { compress(text, tiny); }), "output capacity"); require(rejects([&] { compress(text, std::span(text)); }), "overlap");
    const Data claim{'I', 'Z', 'C', 1, 42, 128, 128, 128, 128, 128, 128, 128, 128, 64, 0}; try { decompress(claim); require(false, "a claim of 2^62 bytes"); } catch (const Error& e) { require(e.code == IZC_TRUNCATED, "a claim of 2^62 bytes"); }
    for (CompressOptions bad : {CompressOptions{.level = 13}, CompressOptions{.level = -4}, CompressOptions{.windowBits = 9}, CompressOptions{.windowBits = 31}, CompressOptions{.blockBytes = 255}, CompressOptions{.blockBytes = IZC_BLOCK + 1}}) require(rejects([&] { compress(text, bad); }), "options");
}); }
