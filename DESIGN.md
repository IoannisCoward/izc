# Design

Without entropy coding the priorities are, in order, decode speed, ratio, compression speed and small code: several percent of decode speed is not worth 1% of size. With full entropy coding, two aims hold together: decode about as fast as LZ4, and lead Zstandard in ratio against compression speed at every level. Where they conflict, decode speed wins. The format is versioned and has no compatibility modes.

Measurements are on Silesia with a Ryzen 9 9950X unless another processor is named.

## Decisions

**No escapes in raw blocks.** A command is always at most 7 literals and 31 match bytes, so it is always one 8-byte and one 32-byte copy, with no branch to mispredict. Longer runs cost extra commands, and the longest end the block, whose rest is one plain copy. Against the same offset layout with length escapes this gives up 2.6% and speeds up the kernel by about 38%.

**Long tokens at the fast levels.** Half of the commands at level −2 have no match, and carried 7 literals at most. A raw block may therefore give its tokens without a match eight more, 8 to 15, in one 16-byte copy. Levels −3 to −1 do, which makes files 3.4%, 3.0% and 2.5% smaller and decoding 0–8% faster on x86-64, 1–14% on Graviton3 to 5. Where most commands have a match, unpacking such tokens costs more than it saves, up to 10% at levels 3 and 6: hence two kinds of block, each with its own kernel, and no test inside. Up to 28 literals, in fours, are better still on x86-64 but need 32-byte copies, which cost ARM 5–9%.

**Offset classes.** Two bits choose a repeat, a 16-bit or a 24-bit offset. A class byte covers four commands, so a single table-driven byte permutation unpacks their offsets, resolves their repeats and yields the next repeats. Repeats alone are worth 4–5%. The table is 8 KiB. Class 0 is the most recent repeat, so zero padding changes nothing.

**Complement codes.** With `2^24 + 31 − offset`, missing high bytes are `0xff` and the window limit is an OR. A corrupt offset therefore cannot exceed the window, and once a window of output exists no offset needs a check.

**Small frames have a layout of their own.** With a window of up to 64 KiB, two-byte offsets reach everywhere, and in 4 KB pieces 16–25% of LZ4's matches are less than 32 bytes back, which large frames give up for speed. So small frames, unless they have a dictionary, take offsets of one or two bytes, from 1 up. A match then goes through one more shuffle, by a table of how 32 bytes repeat at each distance, and that is kept out of large frames: the kernels are compiled for both. In pieces of 4, 16 and 64 KB of six files, level 0 now makes 2%, 6% and 9% smaller output than LZ4 and decodes 9%, 45% and 59% faster. The rule is one for the frame, not a flag for each block: repeats carry over from block to block, and a flag would have to be right about blocks that do not exist yet.

The size of these frames is mostly known and always small, so the encoder copies the input into its history and searches it to the last byte, over zeros that follow.

**Small frames start with code tables.** A hundred tokens cannot pay for a table of 40–80 bytes, so in 4 KB pieces most streams stayed uncoded, which was most of the distance to Zstandard, whose format has tables built in. Five streams do gain from one: together 3% at 4 KB, up to 7%, 1–2% at 16 KB, nothing at 64 KB. The 342 bytes were trained on files outside Silesia. They are read as a trained dictionary without content, so neither side has code for them. One table for all classes of tokens instead would have saved nothing.

**Validation by totals.** Sums over tokens and classes, taken before decoding, bound every stream and the output. The kernel has no other bounds checks. The last 32 output bytes use exact copies.

**Entropy blocks keep the layout, and with it the speed.** They hold the same commands, with three changes that cost at most a few percent of decode speed together:

- Four token tables, one per class: 0.2–0.3% of ratio over two.
- Literals may be stored as differences from the byte at the last offset, chosen per block from a sample of an eighth of them: 0.9–2.6%.
- A command without literals or match would be useless, so its token means 16 literals: 0.1–0.3%, and 2–4% fewer commands.

Version 2 went further, with lengths continued in streams of their own (+1.4–1.7%) and offsets down to 8 (+0.7–0.8%). It decoded at 68–73% of this speed with AVX-512 and 56–63% with AVX2, below LZ4, and better parsing recovered most of the ratio.

