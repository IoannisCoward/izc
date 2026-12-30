// Random valid frames, most of them unlike anything the encoder writes, against a naive decoder written from FORMAT.md.
#include "test.hpp"

inline void putVarint(Data& out, uint64_t x) { uint8_t b[10]; out.insert(out.end(), b, izc_put_varint(b, x)); }
struct Generator {
    std::mt19937 random; uint32_t windowBits, largest; uint64_t window; Data frame, out; uint32_t rep[2]{0xffffff, 0xffffff};
    uint32_t below(uint32_t n) { return uint32_t(random() % n); }

    izc_writer writer; std::array<izc_code, 12> books{}; std::array<bool, 12> known{};
    void entropy(Data& to, const Data& from, uint32_t book) {
        for (size_t at = 0; at < from.size();) {
            size_t n = std::min<size_t>(from.size() - at, below(3) ? from.size() : 1 + below(uint32_t(from.size()))); std::array<uint32_t, 256> count{}; for (size_t i = 0; i < n; ++i) ++count[from[at + i]];
            izc_code code; izc_plan_code(&code, count.data()); bool again = known[book] && code.used > 1; for (uint32_t s = 0; s < 256; ++s) again &= !count[s] || books[book].lengths[s]; if (again) code = books[book]; if (code.used > 1) known[book] = true, books[book] = code; const bool coded = code.used > 1; if (coded) code.bytes = 0; const size_t end = to.size(); to.resize(end + n + n / 8 + 256); to.resize(size_t(izc_write_unit(to.data() + end, &writer, from.data() + at, uint32_t(n), &code, again, at + n == from.size() && below(4)) - to.data())); at += n;
        }
    }
    void lz(uint32_t commands, uint32_t style) {
        const bool coded = below(2), subtract = coded && below(2), extended = !coded && below(2); const bool tiny = windowBits <= 16; const uint32_t least = tiny ? 1 : 32, bias = (1u << 24) + least - 1, wide = tiny ? 1 : 2; const uint32_t mask = (1u << 24) - uint32_t(window);
        Data classes((commands + 3) / 4), tokens[4], literals, fars, nears; const size_t start = out.size(); uint32_t alphabet = 1 + below(256);
        for (uint32_t i = 0; i < commands; ++i) {
            uint32_t count = style == 1 ? below(2) : style == 2 ? 7 : below(8), length = style == 1 ? 31 - below(3) : style == 2 ? below(3) : below(32), kind = below(4);
            if (out.size() - start + 38 > largest) { commands = i; classes.resize((i + 3) / 4); break; }
            const size_t previous = std::max<size_t>(bias - (rep[0] | mask), 16);
            auto copy = [&](uint32_t n) { while (n--) { uint8_t x = uint8_t(below(alphabet)); literals.push_back(x); out.push_back(uint8_t(x + (subtract && previous <= out.size() ? out[out.size() - previous] : 0))); } }; copy(count);
            if (kind == 1) std::swap(rep[0], rep[1]);
            if (kind >= 2) {
                const uint64_t reach = std::min<uint64_t>(out.size(), window + least - 1), limit = kind == 2 ? std::min<uint64_t>(reach, (1u << 8 * wide) - 1 + least) : reach;
                const uint32_t offset = limit <= least ? least : below(4) ? uint32_t(least + random() % (limit - least + 1)) : below(2) ? uint32_t(limit) : least + below(2);
                rep[1] = std::exchange(rep[0], bias - offset); auto& to = kind == 2 ? nears : fars; for (uint32_t k = 0; k < (kind == 2 ? wide : wide + 1); ++k) to.push_back(uint8_t(rep[0] >> 8 * k));
            }
            const size_t distance = bias - (rep[0] | mask); if (distance > out.size()) length = 0;
            for (uint32_t k = 0; k < length; ++k) out.push_back(out[out.size() - distance]);
            if (coded && !count && !length) copy(16);
            if (extended && !length) copy(8);
            classes[i / 4] |= uint8_t(kind << i % 4 * 2);
            tokens[coded ? kind : 0].push_back(uint8_t(count << 5 | length));
        }
        auto literal = [&] { literals.push_back(uint8_t(below(alphabet))); out.push_back(literals.back()); };
        while (out.size() - start < commands) literal();  // At most one command per byte.
        if (out.size() == start || below(3)) for (uint32_t n = 1 + below(below(2) ? 40 : 3); n-- && out.size() - start < largest;) literal();
        Data payload;
        if (coded) {
            Data plane[5], lanes(12u * (IZC_BLOCK / 2 + 64) + 32); izc_open_writer(&writer, lanes.data() + 32, IZC_BLOCK / 2 + 64);
            for (size_t i = 0; i < fars.size(); ++i) plane[i % (wide + 1)].push_back(fars[i]);
            for (size_t i = 0; i < nears.size(); ++i) plane[3 + i % wide].push_back(nears[i]);
            uint32_t book = 0; for (auto* s : {&classes, &tokens[0], &tokens[1], &tokens[2], &tokens[3], &literals, &plane[0], &plane[1], &plane[2], &plane[3], &plane[4]}) entropy(payload, *s, book == 5 && subtract ? 11 : book), ++book;
            lanes.resize(size_t(izc_close_writer(&writer, lanes.data()) - lanes.data())); payload.insert(payload.begin(), lanes.begin(), lanes.end());
        } else for (auto* s : {&classes, &fars, &nears, &literals, &tokens[0]}) payload.insert(payload.end(), s->begin(), s->end());
        putVarint(frame, (out.size() - start) << 2 | (coded ? 3 : 2)); putVarint(frame, payload.size()); putVarint(frame, 2 * commands + (subtract || extended)); frame.insert(frame.end(), payload.begin(), payload.end());
    }
    Generator(uint32_t seed) : random(seed), windowBits(10 + seed % 9), largest(windowBits > 17 ? 1u << 18 : 1u << 17), window(uint64_t(1) << windowBits) {
        static izc_dictionary* const common = izc_dictionary_new(izc_common, sizeof izc_common); require(common && !common->size, "built-in tables");
        if (windowBits <= 16) for (uint32_t k = 0; k < 12; ++k) if (common->books[k].longest) known[k] = true, books[k].used = 2, std::copy_n(common->books[k].lengths, 256, books[k].lengths);
        Data body; std::swap(body, frame);
        uint64_t check = 0; for (uint32_t blocks = below(12); blocks--;) { const size_t before = out.size(); switch (below(6)) {
            case 0: { uint32_t n = 1 + below(200); putVarint(frame, n << 2); while (n--) { frame.push_back(uint8_t(random())); out.push_back(frame.back()); } break; }
            case 1: if (!out.empty()) { uint32_t n = 1 + below(below(60) ? 300 : largest), d = 1 + below(uint32_t(std::min<uint64_t>(out.size(), window))); if (below(2)) d = 1 + below(std::min(d, 40u)); putVarint(frame, uint64_t(n) << 2 | 1); putVarint(frame, d); while (n--) out.push_back(out[out.size() - d]); } break;
            default: lz(below(9) ? below(300) : below(30000), below(4));
        } if (out.size() > before) check = izc_check(check, out.data() + before, out.size() - before, 0); }
        std::swap(body, frame); for (char c : {'I', 'Z', 'C'}) frame.push_back(uint8_t(c));
        frame.push_back(IZC_VERSION); const bool sized = below(3), checked = below(2); frame.push_back(uint8_t((windowBits - 10) | sized << 5 | checked << 6)); if (sized) putVarint(frame, out.size()); frame.insert(frame.end(), body.begin(), body.end()); if (!sized) frame.push_back(0); if (checked) for (uint32_t k = 32; k < 64; k += 8) frame.push_back(uint8_t(check >> k));
    }
};

