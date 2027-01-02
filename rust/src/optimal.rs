//! Optimal parsing: every position's matches, what coding them costs, and the cheapest path through a segment.
use crate::{bias, encode::{Encoder, FRESH, STALE, Source, log2}, find::{AHEAD, in_reach}, huffman::BITS, known::{extension, rows::{Look, Row, Rows}, sink::{FAR, MATCH, REP0, nearer}, trees::{Forest, Found, LONGEST, NO_WALKS, WALKS}, view}, least, load32, pack::{Tree, cost}, wide::prefetch, NEAR, REP1};
use std::hint::select_unpredictable;

pub(crate) const SEGMENT: usize = 1 << 16;
const ROOM: usize = SEGMENT + 64;
// Triple: distance of a nearer three-byte match.
#[derive(Clone, Copy, Default)]
struct List { begin: u32, end: u32, triple: u32 }

// Prices in 1/256 bit. By literals before a command: their token field, and what one more adds. By match length: the links after its first
// token.
struct Prices { token: [[i32; 256]; 4], literal: [i32; 256], plane: [[i32; 256]; 5], another: [i32; 256], rest: [i32; 256], field: [u8; 256], entropy: bool, small: bool, subtract: bool, coding: u64, fresh: i32 }
// Planes: low and high bytes of near offsets, then of far ones.
struct Counts { kinds: [u64; 4], tokens: [[u64; 256]; 4], literals: [[u64; 256]; 2], planes: [[u64; 256]; 5] }
// Per position of a segment. A step is the length of a match above its offset, or a literal and the repeat it leaves.
#[derive(Default)]
pub(crate) struct Parse { model: Option<Box<(Prices, Counts)>>, matches: Vec<Found>, lists: Vec<List>, cost: Vec<i32>, far_step: Vec<i32>, second: Vec<u32>, step: Vec<u32>, path: Vec<u32> }