**Decoding time has a price.** What saves too little is stored, and a stored byte costs next to nothing. The encoder weighs that at two places, by the share of its bytes that something must save:

| | Huffman unit | LZ block |
|---|---:|---:|
| Levels −3 to −1 | 8% | 12.5% |
| Levels 0 to 3 | 8% | 4% |
| Levels 4 to 12 | 4% | 4% |
| Light entropy coding | 25% | as above |

*Light* is nothing but that higher price, so it needs no format of its own. An entropy block without a single coded unit decodes only 3% slower than a raw one, because its layout is the same and stored units are read in place. At level 6, a quarter leaves tokens (66% saved for class 0, some 40% for others) and the high bytes of far offsets (44%) coded, but only a tenth of the literals. The optimal parser adds the price to its own; the lazy one gained nothing from other weights.

**One kernel for both modes.** Entropy coding only changes where the streams come from: planes and tokens are decoded and merged into the layout the kernel reads. Length escapes inside it, tested per command or per group, were slower. It resolves offsets one group ahead, because their latency otherwise shows after each mispredict, and keeps its cursors in locals: passing the state struct to the cold path by reference cost 15%.

**Twelve Huffman lanes**, as many as registers allow. Each lane's bits need one; the output, the index mask, a scratch and the stack pointer take the other four, so the decoding table lives in the stack frame. Bare decoding speed with 8, 9, 10 and 11 lanes was 4.35, 4.65, 4.89 and 5.04 GB/s; 12 are 4% faster than 11, and 13, with the mask in memory, 16% slower. A lane costs 0.01–0.02% in size.

Lanes are decoded in groups of five or six symbols, as many as a load is sure to hold. Lanes may run into one another: only the end of the input limits them, tested once for a run of groups by the furthest lane. The last group writes up to 72 bytes past the unit, and what it read there is taken off again before each lane's size is checked. That leaves one loop per architecture, with no cases for the rest. A lane's next code starts at bit 1, so that masking yields the table entry's place in bytes: with a scaled index instead, a Graviton3 takes 22% longer.

**Threads by jobs, joined before the call returns.** Jobs are 4 MiB, or a window if that is larger, wherever input arrives from, so their number does not show in the output. Each indexes an eighth of a job before its start at levels up to 4, a quarter above; more costs about as much speed per byte saved as the next level does. A restart takes one byte. The checksum is linear in what came before, so each job hashes its own blocks and one multiplication joins it. Long matches are found on one thread, faster than the jobs can use them. There is no pool: starting threads takes microseconds and jobs take milliseconds, and nothing outlives the call.

**One set of lanes per block.** Its units share twelve lanes, each going on where the one before stopped, so their sizes are stored once instead of up to a dozen times. That makes messages of 1–4 KB up to 6% smaller and large files 0.1%, at the same speed. Sizes are stored as the least and what each lane has more, in equally many bits.

**Dictionaries are history.** What both sides know counts as output before the frame, so the kernels need no second place to copy from: the decoder keeps the dictionary in front of its buffer and copies each frame out. The encoder indexes it once. After a short frame it restores only the table slots that frame can have touched, which beats copying the tables back up to 1/64 of their size.

A trained dictionary also brings a code table per stream, for frames too short to pay for their own. On messages of 1–4 KB that saves another 5–14% at levels 3 and up, and decoding gets faster, since these tables are made only once. Starting a unit takes time as well, so the encoder charges 24 bytes for one with a new table and 8 for one with a ready one. That costs up to 3% in size against no charge, and gains 14–79% in decode speed.

The optimal parser takes its first prices from the same tables, a code of n bits standing for 2^-n of the symbols: 1–7% smaller. One pass of pricing then does what took two, 30–45% faster for 0.1–0.2% of size.

Training picks segments of the samples by how many samples share their eight-byte strings, a stretch at a time, as Zstandard's COVER does. It tries lengths of 32 to 2048 and keeps the one that compresses the samples best.

