// Entropy units over every size and shape round-trip, never overrun, and reject corruption without harm.
#include "test.hpp"

int main() { return run([] {
    std::mt19937 random(5);
    for (uint32_t trial = 0; trial < 20'000; ++trial) {
        uint32_t n = 1 + random() % (trial % 50 ? 700 : 60'000), symbols = 1 + random() % 256, skew = random() % 6; Data data(n);
        for (auto& x : data) { uint32_t v = random() % symbols; for (uint32_t k = 0; k < skew; ++k) v = std::min<uint32_t>(v, random() % symbols); x = uint8_t(v * 37); }
        std::array<uint32_t, 256> count{}; for (auto x : data) ++count[x];
        izc_code code; izc_plan_code(&code, count.data());
        // Two units, the second with the first one's table, behind their lanes.
        static izc_writer writer; const size_t room = n / 2 + 64; Data lanes(12 * room + 32), heads(2 * n + 512); izc_open_writer(&writer, lanes.data() + 32, room);
        const bool again = code.used > 1 && n >= code.bytes; uint8_t* at = izc_write_unit(heads.data(), &writer, data.data(), n, &code, false, false); at = izc_write_unit(at, &writer, data.data(), n, &code, again, false); heads.resize(size_t(at - heads.data()));
        lanes.resize(size_t(izc_close_writer(&writer, lanes.data()) - lanes.data())); Data unit = lanes; unit.insert(unit.end(), heads.begin(), heads.end()); require(unit.size() <= 2 * n + 40, "units expand");
        Guarded in{View(unit)}, out(n + IZC_UNIT_SLACK); uint32_t read; std::array<izc_codebook, 12> books{}; Data padded(unit.size() + 65); izc_streams streams{}; const bool assembly = trial % 3 && izc_best_kernel()->cpu;
        auto open = [&](View from) { streams.in = {from.data(), from.data() + from.size()}; streams.books = books.data(); streams.assembly = assembly; return !izc_open_lanes(&streams, 0, padded.data()); };
        require(open(in.bytes), "lanes"); for (int k = 0; k < 2; ++k) require(!izc_read_unit(&streams, 3, out.bytes.data(), n, &read) && read == n && std::equal(data.begin(), data.end(), out.bytes.begin()), "unit " + std::to_string(trial));
        require(streams.in.p == streams.in.end && izc_lanes_used_up(&streams), "leftovers");
        for (uint32_t k = 0; k < 3; ++k) {
            Data bad = unit; bad[random() % std::min<size_t>(bad.size(), random() % 2 ? 150 : bad.size())] ^= uint8_t(1u << random() % 8); Guarded broken{View(bad)}; if (!open(broken.bytes)) continue;
            for (int j = 0; j < 2; ++j) if (izc_read_unit(&streams, 3, out.bytes.data(), n, &read)) break; else require(read <= n, "oversized unit");
        }
    }
}); }