// How n literals split into links of 16, links of 7, and what is left for the match's token.
fn split_run(n: u32, entropy: bool) -> (u32, u32, u32) { let a = if entropy { n / 16 } else { 0 }; let m = n - 16 * a; let b = m.saturating_sub(1) / 7; (a, b, m - 7 * b) }
impl Prices {
    // Each coded byte costs `price` bytes in decoding time. Another far offset also displaces a repeat.
    fn new(entropy: bool, small: bool, price: f32) -> Self {
        let mut p = Prices { token: [[10 * 256; 256]; 4], literal: [8 * 256; 256], plane: [[8 * 256; 256]; 5], another: [0; 256], rest: [0; 256], field: [0; 256], entropy, small, subtract: false, coding: (price * 2048.) as u64, fresh: if entropy { 0 } else { 10 * 256 } };
        if !entropy { p.plane[4] = std::array::from_fn(|s| if s < 256 - (STALE >> 16) as usize { 14 } else { 10 } * 256) } p.chain(); p
    }
    fn chain(&mut self) {
        let link = |n| { let (a, b, _) = split_run(n, self.entropy); a as i32 * self.token[0][0] + b as i32 * self.token[0][7 << 5] };
        for n in 0..256 { let k = n as u32; self.field[n] = (split_run(k, self.entropy).2 << 5) as u8; self.another[n] = link(k + 1) - link(k); self.rest[n] = if n > 0 { ((n - 1) / 31) as i32 * self.token[0][31] } else { 0 } }
    }
    #[inline(always)]
    fn offset(&self, distance: u32) -> i32 {
        let [x, y, z, _] = bias(self.small).wrapping_sub(distance).to_le_bytes().map(usize::from); let p = &self.plane; let far = -i32::from(distance >= nearer(self.small));
        let (a, b) = (p[0][x] + if self.small { 0 } else { p[1][y] }, p[2][x] + p[3][y] + if self.small { 0 } else { p[4][z] }); a & !far | b & far  // Near or far is a coin toss, hence no branch.
    }
    fn learn(&mut self, seen: &Counts) {
        let coding = self.coding;
        let price = |to: &mut [i32; 256], seen: &[u64; 256], may_store: bool| {
            let count = seen.map(|x| x + 1); let n: u64 = count.iter().sum(); let lengths = Tree::new(&count).lengths(BITS); let cost = 256 * cost(&lengths, &count) + n * coding; let store = may_store && cost > n * 2048;
            for (to, l) in to.iter_mut().zip(lengths) { *to = if store { 2048 } else { 256 * i32::from(l) + coding as i32 } } if store { n * 2048 } else { cost }
        };
        let n = 4. + seen.kinds.iter().map(|&x| x as f64).sum::<f64>();
        for k in 0..4 { price(&mut self.token[k], &seen.tokens[k], false); let kind = (256. * log2((n / (seen.kinds[k] as f64 + 1.)) as f32)) as i32; for x in &mut self.token[k] { *x += kind } }
        let mut difference = [0; 256]; let subtracted = price(&mut difference, &seen.literals[1], true); self.subtract = subtracted < price(&mut self.literal, &seen.literals[0], true); if self.subtract { self.literal = difference }
        for (to, seen) in self.plane.iter_mut().zip(&seen.planes) { price(to, seen, true); } self.chain();
    }
}
impl Counts {
    // Counts what the path codes; older segments fade.
    fn observe(&mut self, e: &Encoder, repeat: [u32; 2], p: &Parse, src: &[u8], from: usize, anchor: usize, again: bool) {
        if !again { for all in [&mut self.kinds[..], self.tokens.as_flattened_mut(), self.literals.as_flattened_mut(), self.planes.as_flattened_mut()] { for x in all { *x /= 2 } } }
        let ([mut r0, mut r1], mut last) = (repeat, anchor);
        for &node in p.path.iter().rev() {
            let step = p.step[node as usize]; let (length, offset) = (step >> 24, step & 0xffffff); let start = from + node as usize - length as usize; let back = r0.max(16) as usize;
            for p in last..start { self.literals[0][src[p] as usize] += 1; self.literals[1][src[p].wrapping_sub(if p >= back { src[p - back] } else { 0 }) as usize] += 1 }
            let kind = if offset == r0 { REP0 } else if offset == r1 { REP1 } else if offset < nearer(e.small) { NEAR } else { FAR }; let [x, y, z, _] = bias(e.small).wrapping_sub(offset).to_le_bytes().map(usize::from);
            if kind == NEAR { self.planes[0][x] += 1; self.planes[1][y] += 1 } if kind == FAR { self.planes[2][x] += 1; self.planes[3][y] += 1; self.planes[4][z] += 1 }
            if kind != REP0 { r1 = r0; r0 = offset }
            let (a, b, rest) = split_run((start - last) as u32, true); let links = (length - 1) / MATCH; self.kinds[kind as usize] += 1; self.kinds[0] += u64::from(a + b + links);
            self.tokens[kind as usize][(rest << 5 | (length - links * MATCH)) as usize] += 1; for (k, n) in [(0, a), (7 << 5, b), (31, links)] { self.tokens[0][k] += u64::from(n) } last = start + length as usize;
        }
    }
}

