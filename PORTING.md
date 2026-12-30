# Porting from Zstandard or LZ4

The calls map almost one to one. The data does not: IZC has its own [format](FORMAT.md), which neither `zstd` nor `lz4` can read. So change the readers first, then the writers.

## Levels

Over all of Silesia, on a Ryzen 9 9950X, each is as small or smaller, within 0.2%, and faster both ways ([numbers](LEVELS.md)):

| Zstandard | IZC, `IZC_FULL` | | LZ4 | IZC, `IZC_NONE` |
|---:|---:|---|---:|---:|
| `--fast=1` | −1 | | acceleration 31 | −3 |
| 1 | 1 | | acceleration 16 | −2 |
| 2 | 2 | | acceleration 3 to 7 | −1 |
| 3, 4 | 3 | | default | 0 |
| 5 | 4 | | HC 3, 4 | 4 |
| 6 | 5 | | HC 5 to 12 | 5 |
| 7 | 6 | | | |
| 8, 9 | 7 | | | |
| 10, 11 | 8 | | | |
| 12, 13 | 9 | | | |
| 14 to 16 | 10 | | | |
| 17 to 19 | 11 | | | |
| 20 to 22 | 12 | | | |

In between, `IZC_LIGHT` is smaller than LZ4 HC from level 2 up, and still decodes faster than LZ4.

**Level 0 is a level here**, not the default as in Zstandard: `(izc_options){0}` is the counterpart of plain LZ4.

## Zstandard

```c
// size_t n = ZSTD_compress(dst, capacity, src, size, 3); if (ZSTD_isError(n)) puts(ZSTD_getErrorName(n));
izc_result r = izc_compress(dst, capacity, src, size, (izc_options){.level = 3, .entropy = IZC_FULL});
if (r.error) puts(izc_error_text(r.error));  // else r.written is the size
```

| Zstandard | IZC |
|---|---|
| `ZSTD_compressBound` | `izc_bound` |
| `ZSTD_compress`, `ZSTD_decompress` | `izc_compress`, `izc_decompress` |
| `ZSTD_isError`, `ZSTD_getErrorName` | `error` in every result, `izc_error_text` |
| `ZSTD_CCtx`, `ZSTD_compressCCtx`, `ZSTD_compress2` | `izc_encoder`, `izc_encoder_run` |
| `ZSTD_DCtx`, `ZSTD_decompressDCtx` | `izc_decoder`, `izc_decoder_run` |
| `ZSTD_getFrameContentSize` | `izc_inspect`, then `info.size` |
| `ZSTD_compressStream2` | `izc_encoder_begin`, then `izc_encoder_push` with `IZC_MORE`, `IZC_FLUSH` or `IZC_END` |
| `ZSTD_decompressStream` | `izc_decoder_push` |
| `ZSTD_CDict`, `ZSTD_DDict` | `izc_dictionary`, the same one for both |
| `ZDICT_trainFromBuffer` | `izc_train` |

Parameters are fields of `izc_options`, given with every frame; an encoder does not remember them.

| Zstandard | IZC |
|---|---|
| `ZSTD_c_compressionLevel` | `level` |
| `ZSTD_c_windowLog` | `window` |
| `ZSTD_c_enableLongDistanceMatching` | `window` above 24 |
| `ZSTD_c_nbWorkers` | `threads` |
| `ZSTD_c_checksumFlag` | `checksum` |
| `ZSTD_d_windowLogMax` | `izc_decoder_allow` |
| `ZSTD_c_strategy`, `ZSTD_c_hashLog` and the like | none: pick a level |

- **One frame per call.** `ZSTD_decompress` decodes all frames in its input, `izc_decompress` the first. `read` says where the next one starts.
- **Train dictionaries again.** One made for Zstandard works, as plain bytes, but less well: 1 KB pieces of English shrink 1.95 times with it and 2.34 times with one from `izc_train`.

## LZ4

```c
// int n = LZ4_compress_default(src, dst, size, capacity); if (!n) puts("does not fit");
izc_result r = izc_compress(dst, capacity, src, size, (izc_options){0});  // The destination comes first.
if (r.error) puts(izc_error_text(r.error));
```

| LZ4 | IZC |
|---|---|
| `LZ4_compressBound` | `izc_bound` |
| `LZ4_compress_default`, `LZ4_compress_fast`, `LZ4_compress_HC` | `izc_compress` |
| `LZ4_compress_fast_extState`, `LZ4_compress_HC_extStateHC` | `izc_encoder_run` |
| `LZ4_decompress_safe` | `izc_decompress` |
| `LZ4F_compressBegin`, `Update`, `flush`, `End` | `izc_encoder_begin`, then `izc_encoder_push` |
| `LZ4F_decompress` | `izc_decoder_push` |
| `LZ4_loadDict`, `LZ4_decompress_safe_usingDict` | `izc_dictionary` |
| `LZ4_compress_fast_continue`, `LZ4_decompress_safe_continue` | a stream, flushed after each message |
| `LZ4_decompress_safe_partial`, `LZ4_compress_destSize`, decoding in place | none |

- **Buffers:** an LZ4 block has no header, an IZC frame has. Incompressible messages of up to 1 KB take 4 to 7 bytes more than with LZ4. Size buffers with `izc_bound`, not with a formula of your own.
- **Tiny messages:** up to 256 bytes, LZ4's output is 3–16% smaller. A [dictionary](README.md#options) helps most there.

## Streams

Where Zstandard and LZ4 fill your buffer, IZC hands you its own, valid until the next call. Repeat with what it has not read until it is `done`.

```c
izc_encoder_begin(encoder, IZC_UNKNOWN, options);
for (izc_ending ending = IZC_MORE; ending != IZC_END;) {
    size_t n = fread(piece, 1, sizeof piece, in), at = 0; if (feof(in)) ending = IZC_END;
    izc_step s;
    do {
        s = izc_encoder_push(encoder, piece + at, n - at, ending); if (s.error) return s.error;
        fwrite(s.output, 1, s.size, out); at += s.read;
    } while (!s.done);
}
```

## Moving stored data

Nothing has to be converted at once. Every IZC frame starts with `IZC`, which no frame of Zstandard or LZ4 does, so a reader can take both:

```c
size_t unpack(void* dst, size_t capacity, const void* src, size_t size) {
    if (size < 3 || memcmp(src, "IZC", 3)) return ZSTD_decompress(dst, capacity, src, size);
    izc_result r = izc_decompress(dst, capacity, src, size);
    return r.error ? (size_t)-1 : r.written;  // An error to ZSTD_isError as well.
}
```

1. Ship readers that take both.
2. Once they are everywhere, switch the writers.
3. Old data goes as it is rewritten.

Bare LZ4 blocks have no such mark and can start with any bytes: note the codec beside them. Give files a new extension, `.izc`, and don't label IZC as `zstd` or `lz4` in HTTP headers, Parquet, databases or anything else that others read.
