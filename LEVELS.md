# Levels

Silesia, each file as one frame, on one core of a Ryzen 9 9950X; Clang, `-O3 -march=native`; the fastest of several runs. Speeds are MB/s to compress and GB/s to decompress.

| Level | Ratio | Compress | Decompress | Light: ratio | Compress | Decompress | Full: ratio | Compress | Decompress |
|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| −3 | 1.509 | 2347 | 19.7 | 2.164 | 1294 | 8.5 | 2.355 | 1181 | 6.5 |
| −2 | 1.705 | 1867 | 19.0 | 2.212 | 1237 | 8.8 | 2.412 | 1134 | 6.7 |
| −1 | 1.967 | 1495 | 17.4 | 2.437 | 1099 | 9.8 | 2.658 | 1018 | 7.2 |
| 0 | 2.101 | 1208 | 16.0 | 2.561 | 958 | 10.2 | 2.795 | 898 | 7.5 |
| 1 | 2.201 | 1048 | 16.3 | 2.681 | 860 | 10.0 | 2.907 | 807 | 7.3 |
| 2 | 2.383 | 885 | 15.0 | 2.847 | 749 | 10.0 | 3.061 | 721 | 7.5 |
| 3 | 2.554 | 579 | 13.8 | 3.050 | 524 | 9.6 | 3.268 | 512 | 7.6 |
| 4 | 2.663 | 395 | 13.2 | 3.207 | 356 | 9.3 | 3.404 | 351 | 7.6 |
| 5 | 2.752 | 208 | 12.9 | 3.318 | 204 | 9.2 | 3.490 | 202 | 7.6 |
| 6 | 2.809 | 171 | 12.8 | 3.360 | 171 | 9.4 | 3.543 | 170 | 7.7 |
| 7 | 2.864 | 130 | 12.5 | 3.441 | 132 | 9.1 | 3.620 | 131 | 7.6 |
| 8 | 2.906 | 107 | 13.4 | 3.466 | 108 | 9.5 | 3.651 | 108 | 7.8 |
| 9 | 2.936 | 75 | 13.3 | 3.495 | 74 | 9.5 | 3.682 | 74 | 7.9 |
| 10 | 2.972 | 31 | 13.0 | 3.617 | 26 | 8.8 | 3.836 | 25 | 7.2 |
| 11 | 3.131 | 14 | 13.5 | 3.794 | 13 | 9.2 | 4.012 | 12 | 7.6 |
| 12 | 3.225 | 11 | 11.7 | 3.849 | 8 | 8.8 | 4.090 | 8 | 7.1 |

*Light* and *full* are the two kinds of entropy coding.

| Level | Search |
|---:|---|
| −3 | Greedy, one position per hash of 8 bytes; strides of 17 bytes |
| −2 | Greedy, strides of 9 |
| −1 | Greedy, strides of 3 |
| 0 | Greedy, every position |
| 1 | Greedy, 7 bytes |
| 2 | Greedy, 6 bytes; larger table, looks one position ahead |
| 3 | Greedy, two positions per hash of 5 bytes; looks two ahead |
| 4 | Greedy, four positions per hash |
| 5 | Lazy, rows of 12; looks one position ahead unless a match has 8 bytes, stores every other position in a match |
| 6 | Lazy, the same unless a match has 24 bytes (default) |
| 7 | Lazy, larger table, every position stored; also nearby matches of 4 bytes |
| 8 | Lazy, looks two ahead |
| 9 | Lazy, two rows of 12 |
| 10 | Optimal, rows of 12 |
| 11 | Optimal, 24 tree nodes |
| 12 | Optimal, 32 nodes, two passes; 16 MiB window |

With entropy coding, level −3 takes the strides of −2.