**Three tiers on x86-64**, as in its levels v2, v3 and v4: SSE4.1, AVX2 with BMI2, and AVX-512 with VBMI. They differ in how 32 bytes are permuted, copied and four tokens split; the kernel around that is written once. SSE4.1 is worth its few lines: it decodes at 14.1 GB/s at level 0 and 12.2 at level 6 where plain C reaches 5.2 and 4.7, and LZ4 7.9, on the six files above. The same code compiled for AVX2 would be as fast as 256-bit vectors with Clang, but 3–4% slower with GCC. v1, processors before 2008, runs plain C. Match addresses are formed from the code in one step: going through the offset costs 7–13%.

**MSVC** gets the same kernels from the same text, as everything but Huffman decoding is written with intrinsics. It has no assembly for x86-64, so Huffman lanes are decoded in C there, six at a time, with `lzcnt` and `shrx` from v3 on: `bsr` alone made that several times slower. On an EPYC 7763 it decodes raw frames as fast as Clang does and entropy-coded ones 14–22% slower. It vectorizes few loops by itself, so those that matter use intrinsics. Clang for Windows gets everything. No name in the header may be one that `windows.h` defines, such as `small`.

**NEON, by a different schedule.** ARM cores wait longer for their last-level cache and look less far ahead, so that kernel resolves offsets sixteen groups early and prefetches them. Resolving and copying share one loop, because each uses cycles the other leaves idle. In raw blocks that gains 31% at level 6 and 2% at level 1 on a Neoverse N2, over one group ahead; a V3, with three times the cache, gains nothing at level 6 and loses 8% at level 1. On an N2, 16 to 48 groups are alike; on Graviton3, 4 and 5, sixteen are the best or within 3% of it, and without prefetching level 6 is 13–21% slower. Where matches are mostly near, all that is wasted work: raw blocks with fewer than three far offsets in sixteen commands use a second kernel that resolves one group ahead, in 18.6 instructions per command instead of 28.8. It is 3–5% faster on Graviton4 and 2–10% on Graviton5 at levels −3 to 1. All small frames use it too, which makes entropy-coded ones of 64 KB 6–8% faster. Huffman lanes are inline assembly: all twelve fit in registers, but Clang spills them and gets half the speed.

**No SVE.** Compilers gain nothing from it, neither from the 256-bit vectors of Graviton3 nor from SVE2's 128 bits on Graviton4 and 5. The one candidate for hand-written code was Huffman decoding with gathers, which has registers for 24 or 36 lanes. At best it takes 37%, 46% and 72% longer than the scalar loop on Graviton3, 4 and 5.

**Speed must not hang on flags.** Users compile a header-only library with their own. At `-O2` GCC neither vectorizes the passes over tokens and planes nor unrolls the kernel's four commands, which cost 30% of the speed of entropy decoding, so the passes are compiled at `-O3` regardless and the commands are written out.

**Varint headers, compact tables, free unit boundaries.** A small frame needs about 12 bytes around its payload and a table 20–90. The last unit of a stream has no need to give its size. The encoder splits each stream wherever new tables pay for themselves.

**Copy blocks** take long matches out of the command stream at any distance, including below 32. In raw mode they cut some files into thousands of blocks of a few commands, so those go through the kernel too. Only at the very end of the input, where the kernel would read too far, are they decoded one by one: 9–14% at levels 0 and 1.

**One C11 header.** The library is to run wherever Zstandard and LZ4 do, so it is `izc.h`, also valid C++, with `izc.hpp` as a thin layer of spans and exceptions over it. It replaced a C++23 implementation, whose output it matched byte for byte and whose speed it keeps within a few per cent. Constant arguments to inlined functions replace the templates. GCC and Clang extensions carry the fast paths, and `IZC_PORTABLE` leaves plain C. Vectors are picked at run time in the encoder too, so a build for any x86-64 is 38–47% faster at levels 10–12 than the C++ one was.

**Chunks.** The encoder works through 1 MiB at a time, with positions that keep counting, so that a stream takes the same path as a whole input and writes the same bytes. Ending matches and blocks there costs less than 0.05% in size and no speed. A stream waits for 256 bytes beyond a chunk, as far as the matchers look. After a flush they search up to the last eight bytes, over zeros that follow; only binary trees must not see those, nor keep suffixes whose order the next input will decide.

