#pragma once
#include <izc.hpp>
#include <random>

// The one that fuzzers and seeds share, trained on records of a few fields.
inline const izc::Dictionary& dictionary() {
    static const izc::Dictionary trained = [] {
        std::mt19937 random(5); std::vector<uint8_t> samples; std::vector<size_t> sizes;
        for (int i = 0; i < 500; ++i) { std::string s; for (int k = 0; k < 9; ++k) s += "field" + std::to_string(random() % 30) + ": " + std::to_string(random() % 5000) + ";\n"; samples.insert(samples.end(), s.begin(), s.end()); sizes.push_back(s.size()); }
        return izc::Dictionary(izc::train(samples, sizes, 6000));
    }();
    return trained;
}
