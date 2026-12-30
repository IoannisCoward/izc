# IZC format, version 1

This document is normative. Integers are little-endian; a *varint* is LEB128: seven bits per byte, least significant first, high bit set on all but the last, at most nine bytes and never longer than necessary.

## Frame

| Field | Size | Meaning |
|---|---|---|
| Magic | 4 | `IZC` and the version, 1 |
| Descriptor | 1 | Bits 0–4: `h − 10`, where the history is 2^h bytes and 10 ≤ h ≤ 31. Bit 5: a size follows. Bit 6: there is a checksum. Bit 7: a dictionary follows |
| Size | varint | If bit 5 is set: decoded bytes |
| Dictionary | 4 | If bit 7 is set: the identifier of the dictionary that the frame needs, not zero |
| Blocks | | With a size, until exactly that many bytes are produced. Without, until a zero byte in place of a block |
| Checksum | 4 | If bit 6 is set |

The *window* is 2^w bytes, where `w` is the lesser of `h` and 24. Two *repeats* start at `2^24 − 1` and persist across all blocks.

A frame is *small* if h ≤ 16 and it has no dictionary. Its offsets take fewer bytes and can be shorter, and its streams start with code tables, listed at the end.

**Checksum.** `c` starts at zero. After each block it becomes `(c + XXH3(b)) · P` modulo 2^64, where `b` is what the block decodes to, XXH3 the 64-bit hash of that name without a seed, and `P` = `0x9e3779b185ebca87`. The frame ends with the upper 32 bits of `c`.

**Skippable frames** are those of Zstandard and LZ4: a 32-bit magic from `0x184D2A50` to `0x184D2A5F`, a 32-bit size, and as many bytes of any content. They decode to nothing. Frames of both kinds can follow one another.

**Reserved.** Later versions may give these a meaning. A decoder must refuse them, and should say that it is too old rather than that the input is corrupt: versions above 1, values of `h − 10` above 21, and the bytes 2 and 3 where a block could start. Version 0 is invalid.

## Dictionaries

A dictionary is a string of bytes that both sides know. It counts as the output right before the frame, as far as the history reaches: matches and copies may read from it. Its identifier is the upper 32 bits of its XXH3, or 1 if they are zero.

If its first four bytes are `IZC]`, it is a *trained* dictionary: twelve code tables follow, one for each stream, then the string. The byte 255 stands for a stream without a table. The identifier covers all of it.

## Blocks

A block starts with a varint `bytes << 2 | mode`. `bytes` is its decoded size: at least 1, at most 2^min(20, max(17, h)), and no more than the frame still needs.

| Mode | Name | Then |
|---:|---|---|
| 0 | Raw | `bytes` literal bytes |
| 1 | Copy | Varint distance `d`, 1 ≤ `d` ≤ 2^h, within the output so far. Each output byte equals the one `d` before it. Repeats are unchanged |
| 2 | LZ | Varint payload size (at most 2^21), varint `2n + e` for `n` commands (at most `bytes`) and a flag `e`, payload |
| 3 | LZ, entropy coded | Varint payload size (at most 2^21), varint `2n + s` for `n` commands (at most `bytes`) and a flag `s`, payload |

The byte 1 where a block could start is a *restart*: repeats and code tables become what they are at the start of the frame. So whatever encodes the blocks after it need not know those before.

## Commands

Each command has a number of literals, a match length and a two-bit *class*. In order, it

1. appends its literals from the literal stream,
2. updates the repeats `(r0, r1)` as its class says,
3. appends the match, each byte copied from the offset of `r0` before it.

| Class | Reads | Repeats afterwards |
|---:|---|---|
| 0 | | unchanged |
| 1 | | `(r1, r0)` |
| 2 | *near* code, 2 bytes; in small frames 1 | `(c, r0)` |
| 3 | *far* code, 3 bytes; in small frames 2 | `(c, r0)` |

Here `c` is the code extended to 24 bits by ones. A repeat holds a code, not an offset. A code `c` stands for the offset `2^24 − 1 + M − (c OR (2^24 − 2^w))`, where the least offset `M` is 32, or 1 in small frames. So offsets are at most `2^w − 1 + M`, and near codes reach offsets up to `2^16 + 31`, or 256 in small frames. A match longer than its offset repeats what it has copied. A match of nonzero length must not reach before the start of the frame, or of its dictionary. One of zero length copies nothing, but its class still applies.

