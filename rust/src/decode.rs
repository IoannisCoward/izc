//! Frames and blocks.
use std::{ops::Range, sync::Arc};
use crate::{Block, Dictionary, Error, Info, Input, LZ, Next, RAW, Step, SUBTRACTED, dictionary::COMMON, hash, huffman::{self, Book, Lanes}, kernel::{Classes, Fields, SLACK, State, Streams}, largest, near_bytes, wide::{piece, tiers}, CODES};

#[cfg(all(target_arch = "x86_64", feature = "fast"))]
mod x86 {
    use crate::{load64, wide::cast};
    use std::arch::x86_64::*;
    #[target_feature(enable = "sse4.1")]
    pub(super) fn merge2(classes: &[u8], from: [&[u8]; 4], out: &mut [u8]) {
        super::merge_with(classes, from, out, #[inline(always)] |next, place| _mm_cvtsi128_si32(_mm_shuffle_epi8(cast(next), _mm_cvtsi32_si128(i32::from_le_bytes(place)))).to_le_bytes());
    }
    #[target_feature(enable = "bmi2,popcnt,avx512f,avx512bw,avx512vbmi2")]
    pub(super) fn merge4(classes: &[u8], [mut a, mut b, mut c, mut d]: [&[u8]; 4], out: &mut [u8]) {
        const EVEN: u64 = 0x5555555555555555;
        for (x, out) in classes.as_chunks::<16>().0.iter().zip(out.as_chunks_mut::<64>().0) {
            let (k, l) = (load64(x, 0), load64(x, 8));
            let (low, high) = (_pext_u64(k, EVEN) | _pext_u64(l, EVEN) << 32, _pext_u64(k, !EVEN) | _pext_u64(l, !EVEN) << 32); let mut merged = _mm512_setzero_si512();
            macro_rules! expand { ($from:ident, $mask:expr) => { let mask = $mask; merged = _mm512_mask_expand_epi8(merged, mask, cast(*$from.first_chunk::<64>().unwrap())); $from = &$from[mask.count_ones() as usize..] } }
            expand!(a, !(low | high)); expand!(b, low & !high); expand!(c, high & !low); expand!(d, low & high); *out = cast(merged);
        }
    }
}
#[cfg(all(target_arch = "aarch64", target_feature = "neon", feature = "fast"))]
mod arm {
    use crate::{load64, wide::cast};
    use std::arch::aarch64::*;
    // `PLACES` with counts of a byte each.
    static CONTROLS: [[u8; 8]; 256] = { let mut all = [[0; 8]; 256]; let mut class = 0; while class < 256 { let (p, n) = super::PLACES[class]; all[class] = [p[0], p[1], p[2], p[3], n as u8, (n >> 16) as u8, (n >> 32) as u8, (n >> 48) as u8]; class += 1 } all };
    #[target_feature(enable = "neon")]
    pub(super) fn merge(classes: &[u8], [mut a, mut b, mut c, mut d]: [&[u8]; 4], out: &mut [u8]) {
        let zero = vdupq_n_u8(0); let quad = cast([0u32, 0x04040404, 0x08080808, 0x0c0c0c0c]); let streams = cast([0x24180c00u32; 4]);  // They lie 16 bytes apart here, not four.
        for (x, out) in classes.as_chunks::<4>().0.iter().zip(out.as_chunks_mut::<16>().0) {
            let [i, j, k, l] = x.map(|x| load64(&CONTROLS[x as usize], 0)); let (x, y) = (cast([i, j]), cast([k, l]));
            // A quad's places count from what the quads before took of each class.
            let (place, taken): (uint8x16_t, uint8x16_t) = (cast(vuzp1q_u32(x, y)), cast(vuzp2q_u32(x, y))); let taken = vaddq_u8(taken, vextq_u8::<12>(zero, taken)); let taken = vaddq_u8(taken, vextq_u8::<8>(zero, taken)); let base = vaddq_u8(vextq_u8::<12>(zero, taken), streams);
            let next = uint8x16x4_t(cast(*a.first_chunk::<16>().unwrap()), cast(*b.first_chunk::<16>().unwrap()), cast(*c.first_chunk::<16>().unwrap()), cast(*d.first_chunk::<16>().unwrap())); *out = cast(vqtbl4q_u8(next, vaddq_u8(place, vqtbl1q_u8(base, vorrq_u8(vshrq_n_u8::<2>(place), quad)))));
            let [n, m, k, l] = vgetq_lane_u32::<3>(cast(taken)).to_le_bytes(); (a, b, c, d) = (&a[n as usize..], &b[m as usize..], &c[k as usize..], &d[l as usize..]);
        }
    }
}
// Tokens of the four classes, in the order of the classes. 64 bytes are accessed at once.
tiers!(fn merge(n: usize, classes: &[u8], from: [&[u8]; 4], out: &mut [u8]) {
    3 => x86::merge4(classes, from, &mut out[..n.next_multiple_of(64)]),
    2 => x86::merge2(classes, from, &mut out[..n.next_multiple_of(4)]),
    1 => x86::merge2(classes, from, &mut out[..n.next_multiple_of(4)]),
    neon => arm::merge(classes, from, &mut out[..n.next_multiple_of(16)]),
    _ => merge_with(classes, from, &mut out[..n.next_multiple_of(4)], |next, place| std::array::from_fn(|k| next[place[k] as usize])),
});
// For four classes: which of the next four tokens of every class, side by side, are theirs, and how far each class advances.
static PLACES: [([u8; 4], u64); 256] = {
    let mut all = [([0; 4], 0); 256]; let mut class = 0;
    while class < 256 { let (mut place, mut count, mut i) = ([0; 4], [0; 4], 0); while i < 4 { let k = class >> (2 * i) & 3; place[i] = 4 * k as u8 + count[k]; count[k] += 1; i += 1 } all[class] = (place, count[0] as u64 | (count[1] as u64) << 16 | (count[2] as u64) << 32 | (count[3] as u64) << 48); class += 1 }
    all
};
#[inline(always)]
fn merge_with(classes: &[u8], from: [&[u8]; 4], out: &mut [u8], pick: impl Fn([u8; 16], [u8; 4]) -> [u8; 4]) {
    let mut at = 0u64;  // Where each class is, in 16 bits: they are taken in runs short enough.
    let mut from = from; for (classes, out) in classes.chunks(1 << 13).zip(out.chunks_mut(1 << 15)) {
        for (&class, out) in classes.iter().zip(out.as_chunks_mut::<4>().0) {
            let (place, count) = PLACES[class as usize]; let next = std::array::from_fn::<[u8; 4], 4, _>(|k| *piece(from[k], (at >> (16 * k)) as usize & 0xffff).unwrap()); at += count;
            *out = pick(next.as_flattened().try_into().unwrap(), place);
        }
        for (k, from) in from.iter_mut().enumerate() { *from = &from[(at >> (16 * k)) as usize & 0xffff..] } at = 0;
    }
}
// LLVM vectorizes these, and nothing more general.
tiers!(fn weave2(a: &[u8], b: &[u8], out: &mut [u8]) { for ((x, a), b) in out.as_chunks_mut::<2>().0.iter_mut().zip(a).zip(b) { *x = [*a, *b] } });
tiers!(fn weave3(a: &[u8], b: &[u8], c: &[u8], out: &mut [u8]) { for (((x, a), b), c) in out.as_chunks_mut::<3>().0.iter_mut().zip(a).zip(b).zip(c) { *x = [*a, *b, *c] } });

// An entropy block's streams, which are decoded one after another.
struct Units<'a, 'b> { from: Input<'a>, lanes: Lanes<'a>, books: &'b mut [Book; 12], own: &'b mut u16, first: Option<&'b [Book; 12]> }
fn room<'a>(pool: &mut &'a mut [u8], n: usize) -> &'a mut [u8] { pool.split_off_mut(..n + huffman::SLACK).unwrap() }
impl<'a> Units<'a, '_> {
    // A stream of n bytes, with SLACK behind it: a part of the input, if it is there as it is.
    fn stream<'s>(&mut self, which: usize, pool: &mut &'s mut [u8], n: usize) -> Result<&'s [u8], Error> where 'a: 's {
        let mut peek = self.from; if n > 0 && peek.varint()? == 0 && peek.0.len() >= n + SLACK { let s = &peek.0[..n + SLACK]; self.from.0 = &peek.0[n..]; return Ok(s) }
        let (out, mut at) = (room(pool, n), 0);
        while at < n {
            let head = self.from.varint()?; let count = if head < 4 { n - at } else { usize::try_from(head >> 2).unwrap_or(usize::MAX) }; if count > n - at { return Err(Error::Corrupt) }
            let to = &mut out[at..]; at += count;
            match head & 3 {
                0 => to[..count].copy_from_slice(self.from.take(count)?),
                1 => to[..count].fill(self.from.byte()?),
                k => {
                    if k == 2 { self.books[which].read(&mut self.from)?; *self.own |= 1 << which }
                    let books = if *self.own >> which & 1 != 0 { Some(&*self.books) } else { self.first }; self.lanes.decode(books.map(|b| &b[which]).filter(|b| b.longest > 0).ok_or(Error::Corrupt)?, to, count)?
                }
            }
        }
        Ok(out)
    }
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Stage { #[default] Frame, Block, Check, Payload, Skipped, Done, Failed }

/// Decodes frames, one after another, and keeps its memory.
pub struct Decoder {
    // `own` has a bit for each of the books that came in this frame. Others are what it started with, if anything.
    books: Box<[Book; 12]>, own: u16, keep: Vec<u8>, spare: Vec<u8>, padded: Vec<u8>, dictionary: Option<Arc<Dictionary>>,
    // Streaming: the frame, a header or payload that arrives in pieces, and history, of which `reach` bytes precede every block and move to the
    // front once it is past `limit`. It starts with `primed` bytes of the dictionary.
    stage: Stage, frame: Info, next: Block, left: Option<u64>, state: State, check: u64, pieces: Vec<u8>, history: Vec<u8>, reach: usize, limit: usize, primed: usize, widest: u32,
}
impl Default for Decoder { fn default() -> Self { Self::new() } }
impl Decoder {
    pub fn new() -> Self {
        Decoder {
            books: Default::default(), own: 0, keep: Vec::new(), spare: Vec::new(), padded: Vec::new(), dictionary: None, stage: Stage::Frame, frame: Info::default(), next: Block::default(), left: None,
            state: State::new(0, 0), check: 0, pieces: Vec::new(), history: Vec::new(), reach: 0, limit: 0, primed: 0, widest: 27,
        }
    }
    /// For frames that name this dictionary.
    pub fn set_dictionary(&mut self, dictionary: Option<Arc<Dictionary>>) { self.dictionary = dictionary; self.primed = 0 }
    /// Streams refuse histories over 2^27 bytes unless allowed.
    pub fn allow(&mut self, window: u32) { self.widest = window }
    /// Starts a new frame, and is due after an error.
    pub fn reset(&mut self) { self.stage = Stage::Frame; self.pieces.clear() }

    /// Decodes the frame that `src` starts with, and returns how much it read and wrote. Abandons a stream.
    pub fn decompress(&mut self, src: &[u8], dst: &mut [u8]) -> Result<(usize, usize), Error> {
        self.reset(); let mut from = Input(src); let f = from.frame()?; if f.window == 0 { from.take(f.skip as usize)?; return Ok((src.len() - from.0.len(), 0)) }
        if f.size.is_some_and(|n| n > dst.len() as u64) { return Err(Error::Capacity) }
        if f.dictionary != 0 {
            // Matches need the dictionary right before the output.
            let (mut read, mut out) = (0, 0);
            loop {
                let step = self.push(&src[read..])?; read += step.read; let n = step.output.len(); dst.get_mut(out..out + n).ok_or(Error::Capacity)?.copy_from_slice(step.output); out += n;
                if step.done { return Ok((read, out)) } if n == 0 { return Err(Error::Truncated) }
            }
        }
        let end = f.size.map_or(dst.len(), |n| n as usize); let dst = &mut dst[..end]; let mut state = State::new(f.window, 0); let (mut check, mut b) = (0, Block::default()); self.own = 0;
        while f.size.is_none() || state.out < end {
            let begin = state.out;
            match from.block(f.size.map(|_| (end - begin) as u64), f.window, &mut b)? {
                Next::End => break,
                Next::Restart => { state.repeats = [CODES; 2]; self.own = 0 }
                Next::Block => {
                    if b.bytes > end - begin { return Err(Error::Capacity) }
                    let whole = from.0; from.take(b.payload)?; self.block(&f, &b, whole, dst, &mut state)?; if f.checksum { check = hash::check(check, &dst[begin..state.out]) }
                }
            }
        }
        if f.checksum && from.word()? != (check >> 32) as u32 { return Err(Error::Checksum) }
        Ok((src.len() - from.0.len(), state.out))
    }

    /// Takes the frame in pieces of any size. Each call reads some of `src` and may yield output; repeat with the rest until `done`.
    pub fn push(&mut self, src: &[u8]) -> Result<Step<'_>, Error> {
        let mut from = Input(src); let output = self.advance(&mut from).inspect_err(|_| self.stage = Stage::Failed)?;
        Ok(Step { read: src.len() - from.0.len(), output: &self.history[output], done: self.stage == Stage::Done })
    }
    fn advance(&mut self, src: &mut Input) -> Result<Range<usize>, Error> {
        while matches!(self.stage, Stage::Frame | Stage::Block | Stage::Check) {
            if self.pieces.is_empty() {
                let start = src.0; match self.header(src) { Err(Error::Truncated) => { self.pieces.extend_from_slice(start); src.0 = &[]; return Ok(0..0) } x => x? }
            } else {
                loop {
                    let Ok(b) = src.byte() else { return Ok(0..0) }; self.pieces.push(b);
                    let pieces = std::mem::take(&mut self.pieces); match self.header(&mut Input(&pieces)) { Err(Error::Truncated) => self.pieces = pieces, x => { x?; break } }
                }
            }
        }
        match self.stage {
            Stage::Done => return Ok(0..0),
            Stage::Failed => return Err(Error::Misuse),
            Stage::Skipped => { let left = self.left.unwrap(); let n = left.min(src.0.len() as u64); src.take(n as usize)?; self.left = Some(left - n); if left == n { self.stage = Stage::Done } return Ok(0..0) }
            _ => {}
        }
        let (f, b) = (self.frame, self.next); let mut pieces = std::mem::take(&mut self.pieces); let direct = pieces.is_empty() && src.0.len() >= b.payload;
        let whole = if direct { let x = src.0; src.take(b.payload)?; x } else {
            pieces.extend_from_slice(src.take(src.0.len().min(b.payload - pieces.len()))?); if pieces.len() < b.payload { self.pieces = pieces; return Ok(0..0) } &pieces
        };
        let mut history = std::mem::take(&mut self.history); if self.state.out >= self.limit { history.copy_within(self.state.out - self.reach..self.state.out, 0); self.state.out = self.reach; self.primed = 0 }
        let begin = self.state.out; let (low, end) = (begin.saturating_sub(self.reach), begin + b.bytes); let mut state = State { out: begin - low, ..self.state };
        let r = self.block(&f, &b, whole, &mut history[low..end + SLACK], &mut state); self.state = State { out: end, ..state }; self.history = history; r?;
        if f.checksum { self.check = hash::check(self.check, &self.history[begin..end]) } self.left = self.left.map(|n| n - b.bytes as u64); self.proceed(); Ok(begin..end)
    }
    fn proceed(&mut self) { self.stage = if self.left != Some(0) { Stage::Block } else { self.last() } }
    fn last(&self) -> Stage { if self.frame.checksum { Stage::Check } else { Stage::Done } }
    // Reads one, or fails and is to be called with more.
    fn header(&mut self, from: &mut Input) -> Result<(), Error> {
        match self.stage {
            Stage::Check => { if from.word()? != (self.check >> 32) as u32 { return Err(Error::Checksum) } self.stage = Stage::Done }
            Stage::Block => match from.block(self.left, self.frame.window, &mut self.next)? {
                Next::End => self.stage = self.last(),
                Next::Restart => { self.state.repeats = [CODES; 2]; self.own = 0 }
                Next::Block => self.stage = Stage::Payload,
            },
            _ => {
                let f = from.frame()?; self.frame = f; if f.window == 0 { self.left = Some(f.skip.into()); self.stage = Stage::Skipped; return Ok(()) }
                let known = if f.dictionary == 0 { None } else { Some(self.dictionary.clone().filter(|d| d.id() == f.dictionary).ok_or(Error::Dictionary)?) }; if f.window > self.widest { return Err(Error::Memory) }
                let block = largest(f.window); self.reach = (1 << f.window) + 32; let content = known.as_ref().map_or(&[][..], |d| d.content()); let content = &content[content.len().saturating_sub(self.reach)..];
                self.limit = f.size.map_or(usize::MAX, |n| usize::try_from(n).unwrap_or(usize::MAX).saturating_add(content.len())).min(self.reach + self.reach.max(block));
                let size = self.limit + block + SLACK; if self.history.len() < size { self.history.resize(size, 0) }
                // One frame after another finds the dictionary still there.
                if content.len() != self.primed { self.history[..content.len()].copy_from_slice(content); self.primed = content.len() }
                self.state = State::new(f.window, content.len()); self.own = 0; self.check = 0; self.left = f.size; self.proceed();
            }
        }
        Ok(())
    }

    // `whole` is the payload and what follows it.
    fn block(&mut self, f: &Info, b: &Block, whole: &[u8], out: &mut [u8], state: &mut State) -> Result<(), Error> {
        let at = state.out; let end = at + b.bytes;
        if b.mode >= LZ { return self.commands(f, b, whole, out, state).map_err(|_| Error::Corrupt) }  // All of the payload is there.
        state.out = end; if b.mode == RAW { out[at..end].copy_from_slice(&whole[..b.bytes]); return Ok(()) }
        if b.distance > at { return Err(Error::Corrupt) }
        let mut done = b.distance.min(b.bytes); out.copy_within(at - b.distance..at - b.distance + done, at);
        while done < b.bytes { let k = done.min(b.bytes - done); out.copy_within(at..at + k, at + done); done += k }
        Ok(())
    }

    fn commands(&mut self, f: &Info, b: &Block, whole: &[u8], out: &mut [u8], state: &mut State) -> Result<(), Error> {
        let small = f.window <= 16 && f.dictionary == 0; let (n, near, end) = (b.commands, near_bytes(small), state.out + b.bytes); let mut from = Input(&whole[..b.payload]);
        let (streams, stored, literals);
        if b.mode == LZ {
            // Tokens come last. Where they and what follows are too short, a copy of the payload has zeros behind it.
            if whole.len() - (b.payload - n.min(b.payload)) < SLACK {
                let mut copy = std::mem::take(&mut self.padded); copy.clear(); copy.extend_from_slice(from.0); copy.resize(b.payload + SLACK, 0);
                let r = self.commands(f, b, &copy, out, state); self.padded = copy; return r;
            }
            let mut take = |n: usize| { let at = b.payload - from.0.len(); from.take(n)?; Ok(&whole[at..]) };
            let bytes = n.div_ceil(4); let classes = Classes::new(&take(bytes)?[..bytes], n).ok_or(Error::Corrupt)?; let [.., c, f] = classes.count; let (fars, nears) = (take(f * (near + 1))?, take(c * near)?);
            let plain = take(0)?; let size = from.0.len().checked_sub(n).ok_or(Error::Corrupt)?; let fields = Fields::packed(&plain[size..size + n], b.layout);
            literals = fields.literals; if literals > size || size + fields.matched != b.bytes { return Err(Error::Corrupt) }
            stored = &plain[..size]; streams = Streams::new(small, classes, fields, nears, fars, plain);
        } else {
            let first = if small { Some(&*COMMON.books) } else if f.dictionary != 0 { self.dictionary.as_ref().map(|d| &*d.books) } else { None };
            // Kernels read what is in `keep`; the rest is merged into it, and its memory used again.
            for (pool, size) in [(&mut self.keep, n.div_ceil(4) + 5 * n + b.bytes), (&mut self.spare, 3 * n)] { let size = size + 5 * huffman::SLACK; if pool.len() < size { pool.resize(size, 0) } }
            let lanes = Lanes::open(&mut from, whole, &mut self.padded)?; let mut u = Units { from, lanes, books: &mut self.books, own: &mut self.own, first }; let mut keep = &mut self.keep[..];
            let bytes = n.div_ceil(4); let order = u.stream(0, &mut keep, bytes)?; let classes = Classes::new(&order[..bytes], n).ok_or(Error::Corrupt)?; let count = classes.count; let [.., c, f] = count;
            let fields = {
                let mut spare = &mut self.spare[..]; let mut tokens = [&[][..]; 4]; for k in 0..4 { tokens[k] = u.stream(1 + k, &mut spare, count[k])? }
                let merged = room(&mut spare, n); merge(n, order, tokens, merged); Fields::unpacked(&merged[..n], room(&mut keep, 2 * n), b.layout)
            };
            literals = fields.literals; let size = b.bytes.checked_sub(fields.matched + literals).ok_or(Error::Corrupt)? + literals; let plain = u.stream(if b.layout == SUBTRACTED { 11 } else { 5 }, &mut keep, size)?;
            let mut spare = &mut self.spare[..]; let (x, y) = (u.stream(6, &mut spare, f)?, u.stream(7, &mut spare, f)?); let fars = room(&mut keep, 3 * f); let nears;
            if small { weave2(x, y, &mut fars[..2 * f]); nears = u.stream(9, &mut keep, c)? }
            else {
                weave3(x, y, u.stream(8, &mut spare, f)?, &mut fars[..3 * f]);
                let mut spare = &mut self.spare[..]; let (x, y) = (u.stream(9, &mut spare, c)?, u.stream(10, &mut spare, c)?); let to = room(&mut keep, 2 * c); weave2(x, y, &mut to[..2 * c]); nears = to;
            }
            if !u.from.0.is_empty() || !u.lanes.used_up() { return Err(Error::Corrupt) }
            stored = &plain[..size]; streams = Streams::new(small, classes, fields, nears, fars, plain);
        }
        if !streams.execute(out, state) { return Err(Error::Corrupt) }
        out[state.out..end].copy_from_slice(&stored[literals..]); state.out = end; Ok(())
    }
}

/// Decodes one frame of a known size, which `inspect` tells beforehand.
pub fn decompress(src: &[u8]) -> Result<Vec<u8>, Error> {
    // A block has at most 2^20 bytes: a frame that claims more than that for each of its own is not worth the memory.
    let n = crate::inspect(src)?.size.ok_or(Error::Capacity)?; if n >> 20 > src.len() as u64 { return Err(Error::Truncated) }
    let mut out = Vec::new(); out.try_reserve_exact(n as usize).map_err(|_| Error::Memory)?; out.resize(n as usize, 0); Decoder::new().decompress(src, &mut out)?; Ok(out)
}
