// benchmark CORPUS [reps] [codec:level ...]: one CSV row per setting. Processor times are per-file bests, measured
// round-robin over the settings so that load on the machine affects all of them alike.
#include <izc.hpp>
#include <brotli/decode.h>
#include <brotli/encode.h>
#include <lz4.h>
#include <lz4hc.h>
#include <misa77/misa77.h>
#include <zlib.h>
#include <zstd.h>
#include <zxc.h>
#include <cstdio>
#include <ctime>
#include <filesystem>
#include <fstream>
#include <functional>
#include <string>

using Data = std::vector<uint8_t>;
struct Setting {
    std::string name; std::function<size_t(const Data&, Data&)> encode; std::function<void(const Data&, size_t, uint8_t*, size_t)> decode;
    std::vector<Data> packed; std::vector<double> encodeTime, decodeTime;
};
static double timed(auto&& f) { auto t = std::clock(); f(); return double(std::clock() - t) / CLOCKS_PER_SEC; }

static Setting parse(const std::string& name) {
    auto colon = name.find(':'); std::string codec = name.substr(0, colon); int level = std::stoi(name.substr(colon + 1)); Setting s; s.name = name;
    if (codec == "zstd") {
        s.encode = [level](auto& in, auto& out) { return ZSTD_compress(out.data(), out.size(), in.data(), in.size(), level); };
        s.decode = [c = std::shared_ptr<ZSTD_DCtx>(ZSTD_createDCtx(), ZSTD_freeDCtx)](auto& in, size_t n, uint8_t* out, size_t size) { ZSTD_decompressDCtx(c.get(), out, size, in.data(), n); };
    } else if (codec == "lz4") {
        s.encode = [level](auto& in, auto& out) { auto src = reinterpret_cast<const char*>(in.data()); auto dst = reinterpret_cast<char*>(out.data()); return size_t(level > 0 ? LZ4_compress_HC(src, dst, int(in.size()), int(out.size()), level) : LZ4_compress_fast(src, dst, int(in.size()), int(out.size()), 1 - level)); };
        s.decode = [](auto& in, size_t n, uint8_t* out, size_t size) { LZ4_decompress_safe(reinterpret_cast<const char*>(in.data()), reinterpret_cast<char*>(out), int(n), int(size)); };
    } else if (codec == "zlib") {
        s.encode = [level](auto& in, auto& out) { uLongf n = out.size(); compress2(out.data(), &n, in.data(), in.size(), level); return size_t(n); };
        s.decode = [](auto& in, size_t n, uint8_t* out, size_t size) { uLongf m = size; uncompress(out, &m, in.data(), n); };
    } else if (codec == "brotli") {
        s.encode = [level](auto& in, auto& out) { size_t n = out.size(); BrotliEncoderCompress(level, 22, BROTLI_MODE_GENERIC, in.size(), in.data(), &n, out.data()); return n; };
        s.decode = [](auto& in, size_t n, uint8_t* out, size_t size) { BrotliDecoderDecompress(n, in.data(), &size, out); };
    } else if (codec == "zxc") {
        s.encode = [level](auto& in, auto& out) { return size_t(zxc_compress(in.data(), in.size(), out.data(), out.size(), level)); };
        s.decode = [d = std::shared_ptr<zxc_dctx>(zxc_create_dctx(), zxc_free_dctx)](auto& in, size_t n, uint8_t* out, size_t size) { zxc_decompress_dctx(d.get(), in.data(), n, out, size); };
    } else if (codec == "misa77") {
        s.encode = [c = misa77::config(int8_t(level))](auto& in, auto& out) { return size_t(misa77::compress(in.data(), in.size(), out.data(), out.size(), c)); };
        s.decode = [](auto& in, size_t n, uint8_t* out, size_t size) { misa77::decompress(in.data(), n, out, size); };
    } else {
        // izc: raw LZ; izcl, izch: with light and full entropy coding.
        if (codec != "izc" && codec != "izcl" && codec != "izch") throw std::invalid_argument("unknown codec " + codec);
        auto c = std::make_shared<izc::Compressor>(izc::CompressOptions{.level = level, .entropy = codec == "izc" ? izc::Entropy::Off : codec == "izcl" ? izc::Entropy::Light : izc::Entropy::On});
        s.encode = [c](auto& in, auto& out) { return c->compress(in, out).written; };
        s.decode = [d = std::make_shared<izc::Decoder>()](auto& in, size_t n, uint8_t* out, size_t size) { d->decompress(std::span(in).first(n), {out, size}); };
    }
    return s;
}

int main(int argc, char** argv) {
    std::vector<Data> files; size_t total = 0, largest = 0;
    for (auto& e : std::filesystem::directory_iterator(argv[1])) if (e.is_regular_file()) { std::ifstream f(e.path(), std::ios::binary); files.emplace_back(std::istreambuf_iterator<char>(f), std::istreambuf_iterator<char>()); total += files.back().size(); largest = std::max(largest, files.back().size()); }
    const int reps = argc > 2 ? std::stoi(argv[2]) : 3; std::vector<Setting> settings; for (int i = 3; i < argc; ++i) settings.push_back(parse(argv[i]));
    if (settings.empty()) for (const char* c : {"izc", "izcl", "izch"}) for (int l = izc::minLevel; l <= izc::maxLevel; ++l) settings.push_back(parse(c + (":" + std::to_string(l))));
    for (auto& s : settings) s.packed.resize(files.size()), s.encodeTime.assign(files.size(), 1e9), s.decodeTime.assign(files.size(), 1e9);
    Data buffer(2 * largest + 4096), output(largest + 1);
    for (int rep = 0; rep < reps; ++rep) for (size_t f = 0; f < files.size(); ++f) for (auto& s : settings) {
        auto& packed = s.packed[f];
        // Encodings that take a second need no repetition.
        if (!rep || s.encodeTime[f] < 1) { size_t n; s.encodeTime[f] = std::min(s.encodeTime[f], timed([&] { n = s.encode(files[f], buffer); })); if (!rep) packed.assign(buffer.begin(), buffer.begin() + ptrdiff_t(n)); }
        for (int k = 0; k < 4; ++k) s.decodeTime[f] = std::min(s.decodeTime[f], timed([&] { s.decode(packed, packed.size(), output.data(), files[f].size()); }));
        if (!std::equal(files[f].begin(), files[f].end(), output.begin())) { std::printf("%s: mismatch\n", s.name.c_str()); return 1; }
    }
    std::puts("setting,ratio,encode MB/s,decode MB/s");
    for (auto& s : settings) { double size = 0, e = 0, d = 0; for (size_t f = 0; f < files.size(); ++f) size += double(s.packed[f].size()), e += s.encodeTime[f], d += s.decodeTime[f]; std::printf("%s,%.4f,%.1f,%.0f\n", s.name.c_str(), double(total) / size, double(total) / e / 1e6, double(total) / d / 1e6); }
}