// Searches and inserts every position in [from, to), listing each one's successively longer matches, nearest first. Positions that a longest match
// covers are not searched, but for the last eight.
#[inline(never)]
pub(crate) fn collect_trees(e: &mut Encoder, p: &mut Parse, src: &[u8], from: usize, to: usize, n: usize, skip: &mut usize) {
    let mut walks = NO_WALKS; let mut t = Forest::new(src, &mut walks, e.tables.slots.change(), &mut e.tables.links, e.window, least(e.small), e.nodes, (from, to, n)); let (mut active, mut total, mut skipper) = (0, 0, 0);
    loop {
        while active < WALKS && t.launch(active, skip.saturating_sub(8) as u32) { active += 1 } if active == 0 { return }
        let mut i = 0;
        while i < active {
            if t.step(i) { i += 1; continue }
            let (here, found, count) = t.found(i); for k in (0..count).step_by(4) { *p.matches[total + k..].first_chunk_mut::<4>().unwrap() = *found[k..].first_chunk().unwrap() } let list = &mut p.lists[here - from]; list.begin = total as u32; total += count; list.end = total as u32;
            // The parser takes the earliest long match, so only that one may suppress searches. Walks can finish out of order.
            if count > 0 && found[count - 1].length == LONGEST && (here >= *skip || here < skipper) { skipper = here; *skip = here + LONGEST as usize }
            if t.launch(i, skip.saturating_sub(8) as u32) { i += 1 } else { active -= 1; if active != i { t.replace(i, active) } }
        }
    }
}
// Lists the nearest and the longest match in the rows. Probes a batch, whose candidates arrive in the cache meanwhile, then compares.
#[inline(always)]
fn collect_rows_with(e: &mut Encoder, parse: &mut Parse, src: &[u8], from: usize, to: usize, n: usize, skip: &mut usize, look: impl Look) {
    let (mut rows, window, least) = (Rows::new(&mut e.tables.rows), e.window, least(e.small)); let moved = e.moved as usize; let (mut total, mut at) = (0, from.max(least as usize)); if n < 48 { return } view!(v: 32 = src, n - 32);
    while at < to && at + 48 <= n {
        let end = (at + AHEAD).min(to).min(n - 32); let (mut found, mut count) = ([[v.last(); 16]; AHEAD], [0; AHEAD]);
        for q in at..end {
            let p = v.up_to(q as u32); rows.prefetch(v.load64(v.up_to((q + AHEAD) as u32)), false); let (row, x) = rows.row(v.load64(p), false);
            if q >= *skip { let mut offsets = [0; 16]; count[q - at] = look(row, x, q + moved, &mut offsets); let f = &mut found[q - at]; *f = v.sources(p, &offsets, window); for &x in &f[..4] { prefetch(src, x.get() as usize); prefetch(src, x.get() as usize + 31) } }
            row.store(x, q + moved, least);
        }
        for q in at..end {
            if q < *skip { continue }
            let (p, f, c) = (v.up_to(q as u32), &found[q - at], count[q - at]); let (mut nearest, mut best) = (Found::default(), Found::default());
            for &way in &f[..c.max(4)] {
                let (length, offset) = (v.prefix32(p, way), q as u32 - way.get()); let x = Found { length: select_unpredictable((length >= 4) & in_reach(offset, least, window), length, 0), offset };
                nearest = select_unpredictable(nearest.length == 0, x, nearest); best = select_unpredictable(x.length > best.length, x, best);
            }
            if best.length >= 32 { for &way in &f[..c] { let offset = q as u32 - way.get(); if in_reach(offset, least, window) { let length = v.prefix(p, way, ((n - q) as u32).min(LONGEST)); if length > best.length { best = Found { length, offset } } } } }
            let list = &mut parse.lists[q - from]; list.begin = total as u32; parse.matches[total] = nearest; total += usize::from(nearest.offset != best.offset); parse.matches[total] = best; total += usize::from(best.length > 0); list.end = total as u32;
            if best.length == LONGEST { *skip = q + LONGEST as usize }
        }
        at = end;
    }
}
crate::wide::tiers!(fn collect_rows(e: &mut Encoder, p: &mut Parse, src: &[u8], from: usize, to: usize, n: usize, skip: &mut usize) {
    3 => collect_rows_with(e, p, src, from, to, n, skip, |r, at, p, found| r.find_at_once(at, p, found)),
    2 => collect_rows_with(e, p, src, from, to, n, skip, Row::find),
    neon => collect_rows_with(e, p, src, from, to, n, skip, |r, at, p, found| r.find_in_order(at, p, found)),
    _ => collect_rows_with(e, p, src, from, to, n, skip, Row::find),
});
// The nearest three-byte match matters only when nearer than every longer one.
fn collect_triples(e: &mut Encoder, p: &mut Parse, src: &[u8], from: usize, to: usize, n: usize) {
    let (slots, shift, least) = (&mut e.tables.recent[..], 32 - e.tables.recent_bits, least(e.small)); let reach = e.window.min(nearer(e.small) - least); let key = |q: usize| load32(src, q) & 0xffffff; let slot = |key: u32| (key.wrapping_mul(2654435761) >> shift) as usize;
    for at in from.max(least as usize)..to.min(n - 3) {
        let (k, old) = (key(at), at - least as usize); slots[slot(key(old))] = old as u32; let q = slots[slot(k)]; let offset = at as u32 - q; let list = &mut p.lists[at - from];
        let nearest = p.matches[list.begin as usize]; let nearer = (list.begin == list.end) | (nearest.length == 0) | (nearest.offset > offset); list.triple = if nearer & (in_reach(offset, least, reach) && key(q as usize) == k) { offset } else { 0 };
    }
}

