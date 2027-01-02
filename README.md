<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="logo/iz-dark.svg">
    <img alt="IZC" src="logo/iz-light.svg" width="200">
  </picture>
</p>

<h3 align="center">Compression as it was meant to be</h3>

**IZC (IZ compression) is a codec built to be your default.**

- **Speed.** Breakthrough decompression at up to 20 GB/s, 2× LZ4 and 3× Zstandard on comparable modes, and faster to compress than either. Whether the priority is ratio, compression speed or decompression speed, it Pareto-dominates both across nearly all tradeoffs.
- **Safety.** Extensively tested, fuzzed and sanitized in C. The Rust implementation uses exactly the same algorithm, decodes practically as fast, and its decoder is [proven](DESIGN.md#rust) memory-safe: by Rust itself, and by proofs in Kani and Z3 for the two loops that need `unsafe` to be this fast.
- **Features.** Streaming, threads, dictionaries, patches, checksums.
- **Ease.** One C11 header of 2,600 lines, no dependencies. Also for C++20, Rust and the command line.
- **Support.** Kernels tuned for SSE4.1, AVX2, AVX-512, and NEON on ARM. Plain C everywhere else.
- **Maintenance.** A documented format that will stay readable, and a person dedicated to making IZC a success in the long term.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="bench/plots/decode-dark.svg">
  <img alt="Compression ratio against decompression speed for IZC, Zstandard, LZ4, ZXC, misa77 and Brotli" src="bench/plots/decode-light.svg">
</picture>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="bench/plots/compress-dark.svg">
  <img alt="Compression ratio against compression speed for IZC, Zstandard, LZ4, ZXC, misa77 and Brotli" src="bench/plots/compress-light.svg">
</picture>

| | Ratio | Compress, MB/s | Decompress, GB/s |
|---|---:|---:|---:|
| ZXC 1 | 1.63 | 1180 | 16.3 |
| **IZC, level −2** | **1.71** | **1950** | **18.8** |
| LZ4 | 2.11 | 1150 | 7.5 |
| **IZC, level 0** | **2.10** | **1231** | **15.4** |
| misa77 3 | 2.35 | 226 | 18.2 |
| **IZC, level 2** | **2.37** | **868** | **15.3** |
| LZ4 HC 9 | 2.72 | 67 | 7.2 |
| **IZC, level 9** | **2.91** | **71** | **13.6** |
| ZXC 7 | 3.03 | 20 | 7.7 |
| **IZC + light entropy, level 3** | **3.05** | **532** | **9.5** |
| Zstandard 1 | 2.89 | 796 | 2.6 |
| **IZC + entropy, level 1** | **2.91** | **840** | **7.4** |
| Zstandard 9 | 3.59 | 124 | 2.6 |
| **IZC + entropy, level 7** | **3.62** | **133** | **7.6** |
| Zstandard 19 | 4.01 | 5 | 2.3 |
| misa77 13 | 4.04 | 4 | 7.1 |
| **IZC + entropy, level 12** | **4.09** | **8** | **7.4** |

Silesia on one core of a Ryzen 9 9950X, Clang `-O3 -march=native`. [Every level](LEVELS.md) · [raw data](bench/silesia.csv)

**On ARM**, IZC decodes at 9.5 GB/s on a Graviton5, or 4.1 with entropy coding: 1.9× LZ4 and 2.2× Zstandard.

## Use it

```c
#define IZC_IMPLEMENTATION  // in one source file, or link the library
#include <izc.h>

izc_options options = {.level = 9, .entropy = IZC_FULL};  // {0}: fastest to decode
izc_result packed   = izc_compress(frame, izc_bound(size), input, size, options);
izc_result restored = izc_decompress(output, size, frame, packed.written);
```

From C++20, with spans, vectors and exceptions:

```cpp
#include <izc.hpp>

auto packed   = izc::compress(input, {.level = 9, .entropy = izc::Entropy::On});
auto restored = izc::decompress(packed);
```

```cmake
find_package(izc CONFIG REQUIRED)  # or add_subdirectory(izc)
target_link_libraries(app PRIVATE izc::izc)
```

From Rust, with `izc = { git = "https://github.com/IoannisCoward/izc" }`:

```rust
let options = izc::Options { level: 9, entropy: izc::Entropy::Full, ..Default::default() };
let packed = izc::compress(input, &options)?;
let restored = izc::decompress(&packed)?;
```

Or from the command line, with the options you know from gzip and zstd:

```sh
izc -9 access.log                      # access.log.izc, on up to 4 threads
izc -d access.log.izc
tar c src | izc --long > src.tar.izc
izc -D v1.bin v2.bin                   # a patch against an older version
izc --train -o json.dict samples/*     # a dictionary for small files
```

GCC, Clang or MSVC. Corrupt input is an error; it never reads or writes outside your buffers.

Coming from Zstandard or LZ4? [PORTING.md](PORTING.md) has the matching calls and levels.

## Why it is fast

- **Designed for wide modern CPUs**, to keep every execution unit busy.
- **No escapes.** Every command is two copies of fixed size. Nothing to mispredict.
- **Four offsets at a time**, unpacked by a single byte permutation.
- **Checked up front**, so the hot loop has almost nothing left to check.

[DESIGN.md](DESIGN.md) has the reasoning, the measurements and the ideas that failed.

Thanks to Fabian Giesen, whose [ryg blog](https://fgiesen.wordpress.com/) taught us much of what we know about entropy coding.

## Options

| Option | Default | |
|---|---|---|
| `level` | 6 | −3 (fastest) to 12 (smallest) |
| `entropy` | `Off` | `On` adds Huffman coding: a fifth smaller, about half the decode speed. `Light` codes only what shrinks most: a sixth smaller, about two thirds of the speed |
| `windowBits` | by level: 20–24 | 10–30; memory grows with it. Beyond 24, only long matches reach that far |
| `blockBytes` | 128 KiB, or 1 MiB with entropy coding | From 256 bytes; smaller blocks reach a streaming reader sooner |
| `dictionary` | none | What both sides know beforehand: any bytes, or what `train` makes of samples |
| `threads` | 1 | Splits input beyond 4 MiB into jobs: 6–9 times as fast on 16 cores, for up to 0.6% of size. The output is the same for any number from two up |
| `checksum` | off | Detects corrupt output, for 4–16% of the decode speed |

- **Your own buffers:** pass an output span, sized with `compressBound` or `inspect`.
- **Many inputs:** reuse a `Compressor` or `Decoder`, one per thread.
- **Small messages:** a dictionary trained on others like them makes them up to half as large. JSON files of 1.4 KB go from a ratio of 2.6 to 5.5, and decode at 2.8 GB/s, twice as fast.
- **Patches:** the dictionary can be an older version, of any size. Between two releases of SciPy, 58 MB, that takes the ratio from 3.8 to 5.3.
- **Streaming:** both directions take pieces of any size, for pipes, sockets and files larger than memory. A flush makes all that went in decodable.

```cpp
izc::StreamCompressor pipe({.level = 3});
for (bool done = false; !done;) {
    auto step = pipe.push(input, izc::Ending::Flush);  // or More, or End
    input = input.subspan(step.read); send(step.output); done = step.done;
}

izc::StreamDecoder stream;
for (bool done = false; !done;) {
    auto step = stream.push(nextInput);  // step.read bytes were consumed
    consume(step.output);                // valid until the next push
    done = step.done;
}
```

```cpp
izc::Dictionary dictionary(izc::train(samples, sizes));  // or any bytes, such as an older version
izc::Compressor packer({.entropy = izc::Entropy::On, .dictionary = &dictionary});
izc::Decoder unpacker; unpacker.use(&dictionary);
```

## Build and test

```sh
cmake -S . -B build -DCMAKE_BUILD_TYPE=Release
cmake --build build -j && ctest --test-dir build
cmake --install build --prefix /path/to/prefix
```

Add `-DIZC_BENCHMARK=ON`, `-DIZC_FUZZ=ON` or `-DIZC_LARGE_TESTS=ON` for more. Without CMake, copy `izc.h`; the command is `cc -O3 -DIZC_IMPLEMENTATION -Iinclude src/cli.c -o izc`.

The [frame format](FORMAT.md) is fully specified. MIT licensed.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="logo/solid-dark.svg">
    <img alt="One solid that is an I from above, a Z from the front and a C from the side" src="logo/solid-light.svg" width="180">
  </picture>
</p>
