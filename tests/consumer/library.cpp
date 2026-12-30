#include <izc.hpp>
extern "C" bool check_in_library(const uint8_t* data, size_t size) {
    auto result = izc::decompress(std::span(data, size));
    return result == izc::Bytes(4096, 42);
}
