#include <izc.hpp>
extern "C" bool check_in_library(const uint8_t*, size_t);
int main() {
    auto packed = izc::compress(std::vector<uint8_t>(4096, 42), {.entropy = izc::Entropy::On});
    return check_in_library(packed.data(), packed.size()) ? 0 : 1;
}