**The checksum** hashes whole blocks and folds the hashes. Hashing the output as one string would need a buffered state in the decoder and could not run in parallel. XXH3 runs at 64–88 GB/s, which costs 15% of the fastest decoding and 4–8% at most levels.

**Memory follows the level.** Windows are 1 MiB up to level 1, 2 MiB up to level 4, 4 MiB up to level 11 and 16 MiB at level 12. Narrower ones at the low levels cost up to 0.1% in size on Silesia and up to 1% elsewhere. A block is no larger than the window, or 128 KiB if that is more, so a streaming decoder needs the window and one block. Raw blocks of 128 KiB cost 0.02%; entropy-coded ones stay at 1 MiB, since 256 KiB would slow decoding by 10–12%. A block also ends once it has a command for every four bytes, where the densest real one averages 6.5, and lanes have room for twice what is worth coding. What has to be reserved but is rarely touched is kept out of huge pages. Compressing 50 MB takes 0.4 MiB at level 0 where it took 10, and 2.7 MiB instead of 19 at level 1 with entropy coding.

**Copies up to 2 GiB back.** Commands reach 16 MiB, since wider offsets would slow every one of them. Copy blocks spell out their distance, so there it is free.

The encoder looks that far on request, or for a dictionary larger than the level's window. It samples one position in 64 by content, which finds the same places in both copies however they are shifted, and vectorizes; a hash of 32 bytes there is looked up in a table of 8 bytes per 64 of history. Long matches from more than 4 MiB back become copies, even where commands would reach, since the other tables have forgotten most of that. A copy ends a block, so it has to be 128 bytes long, or 256 with entropy coding. Ten releases of Zstandard in one file, 77 MB, take a ratio of 26.6 at level 6 instead of 4.4, more than twice as fast. Offsets of up to 16 MiB make other data decode up to 20% slower, hence only on request.

**Huffman tables by doubling.** Going up through the code lengths, what is filled repeats for the next bit, so each symbol is written once and the rest is `memcpy`. Filling every entry of a symbol separately made inputs of 1–8 KB take up to a quarter longer.

## Encoder

Below about 400 MB/s the search limits speed; above it, the wait for each match does. A sequence costs one or two mispredicted branches and a chain of dependent loads, some 100 cycles, however few instructions run. Levels −3 to 4 are built around that:

- Commands are written inside the matcher, in the cycles that would otherwise wait. The write cursor lives in registers, and a repeat, a near and a far offset are told apart without a branch.
- Lengths come from one vector compare, backward extension from one eight-byte compare.
- A match is given up for a longer one at the next position or two, which raises the ratio and, with fewer sequences, costs almost no speed. A single compare just past the current length rejects most rivals.
- Levels 3 and 4 keep two and four positions in a slot: more candidates for the same cache miss, stored with one shift. Four beat two in a table of four times the size.
- Slots of several positions are prefetched eight positions ahead: 3–10% at level 4, a loss with single positions.
- Three positions of each match are stored: two and four bytes after its start and two before its end. The one after four bytes is worth 0.5% and free; more cost as much as they gain.

Levels −3 to −1 start with strides of 17, 9 and 3 bytes in the search of level 0. That alone makes decoding slower, since literals take many commands; long tokens and storing blocks that save less than an eighth more than make up for it.

A block costs time too, to check and to start. Raw blocks therefore take runs of up to 1024 literals at levels below 0 and 640 above, where it was 256 and 160. For 0.4–0.7% of size below 0, decoding gains 7–16% on x86-64 and 2–5% on ARM; for 0.6%, 0.3% and 0.1% at levels 1, 2 and 3 it gains 6%, 5% and 2%, on ARM 1–3%. Level 0 stays at 160, because its ratio should not fall below LZ4's.

**With entropy coding, fewer matches make decoding slower.** A coded byte takes 0.22–0.27 ns at any level, and copying about the same time per output byte, so what counts is how many bytes are coded: 0.59 per output byte with the longest strides, 0.24 at level 9. Zstandard escapes this only by leaving literals uncoded below level 1; made to code them, it decodes `--fast=20` at 2.5 GB/s instead of 4.7. Hence level −3 takes the strides of −2 here, which makes files 7% smaller and decoding 7% faster for 3% of the compression speed. Longer strides than raw blocks have, as levels up to 0 once took, are worse still.

