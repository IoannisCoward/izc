//! The encoder: blocks of commands, and what they are coded with. Its output is that of the C code, byte for byte.
use std::{sync::{Arc, OnceLock, atomic::{AtomicUsize, Ordering::Relaxed}}, thread};
use crate::{BLOCK, Error, Step, LZ, RAW, REPEAT, dictionary::{COMMON, Dictionary}, find, hash, known::sink::{SLACK, Sink, Streams}, largest, near_bytes, optimal, tables::{Copied, NEAREST_COPY}, pack::{Code, Writer, put_varint}};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Entropy { #[default] None, Light, Full }
/// Levels go from -3 to 12, windows from 10 to 30 bits, of which only long matches use more than 24, and blocks from 256 bytes to 2^20. Zero
/// stands for what suits the level. With two or more threads, input beyond a few MiB is split into jobs, the same for any number of them.
#[derive(Clone)]
pub struct Options { pub level: i32, pub entropy: Entropy, pub window: u32, pub block: u32, pub checksum: bool, pub dictionary: Option<Arc<Dictionary>>, pub threads: u32 }
impl Default for Options { fn default() -> Self { Options { level: 6, entropy: Entropy::None, window: 0, block: 0, checksum: false, dictionary: None, threads: 1 } } }
/// Whether more of a stream is to come. A flush makes all that went in decodable, an end completes the frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ending { More, Flush, End }

const AHEAD: usize = 256;
const MOST_THREADS: u32 = 256;
// Without entropy coding, matches pay for the time that they cost decoders. One of the last few bytes has to wait until these are in the cache,
// and one of long ago may not be there anymore.
pub(crate) const FRESH: u32 = 64;
pub(crate) const STALE: u32 = 1 << 20;
pub(crate) const fn width(x: u64) -> u32 { u64::BITS - x.leading_zeros() }

/// Input, with what may be read behind its end.
#[derive(Clone, Copy)]
pub(crate) struct Source<'a> { pub all: &'a [u8], pub end: usize }

// Symbols that share a table, and what they cost. Tables are priced above their size, since building one takes as long as coding some ten
// thousand symbols. Least is its entropy in bytes.
#[derive(Clone)]
pub(crate) struct Part { pub count: [u32; 256], bytes: u32, cost: f32, least: f32, symbols: f32 }
// Exponent plus a cubic in the mantissa: within 0.001 bit, and it vectorizes.
#[inline(always)]
pub(crate) fn log2(x: f32) -> f32 { let i = x.to_bits(); let m = f32::from_bits(i & 0x7fffff | 0x3f800000); ((i >> 23) as i32 - 127) as f32 + (m - 1.) * (1. + (m - 2.) * (-0.577251 + 0.156386 * m)) }
crate::wide::tiers!(fn price(count: &[u32; 256], bytes: u32) -> (f32, f32) {
    let (mut bits, mut used, total) = ([0f32; 16], [0f32; 16], log2(bytes as f32));
    for x in count.as_chunks::<16>().0 { for k in 0..16 { let c = x[k] as f32; bits[k] += c * (total - log2(c + 1e-9)); used[k] += if c > 0. { 1. } else { 0. } } }
    let (mut sum, mut symbols) = (0., 0.); for k in 0..16 { sum += bits[k]; symbols += used[k] } (sum / 8., symbols)
});
impl Part {
    pub fn new(p: &[u8], coding: f32) -> Self { let mut x = Part { count: [0; 256], bytes: 0, cost: 0., least: 0., symbols: 0. }; x.add(p); x.price(coding); x }
    fn add(&mut self, p: &[u8]) {
        let mut count = [[0u32; 256]; 4]; let (words, rest) = p.as_chunks::<8>();
        for x in words { let x = u64::from_le_bytes(*x); for k in 0..8 { count[k % 4][(x >> (8 * k)) as usize & 255] += 1 } } for &x in rest { count[0][x as usize] += 1 }
        for (s, n) in self.count.iter_mut().enumerate() { *n += count[0][s] + count[1][s] + count[2][s] + count[3][s] } self.bytes += p.len() as u32;
    }
    fn price(&mut self, coding: f32) { let bytes = self.bytes as f32; (self.least, self.symbols) = price(&self.count, self.bytes); let tabled = self.least + coding * bytes + 240. + self.symbols * 0.6; self.cost = if bytes < tabled { bytes } else { tabled } }
    fn join(&self, b: &Self, coding: f32) -> Self { let mut a = self.clone(); for (x, y) in a.count.iter_mut().zip(&b.count) { *x += y } a.bytes += b.bytes; a.price(coding); a }
}

