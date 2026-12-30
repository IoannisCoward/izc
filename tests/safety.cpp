// Corrupt input never touches memory outside its spans, and every decoder and kernel agrees on what it means.
#include "test.hpp"

static void compare(View frame, size_t capacity, StreamDecoder& streaming, std::mt19937& random, const std::string& where) {
    Guarded in(frame); std::optional<Data> expected; bool first = true;
    for (auto [name, kernel] : kernels()) {
        std::optional<Data> direct, streamed; Guarded out(capacity); bool oversized = false;  // Streams have no capacity, but limit the history.
         Decoder decoder; decoder.get()->kernel = streaming.get()->kernel = kernel;
        try { auto r = decoder.decompress(in.bytes, out.bytes); direct.emplace(out.bytes.begin(), out.bytes.begin() + ptrdiff_t(r.written)); } catch (const Error& e) { oversized = e.code == IZC_CAPACITY; }
        oversized |= frame.size() > 4 && (frame[4] & 31) > 17;
        if (!oversized) {
            size_t read = 0; if (direct) { Guarded again(capacity); read = decoder.decompress(in.bytes, again.bytes).read; }
            try { streamed = stream(streaming, direct ? in.bytes.first(read) : in.bytes, random() % 2 ? 0 : 3000, random); } catch (const std::runtime_error&) {}
            require(streamed == direct, "stream disagrees: " + where + " " + name);
        }
        if (!first) require(direct == expected, "kernel disagrees: " + where + " " + name);
        expected = std::move(direct); first = false;
    }
}

int main() { return run([] {
    std::mt19937 random(11); StreamDecoder streaming; Data data; const std::string text = "compression is the art of describing data with less data; ";
    while (data.size() < 60'000) { if (random() % 4) for (uint32_t n = random() % 60, at = random() % text.size(); n--;) data.push_back(uint8_t(text[(at + n) % text.size()])); else for (uint32_t n = random() % 30; n--;) data.push_back(uint8_t(random())); }
    data.insert(data.end(), 5000, 0);
    std::vector<Bytes> frames; for (int32_t level : {-3, 0, 5, 9}) for (auto entropy : {Entropy::Off, Entropy::Light, Entropy::On}) for (uint32_t block : {300u, 20'000u}) for (size_t size : {size_t(400), data.size()}) frames.push_back(compress(View(data).first(size), {.level = level, .entropy = entropy, .windowBits = 12, .blockBytes = block, .checksum = block == 300}));
    for (size_t f = 0; f < frames.size(); ++f) {
        View frame = frames[f]; size_t bytes = size_t(inspect(frame).size);
        for (uint32_t i = 0; i < 60; ++i) { size_t n = random() % frame.size(); Guarded in(frame.first(n)), out(bytes); require(rejects([&] { Decoder().decompress(in.bytes, out.bytes); }) && rejects([&] { stream(streaming, in.bytes, 1000, random); }), "truncation accepted"); }
        if (bytes) { Guarded out(bytes - 1); require(rejects([&] { Decoder().decompress(frame, out.bytes); }), "short output accepted"); }
        for (uint32_t i = 0; i < 1500; ++i) {
            Data bad(frame.begin(), frame.end());
            for (uint32_t k = 1 + random() % 3; k--;) {
                size_t at = random() % (random() % 3 ? bad.size() : std::min<size_t>(bad.size(), 40));
                switch (random() % 4) { case 0: bad[at] ^= uint8_t(1u << random() % 8); break; case 1: bad[at] = uint8_t(random()); break; case 2: bad.insert(bad.begin() + ptrdiff_t(at), uint8_t(random())); break; default: if (bad.size() > 5) bad.erase(bad.begin() + ptrdiff_t(at)); }
            }
            compare(bad, bytes, streaming, random, "frame " + std::to_string(f) + " mutation " + std::to_string(i));
        }
    }
    // Header rules.
    auto frame = [](std::initializer_list<int> tail, int descriptor = 0x20, int version = IZC_VERSION) { Data d{'I', 'Z', 'C', uint8_t(version), uint8_t(descriptor)}; for (int x : tail) d.push_back(uint8_t(x)); return d; };
    require(decompress(frame({0})).empty(), "empty frame"); require(decompress(frame({3, 3 << 2, 'a', 'b', 'c'})) == Bytes{'a', 'b', 'c'}, "raw frame"); require(decompress(frame({5, 1 << 2, 'a', 4 << 2 | 1, 1})) == Bytes(5, 'a'), "overlapping copy block");
    for (auto& bad : {frame({0}, 0x20, IZC_VERSION - 1), frame({0, 0, 0, 0, 1}, 0x60), frame({1, 0, 0, 0, 5}, 0xa0), frame({}, 0), frame({1}, 0), frame({1}), frame({1, 0}), frame({1, 2 << 2, 'a', 'b'}), frame({2, 1 << 2, 'a', 1 << 2 | 1, 0}), frame({2, 1 << 2, 'a', 1 << 2 | 1, 2}), frame({1, 1 << 2 | 1, 1}), frame({0x80, 0}), frame({1, 0x84, 0, 'a'}), frame({1, 1 << 2 | 2, 2, 2, 0, 1}), frame({1, 1 << 2 | 2, 2, 3, 0, 1})}) require(rejects([&] { decompress(bad); }), "invalid header accepted");
    for (auto& newer : {frame({0}, 0x20, IZC_VERSION + 1), frame({0}, 0x20, 255), frame({0}, 0x20 | 22), frame({0}, 31), frame({1, 2}), frame({1, 3}), frame({2}, 0), frame({1 << 2, 'a', 3}, 0)}) {
        uint8_t out[8]; izc_decoder* const d = izc_decoder_new(); size_t at = 0; izc_step s; do { s = izc_decoder_push(d, newer.data() + at, 1); at += s.read; } while (!s.error && !s.done && at < newer.size()); izc_decoder_free(d);
        require(s.error == IZC_NEWER && izc_decompress(out, sizeof out, newer.data(), newer.size()).error == IZC_NEWER, "newer frame not recognized");
    }
    require(decompress(frame({0}, 0)).empty() && decompress(frame({1 << 2, 'a', 0}, 0)) == Bytes{'a'} && decompress(frame({0, 0, 0, 0, 0}, 0x60)).empty(), "unknown size and checksum");
    const Data skippable{0x5a, 0x2a, 0x4d, 0x18, 3, 0, 0, 0, 'I', 'Z', 'C'}; require(Decoder().decompress(skippable, {}).read == 11 && stream(streaming, skippable, 1, random).empty() && rejects([&] { decompress(View(skippable).first(10)); }), "skippable frame");
    // After a failure the stream demands a reset, then works.
    StreamDecoder s; require(rejects([&] { s.push(frame({1, 0})); }) && rejects([&] { s.push({}); }), "failed stream usable"); require(stream(s, frames[1], 100, random) == data, "stream reset");
}); }