For the same reason a unit has to save 8% up to level 3. Against 4% that costs 0.4–0.8% of ratio at levels 0 to 3 and decodes 3–6% faster. Level 9 would gain 8% for 1.1%, but Zstandard is too close there.

Levels 5–10 draw on one structure: rows of twelve positions, a cache line each, found by a hash of five bytes. Two one-byte tags keep candidates out of the cache. One covers the five bytes. The other covers the two that follow, in the byte of each position that a 24-bit window leaves free. Only the nearest candidate and those that match seven bytes are visited; ignoring the rest costs about 0.1% in size.

A position is not stored when the newest in its row is equal and less than 32 bytes back. That is a branch, distance first: it fails almost always, or in a run almost never. As a select it made every store to a row wait for the one before, which halved the speed on short patterns and cost ordinary files a few percent.

Levels 5–9 take the match that saves the most bits, at prices that differ between raw and entropy-coded output, after a look at the next position or two unless it is long already: 8 bytes at level 5, up to 48 at level 9. Levels 7–9 also try the latest nearby position with four equal bytes, worth 0.5%. Level 9 alternates between two neighbouring rows, for twice the candidates: +0.85% ratio for a quarter of the speed.

**Matches that decode slowly cost more** in raw blocks from level 1 up. One from the last 64 bytes waits for stores that are still on their way to the cache; one from more than 1 MiB back may miss it. At levels 1–4 they have to be four bytes longer than others. Above, both pay about a byte, and at levels 5–9 a far match pays another where the literals it replaces would have fitted the next token anyway. On Zen 5, the first 16 MB of each file of Silesia decode 5–9% faster for 0.3–1.1% of ratio, a second corpus of binaries, logs and JSON 12–15% for 0.4–1.0%. Levels 5–9 compress 3–7% slower. Levels 1–4 gain 2–4% and 5% for 0.3–0.45% and 0.8–1.2%, and compress as fast as before. A higher price for all matches gave 5–10% for 1.2–1.8%. Level 0 trades worse, as does entropy coding, and both go without; the levels below find only long matches.

Levels 10–12 take the cheapest path through each 64 KiB segment, with repeats tracked along every path; with entropy on, prices follow the statistics of earlier segments. Level 10 searches the rows, 11 and 12 binary trees. At equal cost in ratio, rows are faster than shallow trees. Without matches of three and four bytes (1.6%) and matches that start inside the one before (2.6%), the path would be no smaller than the lazy one.

Mispredicted branches took up to half the time of these searches, so:

- At level 10, rows are probed a batch ahead of comparing, and a position keeps two matches, the nearest and the longest, chosen by selects.
- The costs of the next 32 positions slide through registers. In memory, overlapping vectors would make each position wait for the last.
- Only repeats are tested with a branch. They depend on the path taken, and predicting that they fail lets the next position start early.

Suffixes with different hashes live in different trees, so eight searches run interleaved in any order. Child selection is by index, not by branch.

Entropy coding adds about 0.4 ns per input byte. Code lengths come from Huffman's algorithm on two queues; lengths past the limit are then repaired at the least cost, within 0.01% of package-merge and several times faster. Tables are priced above their size when deciding where statistics change, since each takes as long to build as thousands of symbols take to code; that costs 0.05% in size and speeds up both directions.

## Testing