| Other codecs | Ratio | Compress | Decompress |
|---|---:|---:|---:|
| LZ4 1.12, `--fast=31` | 1.450 | 2415 | 10.2 |
| LZ4 1.12, `--fast=16` | 1.615 | 1865 | 8.4 |
| LZ4 1.12, `--fast=7` | 1.805 | 1502 | 7.8 |
| LZ4 1.12, `--fast=3` | 1.956 | 1308 | 7.7 |
| LZ4 1.12 | 2.113 | 1150 | 7.5 |
| LZ4 HC 3 | 2.606 | 186 | 6.8 |
| LZ4 HC 4 | 2.656 | 155 | 6.9 |
| LZ4 HC 5 | 2.686 | 129 | 7.0 |
| LZ4 HC 6 | 2.704 | 108 | 7.1 |
| LZ4 HC 7 | 2.714 | 91 | 7.1 |
| LZ4 HC 8 | 2.719 | 77 | 7.2 |
| LZ4 HC 9 | 2.721 | 67 | 7.2 |
| LZ4 HC 10 | 2.733 | 42 | 7.4 |
| LZ4 HC 11 | 2.742 | 31 | 7.4 |
| LZ4 HC 12 | 2.743 | 23 | 7.4 |
| ZXC 1.1, level 1 | 1.633 | 1180 | 16.3 |
| ZXC 1.1, level 2 | 1.855 | 829 | 14.0 |
| ZXC 1.1, level 3 | 2.147 | 449 | 12.2 |
| ZXC 1.1, level 4 | 2.375 | 368 | 10.5 |
| ZXC 1.1, level 5 | 2.503 | 258 | 10.0 |
| ZXC 1.1, level 6, entropy | 2.764 | 26 | 9.1 |
| ZXC 1.1, level 7, entropy | 3.026 | 20 | 7.7 |
| misa77 0.9, level 1 | 2.139 | 661 | 13.2 |
| misa77 0.9, level 2 | 2.258 | 441 | 16.3 |
| misa77 0.9, level 3 | 2.348 | 226 | 18.2 |
| misa77 0.9, level 4 | 2.479 | 136 | 15.5 |
| misa77 0.9, level 5 | 2.648 | 30 | 14.7 |
| misa77 0.9, level 6 | 3.092 | 5 | 13.4 |
| misa77 0.9, level 11, entropy | 3.650 | 98 | 6.8 |
| misa77 0.9, level 12, entropy | 3.881 | 16 | 6.7 |
| misa77 0.9, level 13, entropy | 4.043 | 4 | 7.1 |
| Zstandard 1.6, `--fast=20` | 1.591 | 1640 | 4.8 |
| Zstandard 1.6, `--fast=10` | 1.799 | 1298 | 4.3 |
| Zstandard 1.6, `--fast=7` | 1.937 | 1162 | 3.9 |
| Zstandard 1.6, `--fast=5` | 2.057 | 1070 | 3.8 |
| Zstandard 1.6, `--fast=4` | 2.146 | 1016 | 3.7 |
| Zstandard 1.6, `--fast=3` | 2.240 | 974 | 3.6 |
| Zstandard 1.6, `--fast=2` | 2.344 | 925 | 3.5 |
| Zstandard 1.6, `--fast=1` | 2.438 | 870 | 3.4 |
| Zstandard 1.6, level 1 | 2.894 | 796 | 2.6 |
| Zstandard 1.6, level 2 | 3.057 | 677 | 2.5 |
| Zstandard 1.6, level 3 | 3.204 | 487 | 2.4 |
| Zstandard 1.6, level 4 | 3.263 | 440 | 2.4 |
| Zstandard 1.6, level 5 | 3.377 | 249 | 2.4 |
| Zstandard 1.6, level 6 | 3.461 | 181 | 2.5 |
| Zstandard 1.6, level 7 | 3.517 | 160 | 2.6 |
| Zstandard 1.6, level 8 | 3.550 | 125 | 2.6 |
| Zstandard 1.6, level 9 | 3.587 | 124 | 2.6 |
| Zstandard 1.6, level 10 | 3.630 | 100 | 2.6 |
| Zstandard 1.6, level 11 | 3.656 | 76 | 2.6 |
| Zstandard 1.6, level 12 | 3.659 | 64 | 2.6 |
| Zstandard 1.6, level 13 | 3.673 | 30 | 2.6 |
| Zstandard 1.6, level 14 | 3.700 | 24 | 2.7 |
| Zstandard 1.6, level 15 | 3.726 | 18 | 2.7 |
| Zstandard 1.6, level 16 | 3.836 | 12 | 2.5 |
| Zstandard 1.6, level 17 | 3.910 | 9 | 2.4 |
| Zstandard 1.6, level 18 | 3.974 | 7 | 2.3 |
| Zstandard 1.6, level 19 | 4.007 | 5 | 2.3 |
| Zstandard 1.6, level 20 | 4.038 | 5 | 2.2 |
| Zstandard 1.6, level 21 | 4.047 | 4 | 2.1 |
| Zstandard 1.6, level 22 | 4.047 | 4 | 2.1 |
| Brotli 1.2, level 0 | 2.707 | 671 | 0.6 |
| Brotli 1.2, level 1 | 2.886 | 454 | 0.6 |
| Brotli 1.2, level 2 | 3.114 | 262 | 0.7 |
| Brotli 1.2, level 3 | 3.145 | 217 | 0.7 |
| Brotli 1.2, level 4 | 3.305 | 152 | 0.8 |
| Brotli 1.2, level 5 | 3.559 | 100 | 0.8 |
| Brotli 1.2, level 6 | 3.627 | 86 | 0.8 |
| Brotli 1.2, level 7 | 3.678 | 48 | 0.8 |
| Brotli 1.2, level 8 | 3.712 | 33 | 0.8 |
| Brotli 1.2, level 9 | 3.739 | 24 | 0.8 |
| zlib 1.3, level 1 | 2.744 | 172 | 0.6 |
| zlib 1.3, level 2 | 2.826 | 154 | 0.6 |
| zlib 1.3, level 3 | 2.905 | 116 | 0.6 |
| zlib 1.3, level 4 | 2.986 | 112 | 0.6 |
| zlib 1.3, level 5 | 3.065 | 75 | 0.6 |
| zlib 1.3, level 6 | 3.107 | 51 | 0.6 |
| zlib 1.3, level 7 | 3.120 | 41 | 0.6 |
| zlib 1.3, level 8 | 3.131 | 26 | 0.6 |
| zlib 1.3, level 9 | 3.133 | 21 | 0.6 |