// What the next 32 positions cost so far, by the step that reaches them, and the matches at the current position, stay in registers that slide
// along: in memory, overlapping vectors would make each position wait for the last.
const ENDS: [i32; 32] = { let mut x = [0; 32]; let mut i = 0; while i < 32 { x[i] = (i as i32) << 24; i += 1 } x };
// Vectors of W: all, load, add, less, both, pick, slide, which moves a down by one and the first of b in, and first.
#[cfg(all(target_arch = "x86_64", feature = "fast"))]
mod v16 {
    use {crate::wide::cast, std::arch::x86_64::*};
    pub const W: usize = 16; pub type V = __m512i; pub type M = __mmask16;
    macro_rules! ops { ($($name:ident($($a:ident: $t:ty),*) -> $r:ty $b:block)*) => { $(#[target_feature(enable = "avx512f")] #[inline] pub fn $name($($a: $t),*) -> $r $b)* } }
    ops! { all(x: i32) -> V { _mm512_set1_epi32(x) } load(x: &[i32; W]) -> V { cast(*x) } add(a: V, b: V) -> V { _mm512_add_epi32(a, b) } less(a: V, b: V) -> M { _mm512_cmplt_epi32_mask(a, b) } both(m: M, n: M) -> M { m & n }
        pick(m: M, a: V, b: V) -> V { _mm512_mask_blend_epi32(m, b, a) } slide(a: V, b: V) -> V { _mm512_alignr_epi32(b, a, 1) } first(a: V) -> i32 { _mm_cvtsi128_si32(_mm512_castsi512_si128(a)) } }
}
#[cfg(all(target_arch = "x86_64", feature = "fast"))]
mod v8 {
    use {crate::wide::cast, std::arch::x86_64::*};
    pub const W: usize = 8; pub type V = __m256i; pub type M = __m256i;
    macro_rules! ops { ($($name:ident($($a:ident: $t:ty),*) -> $r:ty $b:block)*) => { $(#[target_feature(enable = "avx2")] #[inline] pub fn $name($($a: $t),*) -> $r $b)* } }
    ops! { all(x: i32) -> V { _mm256_set1_epi32(x) } load(x: &[i32; W]) -> V { cast(*x) } add(a: V, b: V) -> V { _mm256_add_epi32(a, b) } less(a: V, b: V) -> M { _mm256_cmpgt_epi32(b, a) } both(m: M, n: M) -> M { _mm256_and_si256(m, n) }
        pick(m: M, a: V, b: V) -> V { _mm256_blendv_epi8(b, a, m) } slide(a: V, b: V) -> V { _mm256_alignr_epi8(_mm256_permute2x128_si256(a, b, 0x21), a, 4) } first(a: V) -> i32 { _mm_cvtsi128_si32(_mm256_castsi256_si128(a)) } }
}
#[cfg(all(target_arch = "aarch64", target_feature = "neon", feature = "fast"))]
mod neon {
    use {crate::wide::cast, std::arch::aarch64::*};
    pub const W: usize = 4; pub type V = int32x4_t; pub type M = uint32x4_t;
    macro_rules! ops { ($($name:ident($($a:ident: $t:ty),*) -> $r:ty $b:block)*) => { $(#[target_feature(enable = "neon")] #[inline] pub fn $name($($a: $t),*) -> $r $b)* } }
    ops! { all(x: i32) -> V { vdupq_n_s32(x) } load(x: &[i32; W]) -> V { cast(*x) } add(a: V, b: V) -> V { vaddq_s32(a, b) } less(a: V, b: V) -> M { vcltq_s32(a, b) } both(m: M, n: M) -> M { vandq_u32(m, n) }
        pick(m: M, a: V, b: V) -> V { vbslq_s32(m, a, b) } slide(a: V, b: V) -> V { vextq_s32::<1>(a, b) } first(a: V) -> i32 { vgetq_lane_s32::<0>(a) } }
}
mod v4 {
    pub const W: usize = 4; pub type V = [i32; 4]; pub type M = [bool; 4]; use std::array::from_fn;
    macro_rules! ops { ($($name:ident($($a:ident: $t:ty),*) -> $r:ty $b:block)*) => { $(#[inline(always)] pub fn $name($($a: $t),*) -> $r $b)* } }
    ops! { all(x: i32) -> V { [x; 4] } load(x: &[i32; W]) -> V { *x } add(a: V, b: V) -> V { from_fn(|i| a[i].wrapping_add(b[i])) } less(a: V, b: V) -> M { from_fn(|i| a[i] < b[i]) } both(m: M, n: M) -> M { from_fn(|i| m[i] & n[i]) }
        pick(m: M, a: V, b: V) -> V { from_fn(|i| if m[i] { a[i] } else { b[i] }) } slide(a: V, b: V) -> V { [a[1], a[2], a[3], b[0]] } first(a: V) -> i32 { a[0] } }
}

macro_rules! solver { ($(#[$attribute:meta])* $name:ident, $v:ident) => {
    // The repeats and the literal run a path leaves behind are derived when the parser reaches a position. Matches too long for the front go
    // through memory.
    $(#[$attribute])*
    fn $name(repeat: [u32; 2], prices: &Prices, p: &mut Parse, src: &[u8], from: usize, to: usize, anchor: usize) {
        use $v::*; const N: usize = 32 / W; let count = to - from; let (least, nearest) = (least(prices.small), nearer(prices.small)); let ([mut rep0, mut rep1], matches, lists) = (repeat, &p.matches[..], p.lists.first_chunk::<SEGMENT>().unwrap());
        // Of constant size, so one look at i spares all others.
        let (cost, far_step, second, steps) = (p.cost.first_chunk_mut::<ROOM>().unwrap(), p.far_step.first_chunk_mut::<ROOM>().unwrap(), p.second.first_chunk_mut::<ROOM>().unwrap(), p.step.first_chunk_mut::<ROOM>().unwrap()); cost[..count + 64].fill(i32::MAX); assert!(count <= SEGMENT && to <= src.len());
        let mut ends = [all(0); N]; for k in 0..N { ends[k] = load(ENDS[k * W..].first_chunk().unwrap()) }
        let (mut price, mut step) = ([all(i32::MAX); N], [all(0); N]); let (mut run, mut busy, mut last, mut here, mut i) = (from - anchor, 0, rep0, 0i32, 0);
        loop {
            if i > SEGMENT { unreachable!() } steps[i] = last; second[i] = rep1; if i >= count { break }
            let at = from + i; let (room, literals) = ((count - i) as u32, if run < 256 { run } else { 240 + run % 16 });  // Links repeat every 16.
            if i >= busy {
                let row = prices.field[literals] as usize & 0xe0; let mut most = 0; let (mut reached, mut matched) = ([all(1 << 30); N], [all(0); N]);
                // A match may end anywhere in its second token's worth, beyond that only where it must.
                macro_rules! offer { ($length:expr, $kind:expr, $distance:expr, $base:expr) => { {
                    let (length, distance, base): (u32, u32, i32) = ($length, $distance, $base); let base = base + if distance < FRESH { prices.fresh } else { 0 }; let token: &[i32; 32] = prices.token[$kind as usize][row..].first_chunk().unwrap(); most = most.max(length); let (b, limit, d) = (all(base), all((length.min(MATCH) as i32 + 1) << 24), all(distance as i32));
                    for k in 0..N { let x = add(load(token[k * W..].first_chunk().unwrap()), b); let better = both(less(x, reached[k]), less(ends[k], limit)); reached[k] = pick(better, x, reached[k]); matched[k] = pick(better, add(ends[k], d), matched[k]) }
                    if length > MATCH { let mut reach = |l: u32| { let c = here + base + token[((l - 1) % MATCH + 1) as usize] + prices.rest[l as usize & 255]; let to = i + l as usize; if c < cost[to] { cost[to] = c; far_step[to] = (l << 24 | distance) as i32 } }; for l in MATCH + 1..length.min(2 * MATCH + 1) { reach(l) } reach(length) }
                } } }
                let List { begin, end, triple } = lists[i]; let near = if triple > 0 { triple } else { least };
                offer!(if triple > 0 { (3 + u32::from(src[at + 3] == src[at + 3 - near as usize])).min(room) } else { 0 }, NEAR, near, prices.offset(near));
                for m in &matches[begin as usize..end as usize] { let back = m.offset.max(least); offer!(m.length.min(room), if back < nearest { NEAR } else { FAR }, back, prices.offset(back)) }
                // Known before the parser arrives, those above need no prediction. Repeats depend on the path, and guessing that they fail lets
                // the next position start.
                let most_here = room.min(LONGEST) as usize;
                if (run > 0 || last >> 24 == LONGEST) && rep0 as usize <= at && src[at] == src[at - rep0 as usize] { offer!(extension(src, at, at - rep0 as usize, most_here), REP0, rep0, 0) }
                if rep1 as usize <= at && src[at] == src[at - rep1 as usize] { offer!(extension(src, at, at - rep1 as usize, most_here), REP1, rep1, 0) }
                // They join earlier ones: only this waits for the position before.
                for k in 0..N { let x = add(reached[k], all(here)); let better = less(x, price[k]); price[k] = pick(better, x, price[k]); step[k] = pick(better, matched[k], step[k]) }
                if most == LONGEST { busy = i + most as usize }
            }
            for k in 0..N - 1 { price[k] = slide(price[k], price[k + 1]); step[k] = slide(step[k], step[k + 1]) }
            price[N - 1] = slide(price[N - 1], load(cost[i + 32..].first_chunk().unwrap())); step[N - 1] = slide(step[N - 1], load(far_step[i + 32..].first_chunk().unwrap()));
            let back = rep0.max(16) as usize; let literal = here + prices.literal[src[at].wrapping_sub(if prices.subtract && at >= back { src[at - back] } else { 0 }) as usize] + prices.another[literals]; let matched = first(price[0]);
            i += 1;
            if matched <= literal {
                // Literals inherit the offset, so an unchanged offset means unchanged repeats.
                here = matched; last = first(step[0]) as u32; let source = i - (last >> 24) as usize; let previous = steps[source] & 0xffffff; rep0 = last & 0xffffff; rep1 = if rep0 == previous { second[source] } else { previous }; run = 0;
            } else { here = literal; last = rep0; run += 1 }
        }
        p.path.clear(); while i > 0 { let length = steps[i] >> 24; if length > 0 { p.path.push(i as u32) } i -= length.max(1) as usize }
    }
} }
#[cfg(all(target_arch = "x86_64", feature = "fast"))]
solver!(#[target_feature(enable = "avx512f,avx512vl,avx512bw,avx512dq,avx2,bmi1,bmi2,lzcnt,popcnt")] solve4, v16);
#[cfg(all(target_arch = "x86_64", feature = "fast"))]
solver!(#[target_feature(enable = "avx2,bmi1,bmi2,lzcnt,popcnt")] solve3, v8);
#[cfg(all(target_arch = "aarch64", target_feature = "neon", feature = "fast"))]
solver!(#[target_feature(enable = "neon")] solve2, neon);
solver!(solve_any, v4);
crate::wide::tiers!(fn solve(repeat: [u32; 2], prices: &Prices, p: &mut Parse, src: &[u8], from: usize, to: usize, anchor: usize) {
    3 => solve4(repeat, prices, p, src, from, to, anchor),
    2 => solve3(repeat, prices, p, src, from, to, anchor),
    neon => solve2(repeat, prices, p, src, from, to, anchor),
    _ => solve_any(repeat, prices, p, src, from, to, anchor),
});

impl Encoder {
    pub(crate) fn begin_parse(&mut self) {
        let prices = Prices::new(self.entropy, self.small, self.coding); let mut seen = Counts { kinds: [0; 4], tokens: [[0; 256]; 4], literals: [[0; 256]; 2], planes: [[0; 256]; 5] };
        // Sets out from what the code tables of small frames say: a code of n bits stands for 2^-n of the symbols.
        if self.entropy && self.books[1].known {
            for (k, book) in self.books.iter().enumerate().filter(|x| x.1.known) {
                for (s, &l) in book.lengths.iter().enumerate() {
                    let n = if l > 0 { 1 << (BITS - u32::from(l)) } else { 0 };
                    match k { 0 => for i in 0..4 { seen.kinds[s >> (2 * i) & 3] += n }, 1..=4 => seen.tokens[k - 1][s] = n, 5 => seen.literals[0][s] = n, 6..=8 => seen.planes[k - 4][s] = n, 9 | 10 => seen.planes[k - 9][s] = n, _ => seen.literals[1][s] = n }
                }
            }
            self.fresh = false; self.stale = true;
        }
        let p = &mut self.parse; p.model = Some(Box::new((prices, seen))); p.matches.resize(SEGMENT * self.nodes.max(2) as usize + 64, Found::default()); p.lists.resize(SEGMENT, List::default()); p.cost.resize(ROOM, 0); p.far_step.resize(ROOM, 0); p.second.resize(ROOM, 0); p.step.resize(ROOM, 0);
    }
}
pub(crate) fn run(e: &mut Encoder, source: Source, begin: usize, n: usize) -> usize {
    let mut out = e.sink.take().unwrap();
    let Source { all: src, end } = source; let mut p = std::mem::take(&mut e.parse); let mut model = p.model.take().unwrap(); let (prices, seen) = &mut *model; let (mut anchor, mut skip, mut from) = (begin, 0, begin); view!(v: 16 = src, n.min(src.len() - 16));
    while from < n {
        let to = n.min(from + SEGMENT); p.lists[..to - from].fill(List::default());
        if e.nodes > 0 { collect_trees(e, &mut p, src, from, to, end, &mut skip) } else { collect_rows(e, &mut p, src, from, to, src.len(), &mut skip) } if e.entropy { collect_triples(e, &mut p, src, from, to, end) }
        let passes = if !e.entropy { 1 } else if e.passes < 2 && e.fresh { 2 } else { e.passes }; e.fresh = false;
        for pass in 0..passes { if e.stale { prices.learn(seen) } solve([out.repeat(0), out.repeat(1)], prices, &mut p, src, from, to, anchor); e.stale = e.entropy; if e.stale { seen.observe(e, [out.repeat(0), out.repeat(1)], &p, src, from, anchor, pass > 0) } }
        let mut path = p.path.iter().rev().map(|&node| { let step = p.step[node as usize]; (from + node as usize - (step >> 24) as usize, step >> 24, step & 0xffffff) }).peekable();
        while let Some((start, mut length, offset)) = path.next() {
            // Rejoin what the search limit cut.
            while let Some((_, more, _)) = path.next_if(|x| x.2 == offset && x.0 == start + length as usize) { length += more }
            let run = (start - anchor) as u32; if !v.at(start as u32).is_some_and(|to| out.sequence(&v, to, run, length, offset, e.small)) { out = e.split(out, source, anchor, run, length, offset) }
            anchor = start + length as usize;
        }
        from = to;
    }
    p.model = Some(model); e.parse = p; e.sink = Some(out); anchor
}
