#include <izc.hpp>
#include <algorithm>
#include <iostream>

int main() {
    std::vector<uint8_t> input(65536); for (size_t i = 0; i < input.size(); ++i) input[i] = uint8_t(i % 251);

    // Owned buffers.
    auto packed = izc::compress(input, {.level = 9, .entropy = izc::Entropy::On});
    if (!std::ranges::equal(izc::decompress(packed), input)) return 1;

    // Caller's buffers and reusable contexts.
    izc::Compressor compressor({.level = 4}); std::vector<uint8_t> frame(izc::compressBound(input.size())), output(input.size());
    size_t written = compressor.compress(input, frame).written;
    izc::Decoder decoder; if (decoder.decompress(std::span(frame).first(written), output).written != input.size() || output != input) return 2;

    // Pieces of input whose size is not known yet. A flush makes all that went in decodable.
    izc::StreamCompressor pipe({.level = 1, .checksum = true}); std::vector<uint8_t> sent;
    for (size_t i = 0; i < input.size(); i += 10000) {
        std::span<const uint8_t> piece(input.data() + i, std::min<size_t>(10000, input.size() - i)); const auto ending = i + 10000 < input.size() ? izc::Ending::Flush : izc::Ending::End;
        for (bool done = false; !done;) { auto step = pipe.push(piece, ending); piece = piece.subspan(step.read); sent.insert(sent.end(), step.output.begin(), step.output.end()); done = step.done; }
    }

    // Frames arriving in pieces; each output stays valid until the next push.
    izc::StreamDecoder stream; std::span<const uint8_t> rest(sent); size_t at = 0;
    for (bool done = false; !done;) {
        auto step = stream.push(rest.first(std::min<size_t>(257, rest.size()))); rest = rest.subspan(step.read); done = step.done;
        if (!std::equal(step.output.begin(), step.output.end(), input.begin() + ptrdiff_t(at))) return 3;
        at += step.output.size();
    }
    std::cout << input.size() << " bytes -> " << packed.size() << " bytes\n"; return at == input.size() ? 0 : 4;
}