Reproduce with `-DIZC_BENCHMARK=ON` and `izc_benchmark CORPUS [repetitions] [izc:9 izcl:9 izch:9 zstd:3 lz4:0 zxc:3 misa77:3 brotli:5 zlib:6 ...]`.

Working memory, resident, to compress a 50 MB file in one call:

| Levels | Window | Raw | Entropy coded |
|---|---:|---:|---:|
| −3 to 1 | 1 MiB | 0.5 MB | 3 MB |
| 3 | 2 MiB | 1 MB | 3 MB |
| 4 | 2 MiB | 2.5 MB | 4.5 MB |
| 5, 6 | 4 MiB | 4.5 MB | 6.5 MB |
| 7 to 9 | 4 MiB | 17 MB | 19 MB |
| 10 | 4 MiB | 19 MB | 24 MB |
| 11 | 4 MiB | 43 MB | 48 MB |
| 12 | 16 MiB | 155 MB | 158 MB |

Smaller inputs need less. Compressing a stream adds two windows, decoding one a window and a block. Decoding to a buffer needs up to 1 MB with entropy coding and next to nothing without.

## ARM

On 64-bit ARM, with NEON; `xlarge` instances, Clang 18, `-O3 -march=native`; LZ4 1.10, Zstandard 1.6 and ZXC 1.1, each at the faster of its builds with Clang and GCC 14. Decompression in GB/s, compression on the Graviton5 in MB/s.