- `format` decodes random valid frames, most of them unlike anything the encoder writes, and compares each kernel with a naive decoder written from FORMAT.md.
- `safety` and the decoding fuzzer feed corrupt frames to buffers that end where memory does. Test buffers also lie at the lowest free addresses: the decoder's pointers to before the history wrap around zero there, so code may compare distances but never such pointers. As in LZ4 and Zstandard, that wrapping is the one finding of the undefined-behaviour sanitizer that is let through; any other fails the test.
- `window` plants matches at the reach of every window, one byte within it and up to 34 around it, in one call and in streams whose history slides, and reads from the frame how far commands and copies went. With `IZC_LARGE_TESTS` that goes up to the largest window, 1 GiB, and `large` crosses 2 and 4 GiB.
- The encoding fuzzer takes its input as a program that writes the data, so that 2 KB make up to half a megabyte. With smaller chunks and jobs than usual, that suffices for histories to slide and for threads and restarts.
- `slide` and `threads` do the same at real sizes, the latter also under ThreadSanitizer.
- `IZC_ASSERT` checks, once for each block and before the decoder fills its buffers, that there is room for whatever may still come, as Rust does. It stops the program, in releases too, since it takes no measurable time. Parts of one allocation overrun each other unseen by sanitizers, and only on rare input; that their sizes contradict each other shows on any. Only a bug in IZC can fail it: corrupt input is an error like any other. Accesses inside the hot loops are not checked: in Rust a proof takes the place of that, in C only tests.
- `codec` includes what no file is made of: one byte, noise, bits, counters, and samples with a match of two or three bytes for each byte of noise, which take the most commands.
- Before a release, run the workflow `codec` by hand or push the tag, and wait for its job `large`: everything past 2 GiB in C and Rust, in up to 7 GB of memory. It also prints the speed of both on data that no file is made of. Read that: a loop may be slow only there, and no limit tells a slow loop from a slow machine. Locally, that is `IZC_LARGE_TESTS`, and in `rust/compare` `cargo test --release -- --ignored --nocapture --test-threads 1`.

## Limits

Decoding is bound by memory: 0.4–0.5 demand fills from L3 per command. If every match source were cached, a 4 MiB window would decode 18% faster and a 16 MiB window 42% faster. Neither resolving further ahead nor prefetching captured any of it; a price on far matches, below, does some. Window size is the useful control, hence 4 MiB up to level 11, and less below level 5.

## Rejected, with measurements

