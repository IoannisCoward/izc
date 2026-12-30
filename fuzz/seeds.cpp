#include "dictionary.hpp"
#include <filesystem>
#include <fstream>

int main(int, char** argv) {
    const std::filesystem::path root(argv[1]); std::mt19937 random(213); unsigned id = 0; for (auto kind : {"decode", "encode"}) std::filesystem::create_directories(root / kind);
    auto save = [&](const char* kind, std::span<const uint8_t> bytes) { std::ofstream(root / kind / std::to_string(id++), std::ios::binary).write(reinterpret_cast<const char*>(bytes.data()), std::streamsize(bytes.size())); };
    for (size_t n : {0u, 64u, 1000u, 20000u}) for (unsigned kind = 0; kind < 5; ++kind) {
        std::vector<uint8_t> src(n); for (size_t i = 0; i < n; ++i) src[i] = kind == 0 ? 0 : kind == 1 ? uint8_t(random() & 15) : kind == 2 ? uint8_t(i % 251) : kind == 3 ? uint8_t(random()) : i > 300 && random() % 9 ? src[i - 200 - i / 512] : uint8_t(random() % 40);
        save("encode", src); for (int32_t level : {-3, 0, 5, 9}) for (auto entropy : {izc::Entropy::Off, izc::Entropy::Light, izc::Entropy::On}) save("decode", izc::compress(src, {.level = level, .entropy = entropy, .blockBytes = 5000, .checksum = kind == 2, .dictionary = kind == 4 || n == 64 ? &dictionary() : nullptr}));
    }
}