| | Ratio | Graviton3 | Graviton4 | Graviton5 | Compress |
|---|---:|---:|---:|---:|---:|
| LZ4, `--fast=31` | 1.45 | 4.7 | 5.8 | 6.9 | 1845 |
| **IZC, level −3** | 1.51 | 6.7 | 8.4 | 11.9 | 1528 |
| ZXC 1 | 1.63 | 7.2 | 9.6 | 12.4 | 1007 |
| **IZC, level −2** | 1.71 | 6.3 | 8.0 | 11.1 | 1252 |
| ZXC 2 | 1.85 | 6.0 | 8.1 | 10.6 | 699 |
| **IZC, level −1** | 1.97 | 5.7 | 7.2 | 10.5 | 1022 |
| LZ4 | 2.10 | 3.5 | 4.0 | 4.6 | 818 |
| **IZC, level 0** | 2.10 | 5.2 | 6.7 | 9.4 | 848 |
| ZXC 3 | 2.15 | 5.9 | 7.0 | 9.7 | 378 |
| **IZC + light entropy, level −3** | 2.16 | 3.1 | 3.6 | 4.9 | 818 |
| **IZC + entropy, level −3** | 2.36 | 2.4 | 2.8 | 3.9 | 752 |
| ZXC 4 | 2.38 | 5.1 | 6.2 | 8.5 | 288 |
| **IZC, level 2** | 2.38 | 4.9 | 5.8 | 8.0 | 581 |
| **IZC + light entropy, level −1** | 2.44 | 3.4 | 3.9 | 5.4 | 712 |
| Zstandard `--fast=1` | 2.44 | 1.9 | 2.2 | 2.7 | 688 |
| ZXC 5 | 2.50 | 4.8 | 6.0 | 8.3 | 185 |
| **IZC, level 3** | 2.55 | 4.4 | 5.2 | 7.2 | 375 |
| **IZC + entropy, level −1** | 2.66 | 2.6 | 3.0 | 4.2 | 658 |
| **IZC + light entropy, level 1** | 2.68 | 3.4 | 3.9 | 5.3 | 575 |
| LZ4 HC 9 | 2.72 | 3.1 | 3.7 | 4.3 | 50 |
| ZXC 6 | 2.76 | 4.3 | 5.3 | 7.3 | 22 |
| **IZC + entropy, level 0** | 2.79 | 2.7 | 3.1 | 4.3 | 594 |
| **IZC, level 6** | 2.81 | 4.1 | 4.9 | 6.8 | 124 |
| Zstandard 1 | 2.89 | 1.3 | 1.6 | 1.9 | 591 |
| **IZC + entropy, level 1** | 2.91 | 2.6 | 3.0 | 4.1 | 543 |
| ZXC 7 | 3.03 | 3.1 | 3.8 | 5.2 | 17 |
| **IZC + light entropy, level 3** | 3.05 | 3.1 | 3.5 | 4.9 | 332 |
| Zstandard 3 | 3.20 | 1.1 | 1.5 | 1.8 | 377 |
| Zstandard 4 | 3.26 | 1.1 | 1.4 | 1.8 | 290 |
| **IZC + entropy, level 3** | 3.27 | 2.5 | 2.9 | 4.0 | 324 |
| **IZC + light entropy, level 6** | 3.36 | 3.0 | 3.4 | 4.7 | 117 |
| Zstandard 7 | 3.52 | 1.1 | 1.6 | 1.9 | 112 |
| **IZC + entropy, level 6** | 3.54 | 2.6 | 2.9 | 4.0 | 116 |
| Zstandard 9 | 3.59 | 1.1 | 1.5 | 1.9 | 84 |
| **IZC + entropy, level 7** | 3.62 | 2.5 | 2.8 | 3.9 | 92 |
| **IZC + entropy, level 9** | 3.68 | 2.6 | 3.0 | 4.1 | 49 |

At the ratio of LZ4, IZC decodes 1.5, 1.7 and 2.1 times as fast on Graviton3, 4 and 5. With entropy coding it decodes 1.9–2.4 times as fast as Zstandard from its level 1 up, or up to 2.8 times with light entropy coding. ZXC decodes up to 18% faster than IZC at similar ratios, but compresses slower. The fastest levels of LZ4 and Zstandard compress up to a quarter faster. With GCC 14, IZC decodes 2–8% slower than with Clang.