- Windows of 64 KiB to 1 MiB at level 0, meant to keep match sources in L2: up to 5% off the ratio, decode unchanged. Smaller hash tables there gain no more than longer strides do.
- Repeat flags in the token, or scalar repeat selection: decode −17 to −37%.
- In raw blocks of large frames, a least offset of 16 instead of 32: −0.8% size, −2 to −4% decode; in entropy blocks −0.55 to −0.85%, −7 to −9%. Offsets 8–31 for matches no longer than the offset: −0.6 to −0.9%, −5 to −10%, from loads that wait for the stores before them. Offsets below 32 at a price of a byte: −0.3% on Silesia and −1.3 to −1.9% on binaries and text formats, for an estimated 2–3% of decode, up to 7% on binaries. That is the rate at which the price on slow matches trades already, without another format. Subtractive literals in raw blocks: −0.6%, −4%.
- 64-byte match copies: decode −8 to −11%, as much as the 9% fewer commands gain.
- In entropy blocks, a third repeat, and tokens split into their two fields: not worth their cost.
- 12- or 14-bit near class, 4/4 and 2/6 tokens, offsets conditioned on length, logarithmic offset buckets: no gain.
- FSE instead of Huffman: at most 0.2% on tokens. Two-symbol literal lookup: only 12–18% of pairs fit.
- A separate stream for the first literal after a match: no gain at levels 6 and 7 beside differences.
- One 16-byte copy with a cold second half: decode −18%.
- Levels 0–4: separate tables of long and short prefixes (Zstandard's approach there) land on the frontier of a single table and below pairs. Refusing short matches at far offsets, tags in place of a compare with the input, windows below 4 MiB and huge pages for the table gained no speed.
- Levels 5–9: probing sixteen positions ahead of the parser (−15% speed), scoring a fixed set of candidates without branches (−8%), starting a match inside the one before (+0.3% ratio for −25% speed), and prices fitted to each file (+0.2% at best).
- Level 10: at most four candidates (−0.9% ratio), no search in the middle of matches (−0.4% or worse), direct tables in place of rows, and smaller segments: all below the frontier.
- Levels 10–12: carrying a runner-up, the cheapest path to each position whose repeat is another one, to offer a match with that repeat. Output gets 0.5% smaller at levels 11 and 12 for 5–10% of the speed, 0.2–0.4% for 12% at level 10. Fewer tree nodes give up about as much for raw output and half as much with entropy coding, so at equal speed 0.1% and 0.25% remain. Four runners-up save at most 0.3% more, for half as much time again.
- Levels 11 and 12: trees by five or six bytes instead of four, even with a table of the nearest four-byte matches (0–5% faster at equal size, raw only), shallow searches inside long matches (no better than fewer nodes everywhere), more or fewer than eight walks at once, and a better choice between literals and their differences (0.02%).
- Code tables that depend on the previous symbol. Lanes that each read a stretch of their own could know it for free, and entries have four bits left to name the next table. With 2, 4 or 8 tables for each stream, that saves 0.8%, 1.05% or 1.1% at level 12, two fifths of it in literals. But it takes two or three instructions more for each symbol, on top of four, in a loop that is 30–40% of decoding and has no register left. Knowing the true previous byte, which would tie literals to the execution of matches, saves 1.3%.
- Assembling offsets with overlapping 4-byte stores and summing tokens eight at a time: decode −3 to −6%.

## Rust

`rust/` is the whole library again, with the same output, byte for byte: dictionaries, training, streams, threads, far copies, and inputs of any size. It has the same kernels for x86-64 and NEON. A change to either goes with the same change to the other. `rust/compare` holds them together, as there is one right output for any input:

- Output, errors and their texts are compared on random inputs and settings, damaged frames, streams past 2 GiB, and calls in any order with arguments of any kind.
- `cargo +nightly fuzz run same --no-trace-compares -- -max_len=3000 -len_control=0`, in `rust`, has a fuzzer choose those calls. It sees the branches of both libraries, so one that only C or only Rust has draws it there.
- `--cfg izc_tier="0"`, `"1"` and `"2"` in `RUSTFLAGS` make Rust run as on older processors. C's own tests do so for C.
- A function, option or error that only C has fails the test `complete` until it is compared.
- `coverage.sh` lists the lines of both that no comparison ran. On one machine, only code for other processors should be left. Look at it after adding anything.

Unsafe code has to pay for itself, be easy to follow, and be proven if it goes through pointers. Without the feature `fast`, the compiler forbids it altogether. With it, there are seven places:

| Unsafe | Why it is sound | Without it |
|---|---|---|
| the loop that copies literals and matches, one for all tiers | proven by Kani | raw decoding −20 to −24% |
| Huffman decoding in assembly | proven by Z3, of the machine code | entropy decoding −16 to −23% |
| positions, tables, streams and trees of the encoder, without checks | proven by Kani | levels −3 to 4 −8 to −16%, 5 to 9 −2 to −5%, 11 −11% |
| calls of functions compiled for a tier of processors | one macro, which asked for the same features | no vectors |
| casts between vectors and arrays | plain bits of one size, checked when compiled | no vectors |
| prefetches | they may take any address | levels 5–9 −6 to −8% |
| comparing 16 or 32 bytes with SSE2 or NEON, in the encoder | every x86-64 has the one, and code for ARM is compiled for the other | levels 0–4 −10 to −23% |

The first two are all that a hostile frame could reach through pointers, and the third is all that hostile input to the encoder could. The other four touch no memory.

- **The loop** does the work of the one in C, step by step. On ARM the one difference is that it keeps offsets of the sixteen groups ahead, not addresses: what it prefetches is a guess that nothing relies on. A block's lengths and literals are added up once, a walk back from its end finds the first groups that surely have 32 bytes of output behind them, and for these the loop checks nothing but offsets. That is only sound if the sums are, over blocks of any length, so this is what `proofs.rs` proves, with Kani:
  - The loops that add up are right, by induction. So is the walk back.
  - A group with room for what its fields say stays in every stream and in the output, and ends where the sums say. This holds for each tier and layout, any state and any input.
  - So the loop over groups always has that room, also by induction, and so does all that surrounds it. This starts from no more than what `Streams` asserts when it is made and executed.
  - The vector code that finds offsets does what the plain one does. Instructions that Kani lacks, and all of NEON, as it runs on x86-64, have models, which a test holds against the processor.
  - The safe code around the loop does not panic either.

  `cargo kani -j 4` runs all 175 proofs, the encoder's included, in 49 minutes, with up to 6 GB each. The induction over groups is spelled out by hand in `walk_`, `read_` and `careful_`, as Kani's own loop contracts ran out of time there. Streams and output are taken to be under 2^40 bytes.
- **The assembly.** `proofs/twelve.py` runs the compiled instructions on symbols, once into the loop and once around it from any state that its invariant allows: each access is in the input, the output, the table or the frame, and registers and stack are given back. It knows x86-64 and ARM, and takes a quarter of a minute for each.
- **The encoder** keeps what it relies on in types that only `known.rs` and its parts can make: a position with enough input behind it, a table that holds nothing else, a block's streams with room for every command that may come, a walk through a tree. A constructor checks, in a loop if it has to, and no operation checks again. Each is free of loops, or has few turns, and is proven to stay in bounds from any state its type allows, and to leave one, so the matchers around them can loop as they like in safe code. A position belongs to one input and a slot to one table, by a lifetime that no other has: mixing them does not compile. Tests without optimization check every access again. A new kind of unchecked access goes there, with its proof.
- Bugs planted in any of the three are found. No proof covers compilers, processors, or panics in the safe code that reads headers and tables, where a panic is the worst that can happen. For that there is the fuzzer above, and for aliasing `cargo +nightly miri test`, which knows neither the assembly nor AVX-512, and was not run for ARM.
- A claimed size is not believed: `decompress` refuses more than 2^20 bytes for each of the frame's own before it takes memory, in C++ as well.
- The rest is safe code: which match to take, prices, code tables, and whatever reads headers, tables or lengths.
- On Zen 5, in default builds, files decode 1% slower than in C at level 0 and 3–8% faster elsewhere, frames of 4 KB 1–11% slower. The encoder is 2% slower on average than Clang's of the C code: 8% at level 0, up to 4% at most others, 8% faster at level 9. Against GCC's it is between 5% slower, at level 7, and 7% faster, at 2 and 4. Messages of 4 KB compress 24% slower at level −3, 11% at level 0, and from 10% slower to 10% faster above. Without any checks at all the fast levels stay 4–7% behind, so the rest is how compilers arrange the same work. On Graviton3 to 5 files decode 0–4% slower than in C, or between 3% slower and 5% faster when built for the processor, frames of 1 KB up to 10% slower, and the encoder was 9–17% slower, though 15% faster at levels 11 and 12 on Graviton3, when it still checked everything.

**Where Rust and C, or Clang and GCC, differ much on the same loop, the source is worth a look.** What came of it:

- A value that is written in parts and then loaded whole waits until every store before it is done, those of the last block included. Rust wrote a block's header in parts because an error would share its bytes, and two positions singly that it then loaded as one vector. Without that, repeated blocks decode 20% faster and `mr` at level 0 10%. Such a wait shows as one instruction that takes most of its function's time.
- A condition that hardly ever changes is for a branch, as in rows above; one like a coin toss is not. GCC makes branches of selects even so, but not of masks: a fifth of its speed at level 10.
- What is known already need not be checked again: a table remembers the greatest position it may hold, so only what other levels wrote is looked through.
- Pricing a code takes AVX2 or AVX-512 to be quick, in C as in Rust.

## Open

- Small messages at high levels. With dictionaries of 110 KB, Zstandard 19 makes messages of 1–4 KB 6–10% smaller than level 12. Offsets take two or three bytes where Zstandard spends bits.
- Raw frames as fast as ZXC on ARM, which decodes up to 19% faster at similar ratios on Graviton3 to 5, or as misa77, up to 35%; on x86-64 IZC leads the one and is level with the other. Its commands are longer, 35 bytes against 18 at level −2 before long tokens, in 9.5 cycles against 6.7, although it mispredicts ten times as often. Of our time per command, 10–15% is latency of the match source.
- Entropy-coded frames as fast as LZ4 on ARM. From level 0 up they reach 68–88% of its speed on Graviton3 to 5. At level 1 the Huffman loop alone takes 58–67% of LZ4's time. Its issue width and its chains of dependent loads limit it about equally, so little is left: two units at once, 24 lanes, would make it 7–10% faster, or decoding 3–5%, for the trouble of pairing streams of different lengths.