A command's *token* is the byte `literals << 5 | length`: at most 7 literals and 31 match bytes. Tokens without a match can stand for more: in LZ blocks with `e = 1`, those of length 0 have 8 literals more, 8 to 15; in entropy-coded blocks, the token 0 has 16. Longer runs take several commands, those that need no offset with class 0.

If an entropy-coded block has `s = 1`, the literals of its commands are differences: to each, add modulo 256 the byte at the offset of `r0`, or 16 if that is more, before it, with `r0` as the command finds it. Bytes before that start count as zero.

After the last command the block's remaining `bytes` are literals, never differences.

Classes are packed four to a byte, first command in the lowest bits; unused bits are zero.

## Payloads

Let `n` be the command count, and `N` and `F` the numbers of near and far classes. All sizes follow from what comes before them and the block size, and must account for the payload exactly.

An **LZ** payload is: classes (`⌈n/4⌉` bytes), far codes (`3F`, or `2F` in small frames), near codes (`2N` or `N`), literals, tokens (`n`).

An **entropy-coded** payload starts with twelve *lanes* of bits. A varint `m << 5 | k`, k ≤ 24, comes first, then twelve numbers of `k` bits, packed from the lowest bit of the first byte upwards and padded to a whole byte. Lane `i` has `m` bytes and as many more as the number `i` says. The lanes follow, one after another.

Then come these streams, each a sequence of units:

1. classes,
2. tokens of commands with class 0, then of those with class 1, 2 and 3,
3. literals,
4. far codes' low, middle and high bytes; in small frames, low and high,
5. near codes' low and high bytes; in small frames, only one stream.

Within a stream, commands keep their order. Empty streams have no units. For unit kind 3, literals and differences are different streams.

## Entropy units

A unit starts with a varint `count << 2 | kind`: `count` symbols, no more than its stream still needs, or 0 for all that it still needs.

| Kind | Then |
|---:|---|
| 0 | `count` bytes, verbatim |
| 1 | One byte, repeated `count` times |
| 2 | A code table for `count` codes in the lanes |
| 3 | Nothing. The codes in the lanes use the last table of the same stream in this frame, or else the one it started with, from a dictionary or for small frames; there must be one |

**Table.** Code lengths for symbols 0–255 as nibbles, low half of each byte first, padded with a zero nibble to a whole byte.

| Nibble | Meaning |
|---:|---|
| 0–11 | Length of the next symbol; 0 means absent |
| 12, `a` | `3 + a` absent symbols |
| 13, `a`, `b` | `19 + a + 16b` absent symbols |
| 14, `a` | `4 + a` more symbols with the previous length; not first |
| 15 | Invalid |

Runs must not pass symbol 255, and the lengths must form a complete prefix code. Codes are canonical: shorter first, then by symbol, counting up from zero.

**Lanes.** Symbol `i` of a unit is in lane `i mod 12`. Codes are packed from the lowest bit of a lane's first byte upwards, each starting with its most significant bit, and those of each unit follow those of the units before. A lane is exactly as many bytes as its codes need.

## Tables of small frames

Five streams of a small frame start with these tables, in hexadecimal; the others start without. They come from many kinds of files, none of them in the Silesia corpus.

```
Classes
8466b9aaa6779677b9ba0eb9bababba676bbbab787b778a667babbb778b767b9b90eba7eba5eb9ba0ebab90eba5ebabb6a7aa8ab6b6b778bb73ebaba0ea786bb
baa776b877b877bbabb867b767a677bbabb777b667ba6ebaaab878bbbbb877b767b767bbabb767a646

Tokens, class 0
b23eb9fe2bbb67667788889999aa9aaaababeb738988aaaaebbfbba999bafeeb92abbafeeba3abbafeeba3ababebbf0eb2baaaebbf1e

Tokens, class 2
9b9945555566760ee87088980ebbba555676778888e9a1a9a9ba3e66757788e9a11eabeb6576778898999aeab09e6777889899a92eeb7976879899a91eeb7b76
889899aababade77889999aabaabeb09

Tokens, class 3
9b994944556666e7803ee9b00e5566778788981e9aeab03e557687889999eab28e65778898a9a91eeb6a77889899aabaaababe76879899aabaababeb6b879899
aabafebb768899aabade

Far codes, high
ebbffeebbffeebbffeebbffeebbffeeba23ee9852ee7631e55554434b2
```