// A stream's last code, if any, and whether decoders have its table at hand.
#[derive(Clone, Copy)]
pub(crate) struct Model { pub lengths: [u8; 256], pub known: bool, ready: bool }

// Tables hold `ways` positions by the first `prefix` bytes. Rows have as many sides. Tree nodes per search, pricing passes.
pub(crate) struct Preset { window: u32, pub hash: u32, nodes: u32, passes: u32, pub prefix: u32, pub ways: usize }
pub(crate) const PRESETS: [Preset; 16] = {
    const fn p(window: u32, hash: u32, nodes: u32, passes: u32, prefix: u32, ways: usize) -> Preset { Preset { window, hash, nodes, passes, prefix, ways } }
    [p(20, 14, 0, 1, 8, 1), p(20, 15, 0, 1, 8, 1), p(20, 15, 0, 1, 8, 1), p(20, 15, 0, 1, 8, 1), p(20, 15, 0, 1, 7, 1), p(21, 16, 0, 1, 6, 1), p(21, 16, 0, 1, 5, 2), p(21, 17, 0, 1, 5, 4),
     p(22, 16, 0, 1, 0, 1), p(22, 16, 0, 1, 0, 1), p(22, 18, 0, 1, 0, 1), p(22, 18, 0, 1, 0, 1), p(22, 18, 0, 1, 0, 2), p(22, 18, 0, 1, 0, 1), p(22, 20, 24, 1, 0, 0), p(24, 22, 32, 2, 0, 0)]
};

/// Compresses frames, one after another, and keeps its memory.
#[derive(Default)]
pub struct Encoder {
    // Decoding time has a price: Huffman coding must save `coding` of the bytes it codes, and an LZ block `storing` of its own, or they are
    // stored. Units start as parts of `grid` bytes. A run of more than `run` literals ends a block. Raw blocks have long tokens when extended.
    pub(crate) entropy: bool, pub(crate) small: bool, block: u32, grid: usize, run: u32, pub(crate) coding: f32, storing: f32, pub(crate) level: i32,
    pub(crate) window: u32, pub(crate) window_bits: u32, pub(crate) hash_bits: u32, pub(crate) nodes: u32, pub(crate) passes: u32,
    // `begin` is the first byte of the current block; before it are `stored` bytes that await raw blocks. Fresh: there are no statistics yet.
    // Stale: prices do not follow them.
    position: usize, begin: usize, stored: usize, pub(crate) fresh: bool, pub(crate) stale: bool,
    // An active stream has `left` bytes to come, if that is known, and history up to `last`. Headed: its header awaits the first push. Padded: what
    // follows its end may be read. A check goes on from another times `factor`.
    left: Option<u64>, active: bool, headed: bool, padded: bool, checksum: bool, check: u64, factor: u64, history: Vec<u8>, last: usize,
    // How far copies go back, slots for what is beyond the window, if any, how much of history is a dictionary's, and by how much it moved.
    pub(crate) reach: u32, reach_bits: u32, pub(crate) far_bits: u32, pub(crate) known: u32, pub(crate) moved: u32,
    // Tables that know the dictionary and nothing else, whose they are, and how much came after it since.
    pub(crate) kept: find::Tables, pub(crate) primed: Option<(u32, usize, i32, bool, [u32; 3])>, pub(crate) used: usize,
    // The bytes of a thread's job, 0 without threads, and those before it that it knows. Running: another job came first. Tally: all symbols, for
    // training.
    pub(crate) tally: Option<Box<[Part; 12]>>, options: Options, job: usize, overlap: usize, running: bool, crew: Vec<Encoder>,
    out: Vec<u8>, coded: Vec<u8>, writer: Writer, plane: Vec<u8>, pub(crate) books: Vec<Model>, lane_room: usize, pub(crate) sink: Option<Sink>, pub(crate) tables: find::Tables, pub(crate) parse: optimal::Parse,
}
impl Encoder {
    pub fn new() -> Self { Self::default() }