int main() { return run([] {
    StreamDecoder streaming; Decoder direct; std::mt19937 random(1);
    for (uint32_t seed = 0; seed < 1500; ++seed) {
        Generator g(seed); Guarded in{View(g.frame)}; require(inspect(in.bytes).size == (in.bytes[4] & 32 ? g.out.size() : IZC_UNKNOWN), "decoded size");
        for (auto [name, kernel] : kernels()) {
            direct.get()->kernel = streaming.get()->kernel = kernel; std::string where = std::string(name) + " seed " + std::to_string(seed); Guarded exact(g.out.size()); Data roomy(g.out.size() + 100, 0xa5);
            auto r = direct.decompress(in.bytes, exact.bytes); require(r.read == g.frame.size() && r.written == g.out.size() && std::ranges::equal(exact.bytes, g.out), "exact " + where);
            direct.decompress(in.bytes, roomy); if (inspect(in.bytes).size != IZC_UNKNOWN) require(std::equal(g.out.begin(), g.out.end(), roomy.begin()) && std::all_of(roomy.end() - 100, roomy.end(), [](uint8_t x) { return x == 0xa5; }), "roomy " + where);
            require(stream(streaming, in.bytes, 0, random) == g.out, "stream " + where); require(stream(streaming, in.bytes, 1 + random() % 5000, random) == g.out, "fragmented " + where);
        }
    }
}); }
