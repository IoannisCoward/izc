// Frames with dictionaries decode to their input whatever came before them, do not depend on it, and gain from it.
#include "test.hpp"
#include <optional>

int main(int argc, char** argv) { return run([&] {
    std::mt19937 random(17); std::vector<std::string> words; for (int i = 0; i < 2000; ++i) { std::string w; for (uint32_t k = 2 + random() % 9; k--;) w += char('a' + random() % 26); words.push_back(w); }
    auto text = [&](size_t n) { Data d; while (d.size() < n) { const uint32_t r = random() % 2000; auto& w = words[r * uint64_t(r) / 2000]; d.insert(d.end(), w.begin(), w.end()); d.push_back(random() % 20 ? ' ' : uint8_t(random())); } d.resize(n); return d; };
    std::vector<Data> messages; for (int i = 0; i < 40; ++i) messages.push_back(text(random() % (i % 8 ? 5000 : 40)));
    messages.push_back(text(300'000)); messages.push_back(text(1'300'000));
    Data samples; std::vector<size_t> sizes; for (int i = 0; i < 3000; ++i) { const Data m = text(random() % 1000); samples.insert(samples.end(), m.begin(), m.end()); sizes.push_back(m.size()); }
    const Bytes trained = train(samples, sizes, 20'000); require(trained.size() > 10'000 && trained.size() <= 20'000 && trained == train(samples, sizes, 20'000), "training"); require(rejects([&] { train({}, {}); }), "nothing to learn from");
    for (int i = 0; i < 3000; ++i) { Bytes bad = trained; if (i % 4) bad[4 + random() % 300] ^= uint8_t(1u << random() % 8); else bad.resize(4 + random() % 300); std::optional<Dictionary> d; if (rejects([&] { d.emplace(bad); })) continue;
        const Data m = text(500); Data out(500); Decoder decoder; decoder.use(&*d); decoder.decompress(compress(m, {.dictionary = &*d}), out); require(out == m, "damaged dictionary"); }
    for (size_t bytes : {0, 1, 5, 40, 3000, 100'000, 5'000'000}) {  // 1 stands for the trained one.
        if (argc > 1 && bytes != std::stoull(argv[1])) continue;
        const Data plain = text(bytes); const Dictionary dictionary(bytes == 1 ? View(trained) : View(plain)); Decoder decoder; decoder.use(&dictionary); StreamDecoder streaming; streaming.use(&dictionary);
        for (int32_t level = minLevel; level <= maxLevel; ++level) for (auto entropy : {Entropy::Off, Entropy::On}) {
            if (bytes > 1'000'000 && level % 3) continue;
            const CompressOptions options{.level = level, .entropy = entropy, .checksum = level % 2 == 0, .dictionary = &dictionary}; Compressor used(options); StreamCompressor pipe; size_t with = 0, without = 0;
            for (int i = 0; i < 60; ++i) {
                const Data& m = messages[i < 50 ? random() % 40 : i % 10 ? random() % 41 : 41]; const std::string where = std::to_string(bytes) + " level " + std::to_string(level) + " message " + std::to_string(i);
                Bytes frame(compressBound(m.size())); frame.resize(used.compress(m, frame).written);
                if (i % 10 == 0) require(frame == compress(m, options), "history shows " + where);
                Guarded in{View(frame)}, out(m.size()); require(decoder.decompress(in.bytes, out.bytes).written == m.size() && std::ranges::equal(out.bytes, m), "decode " + where);
                require(stream(streaming, in.bytes, random() % 2 ? 0 : 700, random) == m, "stream " + where);
                if (i % 7 == 0) {
                    pipe.reset(options); Bytes sent; size_t at = 0;
                    while (at < m.size() || sent.empty()) { const size_t n = std::min<size_t>(m.size() - at, 1 + random() % 3000); View rest(m.data() + at, n); at += n; for (bool done = false; !done;) { auto s = pipe.push(rest, at == m.size() ? Ending::End : Ending::Flush); rest = rest.subspan(s.read); sent.insert(sent.end(), s.output.begin(), s.output.end()); done = s.done; } }
                    require(stream(streaming, sent, 0, random) == m, "flushed " + where);
                }
                if (m.size() < 5000) with += frame.size(), without += compress(m, {.level = level, .entropy = entropy}).size();
                if (i == 0) { Data bad(frame.begin(), frame.end()); for (int k = 0; k < 200; ++k) { bad[random() % bad.size()] ^= uint8_t(1u << random() % 8); (void)rejects([&] { Guarded b{View(bad)}; decoder.decompress(b.bytes, out.bytes); }); } }
            }
            if ((bytes == 1 || bytes == 100'000) && level >= 0) require(with * 10 < without * 9, "no gain at level " + std::to_string(level) + ": " + std::to_string(with) + " of " + std::to_string(without));
        }
    }
    if (argc < 2 || !std::stoull(argv[1])) {  // Frames that fill the decoder's history, in turn with others.
        const Dictionary dictionary(text(100'000)); StreamDecoder streaming; streaming.use(&dictionary); const Data large = text(9'000'000);
        for (size_t n : {9'000'000, 3000, 8'300'000, 5'000'000, 8'288'576, 700, 9'000'000}) { const View m = View(large).first(n); require(std::ranges::equal(stream(streaming, compress(m, CompressOptions{.level = 1, .dictionary = &dictionary}), 0, random), m), "after another, " + std::to_string(n)); }
    }
    const Dictionary one(text(1000)), other(text(1000)); const auto frame = compress(messages[41], {.dictionary = &one}); Decoder decoder; Data out(messages[41].size());
    require(inspect(frame).dictionary == one.id() && rejects([&] { decoder.decompress(frame, out); }), "missing dictionary"); decoder.use(&other); require(rejects([&] { decoder.decompress(frame, out); }), "wrong dictionary");
}); }