    /// Compresses `src` into one frame, which goes behind what is in `dst`.
    pub fn compress(&mut self, src: &[u8], dst: &mut Vec<u8>, o: &Options) -> Result<(), Error> {
        let n = src.len() as u64; self.out = std::mem::take(dst);
        let r = if o.dictionary.is_some() || n <= 1 << 16 { self.stream(Some(n), o).and_then(|()| { let mut rest = src; while !self.collect(&mut rest, Ending::End)? {} Ok(()) }) } else {
            self.active = false; self.begin(Some(n), n, o).map(|()| {
                self.head(Some(n)); self.forget(); self.primed = None; let mut all = Source { all: src, end: src.len() }; let share = if self.job > 0 { 1 << 30 } else { BLOCK };
                while self.position < all.end { self.advance(&mut all, share) } self.tail(true);
            })
        };
        *dst = std::mem::take(&mut self.out); r
    }
    /// Begins a stream: a frame whose contents come in pieces, and whose size may be unknown.
    pub fn begin_stream(&mut self, size: Option<u64>, o: &Options) -> Result<(), Error> { self.out.clear(); self.headed = true; self.stream(size, o) }
    /// Takes the next piece. Each call reads some of it and may yield output; repeat with the rest until `done`.
    pub fn push(&mut self, src: &[u8], ending: Ending) -> Result<Step<'_>, Error> {
        if !self.headed { self.out.clear() } self.headed = false; let mut rest = src; let done = self.collect(&mut rest, ending).inspect_err(|_| self.active = false)?; Ok(Step { read: src.len() - rest.len(), output: &self.out, done })
    }

    // `total` is what the tables are made for.
    fn begin(&mut self, size: Option<u64>, total: u64, o: &Options) -> Result<(), Error> {
        if !(-3..=12).contains(&o.level) || (o.block != 0 && !(256..=BLOCK as u32).contains(&o.block)) || (o.window != 0 && !(10..=30).contains(&o.window)) || size.is_some_and(|n| n >> 63 != 0) { return Err(Error::Misuse) }
        let fast = o.level < 0; let preset = &PRESETS[(o.level + 3) as usize]; self.level = o.level; self.entropy = o.entropy != Entropy::None; self.grid = if o.level < 4 { 1 << 15 } else { 1 << 11 };
        self.run = if self.entropy { 4096 } else if fast { 1024 } else if o.level != 0 { 640 } else { 160 }; self.coding = if o.entropy == Entropy::Light { 0.25 } else if o.level < 4 { 0.08 } else { 0.04 }; self.storing = if fast { 0.125 } else { 0.04 };
        self.nodes = preset.nodes; self.passes = preset.passes;
        // The declared window never exceeds the input, so small frames need small streaming buffers. Asked to reach further, or into a dictionary that
        // is larger than the level's window, commands go as far as they can and copies beyond: twice the size of a dictionary suffices for another
        // version of it.
        let known = o.dictionary.as_ref().map_or(0, |d| d.content().len() as u64); let fits = width(total.saturating_sub(1)); let wide = if o.window != 0 { o.window > 24 } else { known >> preset.window != 0 }; let far = wide && fits > NEAREST_COPY;
        self.window_bits = if wide { 24 } else if o.window != 0 { o.window } else { preset.window }.min(fits.max(10)); self.window = (1 << self.window_bits) - 1;
        self.reach_bits = if far { if o.window != 0 { o.window } else { (width(known) + 1).min(30) }.min(fits) } else { self.window_bits }; self.far_bits = if far { self.reach_bits - 6 } else { 0 }; self.reach = if self.reach_bits > 24 { 1 << self.reach_bits } else { self.window };
        self.known = 0; self.small = self.reach_bits <= 16 && o.dictionary.is_none(); self.block = if o.block != 0 { o.block } else if self.entropy { BLOCK as u32 } else { 1 << 17 }.min(largest(self.reach_bits) as u32);
        let n = size.map_or(self.block, |n| n.min(self.block.into()) as u32); self.sink = Some(Sink::new(self.sink.take(), n, self.entropy, !self.entropy && (fast || self.small), self.small)); self.lane_room = if self.entropy { n as usize / 6 + 64 } else { 0 }; self.writer.open(self.lane_room);
        self.stored = 0; self.fresh = true; self.stale = false; self.checksum = o.checksum; self.check = 0; self.factor = 1; self.position = 0; self.moved = 0; self.left = size;
        self.books.clear(); if self.entropy { let first = if self.small { Some(&*COMMON) } else { o.dictionary.as_deref() }; match first { Some(d) => self.books.extend(d.books.iter().map(|b| Model { lengths: b.lengths, known: b.longest > 0, ready: b.longest > 0 })), None => self.books.resize(12, Model { lengths: [0; 256], known: false, ready: false }) } }
        self.size_tables(total); if o.level >= 10 { self.begin_parse() }
        self.job = 1 << self.window_bits.max(22); self.overlap = self.job >> if o.level < 5 { 3 } else { 2 }; self.running = false; if o.threads < 2 || size.is_some_and(|n| n <= self.job as u64) { self.job = 0 } self.options.clone_from(o); Ok(())
    }
    fn head(&mut self, size: Option<u64>) {
        let d = self.options.dictionary.as_ref().map(|d| d.id()); self.out.extend([b'I', b'Z', b'C', 1, (self.reach_bits - 10) as u8 | u8::from(size.is_some()) << 5 | u8::from(self.checksum) << 6 | u8::from(d.is_some()) << 7]);
        if let Some(n) = size { put_varint(&mut self.out, n) } if let Some(id) = d { self.out.extend(id.to_le_bytes()) }
    }
    fn tail(&mut self, sized: bool) { if !sized { self.out.push(0) } if self.checksum { self.out.extend(((self.check >> 32) as u32).to_le_bytes()) } }

    // Streams collect input behind their history: a chunk, and enough after it for matchers to see as much as if all input were there.
    fn stream(&mut self, size: Option<u64>, o: &Options) -> Result<(), Error> {
        // Tables for a dictionary are the same for all sizes below its own, so that they need not be made again.
        let known = o.dictionary.as_ref().map_or(0, |d| d.content().len()); self.active = false; self.begin(size, size.map_or(u64::MAX, |n| known as u64 + n.max(known as u64)), o)?;
        self.head(size); let (n, reach) = (known.min(self.reach as usize), self.reach as usize); self.padded = o.dictionary.is_some() || size.is_some_and(|n| n <= 1 << 16); let most = reach + reach.max(1 << 17); let room = n + size.map_or(most, |n| n.min(most as u64) as usize) + self.share() + AHEAD + 2 * SLACK;
        let mut history = std::mem::take(&mut self.history); if history.len() < room { self.primed = None; history.resize(room, 0) } self.position = n; self.last = n; if self.job > 0 { self.primed = None }
        if let Some(d) = &o.dictionary {
            if self.primed.is_none_or(|p| (p.0, p.1) != (d.id(), n)) { history[..n].copy_from_slice(&d.content()[known - n..]) }
            if self.job > 0 { self.forget(); if self.far_bits > 0 { self.find_copies(Source { all: &history, end: n }, 0, n, None) } } else { self.prime(&history, d, n) } self.known = n as u32;
        } else { self.primed = None; self.forget() }
        self.history = history; self.used = 0; self.active = true; Ok(())
    }
    // Takes as much of the input as there is room for, and says whether that was all and is dealt with.
    fn collect(&mut self, src: &mut &[u8], ending: Ending) -> Result<bool, Error> {
        if !self.active || self.left.is_some_and(|n| src.len() as u64 > n) { return Err(Error::Misuse) }
        let mut history = std::mem::take(&mut self.history); let share = self.share(); let (mut have, full) = (self.last - self.position, share + AHEAD); let (some, rest) = src.split_at(src.len().min(full - have));
        if self.last + some.len() + SLACK > history.len() || self.position >> 31 != 0 {
            // Matchers compare the eight bytes before a match at once.
            let by = (self.position - self.reach as usize - 8) >> self.window_bits.max(16) << self.window_bits.max(16); history.copy_within(by..self.last, 0); self.lower(by as u32); self.position -= by; self.last -= by;
        }
        history[self.last..self.last + some.len()].copy_from_slice(some); self.last += some.len(); have += some.len(); *src = rest; if let Some(n) = &mut self.left { *n -= some.len() as u64 }
        let closing = rest.is_empty() && ending != Ending::More;
        // The last bytes of small frames matter.
        let pad = if closing && (ending == Ending::Flush || self.padded) { SLACK } else { 0 }; history[self.last..self.last + pad].fill(0); let mut all = Source { all: &history[..self.last + pad], end: self.last };
        self.used = if ending == Ending::Flush { usize::MAX / 2 } else { self.used + some.len() };  // Input that follows a flush changes the hashes right before it.
        let wrong = closing && ending == Ending::End && self.left.is_some_and(|n| n > 0); let n = if have >= full || closing { have.min(share) } else { 0 }; if n > 0 && !wrong { self.advance(&mut all, n) } self.history = history; if wrong { return Err(Error::Misuse) }
        let done = rest.is_empty() && if closing { have == n } else { have - n < full }; if done && ending == Ending::End { self.tail(self.left.is_some()); self.active = false } Ok(done)
    }
    // How much is encoded in one go. Two jobs per thread even out their times.
    fn share(&self) -> usize { if self.job > 0 { (2 * self.options.threads.min(MOST_THREADS) as usize * self.job).min(1 << 30) } else { BLOCK } }

    // Encodes up to n more bytes. Positions have 32 bits, so tables and input let go of what is out of reach.
    fn advance(&mut self, src: &mut Source, n: usize) {
        let n = n.min(src.end - self.position); if self.position >> 31 != 0 { let by = ((self.position >> 24) - (self.reach as usize >> 24).max(1)) << 24; *src = Source { all: &src.all[by..], end: src.end - by }; self.lower(by as u32); self.position -= by }
        if self.job > 0 { return self.jobs(*src, n) } let mut copies = Vec::new(); if self.far_bits > 0 { self.find_copies(*src, self.position, self.position + n, Some(&mut copies)) } self.range(*src, self.position + n, &copies);
    }
    fn range(&mut self, src: Source, stop: usize, copies: &[Copied]) {
        let mut copies = copies.iter().peekable();
        while self.position < stop {
            let next = copies.peek().map_or(stop, |c| c.start); if self.position < next { self.chunk(src, (next - self.position).min(BLOCK)); continue }
            let c = copies.next().unwrap(); self.begin = next; self.repeat(src, c.length, c.offset); self.position += c.length;
        }
    }
    // Jobs know what is right before them, but neither the repeats nor the code tables that the one before ends with, hence a restart.
    fn jobs(&mut self, src: Source, n: usize) {
        let (begin, size) = (self.position, self.job); let count = n.div_ceil(size); let mut copies = vec![Vec::new(); count];
        if self.far_bits > 0 { for (i, to) in copies.iter_mut().enumerate() { let stop = begin + n.min((i + 1) * size); for at in (begin + i * size..stop).step_by(BLOCK) { self.find_copies(src, at, stop.min(at + BLOCK), Some(to)) } } }
        let threads = (self.options.threads.min(MOST_THREADS) as usize).min(count); let mut crew = std::mem::take(&mut self.crew); if crew.len() < threads { crew.resize_with(threads, Self::new) }
        let (next, done) = (AtomicUsize::new(0), vec![OnceLock::new(); count]);
        let work = |w: &mut Encoder| loop {
            let i = next.fetch_add(1, Relaxed); if i >= count { return } let begin = begin + i * size; let o = Options { window: self.window_bits, threads: 1, ..self.options.clone() };
            w.begin(Some(size as u64), (size + self.overlap) as u64, &o).unwrap(); w.position = begin; w.moved = self.moved; w.primed = None; w.index(src.all, begin.saturating_sub(self.overlap.min(self.window as usize)), begin); if i > 0 || self.running { w.out.push(1) }
            w.range(src, begin + size.min(n - i * size), &copies[i]); done[i].set((std::mem::take(&mut w.out), w.check, w.factor)).unwrap();
        };
        // Where threads cannot be had, those that there are do it all.
        thread::scope(|s| { let (first, rest) = crew[..threads].split_first_mut().unwrap(); for w in rest { if thread::Builder::new().spawn_scoped(s, || work(w)).is_err() { break } } work(first) });
        for x in done { let (out, check, factor) = x.into_inner().unwrap(); self.out.extend(out); self.check = self.check.wrapping_mul(factor).wrapping_add(check) } self.position += n; self.running = true; self.crew = crew;
    }

    // Encodes the next n bytes with matches among all that came before.
    fn chunk(&mut self, src: Source, n: usize) {
        let (begin, stop) = (self.position, self.position + n); let mut anchor = begin; self.begin = begin; self.position = stop; if begin < 32 { self.sink().at_once(false) }
        if n >= 8 && src.all.len() - begin >= 64 { anchor = find::run(self, src, begin, stop) } self.finish(src, anchor, stop - anchor); self.store(src);
    }

    // Partitions a stream greedily: starts from a grid and merges neighbours while one table is cheaper than two.
    fn units(&mut self, stream: usize, src: &[u8]) {
        if src.is_empty() { return }
        let (coding, book) = (self.coding, &mut self.books[stream]); let mut parts: Vec<Part> = src.chunks(self.grid).map(|x| Part::new(x, coding)).collect();
        let gain = |a: &Part, b: &Part| a.cost + b.cost - a.join(b, coding).cost; let mut gains: Vec<f32> = parts.windows(2).map(|x| gain(&x[0], &x[1])).collect();
        while !gains.is_empty() {
            let mut at = 0; for i in 1..gains.len() { if gains[i] >= gains[at] { at = i } } if gains[at] < 0. { break }
            parts[at] = parts[at].join(&parts[at + 1], coding); parts.remove(at + 1); gains.remove(at);
            if at > 0 { gains[at - 1] = gain(&parts[at - 1], &parts[at]) } if at < gains.len() { gains[at] = gain(&parts[at], &parts[at + 1]) }
        }
        let (mut from, count) = (0, parts.len());
        for (i, p) in parts.iter().enumerate() {
            // Starting a unit takes time as well, above all if its table has to be made. Bytes are the price.
            let (fresh, bytes) = (24., p.bytes as f32); let ready = if book.ready { 8. } else { fresh }; let least = p.least + p.symbols * 0.4 + fresh;
            let (mut bits, mut missing) = (0, 0); for (&n, &l) in p.count.iter().zip(&book.lengths) { bits += n * u32::from(l); missing |= if l != 0 { 0 } else { n } }
            let old = bits / 8 + 1; let mut again = book.known && p.symbols > 1. && missing == 0; let mut code = Code::RAW;
            // Plan a new code only where it might be better than the last one and than none.
            if p.symbols < 2. || (least + coding * bytes < bytes && !(again && old as f32 + ready <= least)) { code = Code::plan(&p.count) }
            again = again && (code.used == 0 || old as f32 + ready <= code.bytes as f32 + fresh); if again { code = Code { lengths: book.lengths, only: 0, used: 2, bytes: old } }
            if code.bytes as f32 + if code.used < 2 { 0. } else if again { ready } else { fresh } + coding * bytes > bytes || (code.used > 1 && !self.writer.fits(p.bytes)) { code.used = 0 }
            if code.used > 1 && !again { *book = Model { lengths: code.lengths, known: true, ready: false } }
            let ready = if self.small { Some(&*COMMON) } else { self.options.dictionary.as_deref() }.filter(|_| again && book.ready).map(|d| &d.codes[stream]);
            let n = p.bytes as usize; self.writer.unit(&mut self.coded, &src[from..from + n], &code, ready, again, i + 1 == count); from += n;
        }
    }
    fn planes(&mut self, stream: usize, src: &[u8], width: usize) {
        let mut plane = std::mem::take(&mut self.plane); for k in 0..width { plane.clear(); plane.extend(src.iter().skip(k).step_by(width)); self.units(stream + k, &plane) } self.plane = plane;
    }

    fn note(&mut self, p: &[u8]) { if self.checksum { self.check = hash::check(self.check, p); self.factor = self.factor.wrapping_mul(hash::P1) } }
    fn store(&mut self, src: Source) { while self.stored > 0 { let n = self.stored.min(largest(self.reach_bits)); let p = &src.all[self.begin - self.stored..][..n]; put_varint(&mut self.out, (n as u64) << 2 | u64::from(RAW)); self.out.extend_from_slice(p); self.note(p); self.stored -= n } }
    fn header(&mut self, src: Source, mode: u32, bytes: usize, x: usize, y: usize) {
        self.store(src); put_varint(&mut self.out, (bytes as u64) << 2 | u64::from(mode)); put_varint(&mut self.out, x as u64); if mode >= LZ { put_varint(&mut self.out, y as u64) } self.note(&src.all[self.begin..self.begin + bytes]);
    }
    fn repeat(&mut self, src: Source, mut length: usize, offset: u32) { while length > 0 { let n = length.min(largest(self.reach_bits)); self.header(src, REPEAT, n, offset as usize, 0); self.begin += n; length -= n } }

    fn sink(&mut self) -> &mut Sink { self.sink.as_mut().unwrap() }
    fn flush(&mut self, src: Source) {
        let bytes = self.sink().bytes(); if bytes == 0 { return } let mut k = self.sink.take().unwrap(); let Streams { classes, tokens, nears, fars, plain, differences, commands } = k.streams(); let near = near_bytes(self.small);
        let (mut size, mut subtract, mut lanes, mut before) = (classes.len() + nears.len() + fars.len() + plain.len() + commands, false, 0, Vec::new());
        if self.entropy {
            if let Some(all) = &mut self.tally {
                all[0].add(classes); for k in 0..4 { all[1 + k].add(tokens[k]) } all[5].add(plain); all[11].add(differences);
                for (i, &x) in fars.iter().enumerate() { all[6 + i % 3].count[x as usize] += 1 } for (i, &x) in nears.iter().enumerate() { all[9 + i % 2].count[x as usize] += 1 }
            }
            before = self.books.clone(); self.coded.clear(); self.writer.open(self.lane_room); self.units(0, classes); for k in 0..4 { self.units(1 + k, tokens[k]) }
            // An eighth of the literals shows whether differences are cheaper.
            let [x, y] = [plain, differences].map(|x| { let mut p = Part::new(&[], 0.); for x in x.chunks(4096) { p.add(&x[..x.len().min(512)]) } p.price(self.coding); p.cost });
            subtract = y < x; if subtract { self.units(11, differences) } else { self.units(5, plain) }
            self.planes(6, fars, 1 + near); self.planes(9, nears, near); lanes = self.coded.len(); self.writer.close(&mut self.coded); size = self.coded.len();
        }
        // An LZ block that saves too little is stored, and its commands never happened.
        let kept = !((commands == 0 && !self.entropy) || (size + 16) as f32 + self.storing * bytes as f32 >= bytes as f32);
        if kept {
            self.header(src, LZ + u32::from(self.entropy), bytes, size, 2 * commands + usize::from(if self.entropy { subtract } else { self.level < 0 || self.small }));
            if self.entropy { self.out.extend_from_slice(&self.coded[lanes..]); self.out.extend_from_slice(&self.coded[..lanes]) } else { for x in [classes, fars, nears, plain, tokens[0]] { self.out.extend_from_slice(x) } }
        } else { self.stored += bytes; if self.entropy { self.books = before } }
        self.begin += bytes; k.clear(kept); self.sink = Some(k);
    }
    // Ends the current block with n further literals, in as many blocks as they need.
    fn finish(&mut self, src: Source, mut from: usize, mut n: usize) {
        loop { let k = self.sink(); let some = n.min(k.room() as usize); k.append(src.all, from, some as u32, false); from += some; n -= some; self.flush(src); if n == 0 { break } }
    }
    // Long sequences, those that cross into another block, and those at the end of the input.
    #[cold] #[inline(never)]
    pub(crate) fn split(&mut self, out: Sink, src: Source, mut from: usize, mut count: u32, mut length: u32, offset: u32) -> Sink {
        let young = from + count as usize + (length as usize) < 16; self.sink = Some(out); self.sink().at_once(true); if self.sink().full() { self.flush(src) }
        // Literals that end a block need no commands; a long run is worth a block of its own.
        if count > self.run { self.finish(src, from, count as usize); from += count as usize; count = 0 }
        if length > if self.entropy { 32768 } else { 512 } { if count > 0 { self.finish(src, from, count as usize) } else { self.flush(src) } self.repeat(src, length as usize, offset); return self.sink.take().unwrap() }
        while count + length > 0 {
            // Flushing may drop a block's commands, and with them its repeats: they are only known after it.
            let k = self.sink(); let rest = k.room(); if count >= rest { self.finish(src, from, rest as usize); from += rest as usize; count -= rest; continue }
            k.append(src.all, from, count, true); from += count as usize; length -= k.long(count, length, offset); count = 0;
        }
        let mut k = self.sink.take().unwrap(); if young { k.at_once(false) } k  // Differences still have nothing to refer to.
    }
}

/// Compresses `src` into one frame.
pub fn compress(src: &[u8], o: &Options) -> Result<Vec<u8>, Error> { let mut out = Vec::new(); Encoder::new().compress(src, &mut out, o)?; Ok(out) }
