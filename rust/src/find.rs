//! Matchers for all levels but the highest: tables of recent positions, and which match to take.
use crate::{encode::{Encoder, FRESH, STALE, Source, nearer}, hash::P1, least, load32, load64, tables::Far, wide::{equal16, piece, prefetch, prefix32, tiers}};

// A cache line: twelve recent positions of a five-byte prefix, modulo the greatest window, with a tag for the bytes that follow the prefix on
// top. Of the candidates only the nearest and those that match seven bytes are worth a visit, so most cost no cache miss.
#[derive(Clone, Copy, Default)]
#[repr(C, align(64))]
pub(crate) struct Row { pub position: [u32; 12], tag: [u8; 12], newest: u32 }
#[derive(Clone, Default)]
pub(crate) struct Tables { pub rows: Vec<Row>, pub slots: Vec<u32>, pub recent: Vec<u32>, pub recent_bits: u32, pub links: Vec<u32>, pub far: Vec<Far> }
pub(crate) const AHEAD: usize = 32;

#[inline(never)]
fn prefix_from(src: &[u8], a: usize, b: usize, mut i: usize, n: usize) -> u32 {
    let (x, y) = (&src[a..a + n], &src[b..b + n]);
    while let (Some(x), Some(y)) = (piece(x, i), piece(y, i)) { let k = prefix32(x, y); i += k as usize; if k < 32 { return i as u32 } }
    while let (Some(x), Some(y)) = (piece::<8>(x, i), piece::<8>(y, i)) { let k = (u64::from_le_bytes(*x) ^ u64::from_le_bytes(*y)).trailing_zeros() / 8; i += k as usize; if k < 8 { return i as u32 } }
    while i < n && x[i] == y[i] { i += 1 } i as u32
}
/// How many of the n bytes at a and b are equal.
#[inline(always)]
pub(crate) fn prefix(src: &[u8], a: usize, b: usize, n: usize) -> u32 {
    if n < 8 { return prefix_from(src, a, b, 0, n) }
    let x = load64(src, a) ^ load64(src, b); if x != 0 { x.trailing_zeros() / 8 } else { prefix_from(src, a, b, 8, n) }
}
/// The same for lengths that vary from call to call: only 32 equal bytes or a nearby end cost a branch.
#[inline(always)]
pub(crate) fn extension(src: &[u8], a: usize, b: usize, n: usize) -> u32 {
    if n < 32 { return prefix(src, a, b, n) }
    let x = prefix32(piece(src, a).unwrap(), piece(src, b).unwrap()); if x < 32 { x } else { prefix_from(src, a, b, 32, n) }
}
#[inline(always)]
pub(crate) fn in_reach(offset: u32, least: u32, window: u32) -> bool { offset.wrapping_sub(least) <= window - least }

// Matchers find sequences for [begin, n) and return where the literals after the last one start.
//
// Takes the first match, or a longer one at the next `LOOKS` positions. Slots go by the first PREFIX bytes. The stride grows after every
// 2^SKIP strides' worth of bytes without a match. Each slot holds the latest positions whose first bytes hash to it, the newest first.
#[inline(always)]
fn greedy<const PREFIX: u32, const SKIP: u32, const LOOKS: u32, const STRIDE: usize, const WAYS: usize, const SMALL: bool>(e: &mut Encoder, s: &mut [u8], source: Source, begin: usize, n: usize) -> usize {
    let mut table = std::mem::take(&mut e.tables.slots); let slots = table.as_chunks_mut::<WAYS>().0; let src = source.all; let (least, window) = (least(SMALL), e.window);
    let (last, unused, shift) = ((n - 8).min(src.len() - 48), 64 - 8 * PREFIX, 64 - e.hash_bits); let (mut pos, mut anchor, mut out) = (begin.max(least as usize), begin, e.at);
    // One limit for all loads takes the least time: 32 bytes have to be there.
    let load = |p: usize| u64::from_le_bytes(*piece::<32>(src, p).unwrap().first_chunk().unwrap());
    let picky = PREFIX < 8 && !SMALL && !e.entropy; let hash = |key: u64| ((key << unused).wrapping_mul(P1) >> shift) as usize;
    macro_rules! push { ($h:expr, $slot:expr, $p:expr) => { { let old = $slot; let mut new = [$p as u32; WAYS]; new[1..].copy_from_slice(&old[..WAYS - 1]); slots[$h] = new } } }
    macro_rules! insert { ($p:expr) => { { let p = $p; let h = hash(load(p)); push!(h, slots[h], p) } } }
    macro_rules! extend { ($p:expr, $offset:expr) => { extension(src, $p, $p - $offset as usize, n - $p) } }
    'search: while pos <= last {
        let mut key = load(pos); let mut h = hash(key); let mut slot = slots[h]; let (mut step, mut limit, repeat) = (STRIDE, last.min(pos + (STRIDE << SKIP)), out.repeat[0] as usize); let (mut offset, mut length);
        loop {
            let next = pos + step;
            if next > limit { if next > last { break 'search } step = (step + 1).min(32); limit = last.min(next + (STRIDE << SKIP)) }
            let next_key = load(next); let g = hash(next_key); push!(h, slot, pos); let mut next_slot = slots[g];
            // Larger tables miss the cache more, and the candidates' own misses fill the window of instructions that could hide it.
            if WAYS > 1 { prefetch(slots, hash(load((next + 8 * step).min(last)))) }
            // A repeat costs no offset: four bytes one position ahead beat most table matches.
            if load32(src, pos + 1 - repeat) == (key >> 8) as u32 { pos += 1; offset = repeat as u32; length = extend!(pos, offset); break }
            let hit = slot.iter().any(|&way| (load(way as usize) ^ key) << unused == 0);
            if hit {
                offset = pos as u32 - slot[0]; length = 0;
                // Retain a near equal prefix until its distance permits a 32-byte copy.
                if offset < least { slots[h] = slot; next_slot = slots[g] } else if offset <= window { length = extend!(pos, offset) }
                for &way in &slot[1..] { let o = pos as u32 - way; if in_reach(o, least, window) { let l = extend!(pos, o); if l > length { length = l; offset = o } } }
                // Matches that decode slowly have to save more.
                if length >= PREFIX + if picky && !(FRESH..STALE).contains(&offset) { 4 } else { 0 } {
                    if LOOKS > 0 && step == 1 {
                        let (mut rivals, mut i, mut p, mut look) = (next_slot, g, next, 1);
                        loop {
                            // One compare that ends past the current match rejects most rivals.
                            let tail = length.min(40) as usize - 2; let end = load32(src, p + tail);
                            for k in 0..WAYS { let q = rivals[k]; if load32(src, q as usize + tail) == end && in_reach((p as u32).wrapping_sub(q), least, window) { let l = extend!(p, p as u32 - q); if l > length + 1 { push!(i, rivals, p); pos = p; offset = p as u32 - q; length = l } } }
                            if look == LOOKS || p == last { break } look += 1; p += 1; i = hash(load(p)); rivals = slots[i];
                        }
                    }
                    break;
                }
            }
            pos = next; key = next_key; h = g; slot = next_slot;
        }
        // Extend backwards: how far is unpredictable, but rarely eight bytes.
        let (found, o) = (pos, offset as usize); let mut back = 8;
        if pos >= o + 8 { let x = load(pos - 8) ^ load(pos - o - 8); back = ((x.leading_zeros() / 8) as usize).min(pos - anchor); pos -= back; length += back as u32 }
        if back == 8 { while pos > anchor && pos > o && src[pos - 1] == src[pos - 1 - o] { pos -= 1; length += 1 } }
        e.sequence(s, &mut out, source, anchor, (pos - anchor) as u32, length, offset, SMALL); pos += length as usize; anchor = pos; if pos > last { break }
        insert!(pos - 2); insert!(found + 2); insert!(found + 4);
        // A record with one changed field returns to the offset before last.
        while pos <= last && load32(src, pos) == load32(src, pos - out.repeat[1] as usize) {
            let offset = out.repeat[1]; length = extend!(pos, offset); insert!(pos); e.sequence(s, &mut out, source, pos, 0, length, offset, SMALL); pos += length as usize; anchor = pos;
        }
    }
    e.at = out; e.tables.slots = table; anchor
}

// A row, a tag for the same five bytes, and one for the two that follow.
#[derive(Clone, Copy)]
pub(crate) struct Place { pub row: usize, tag: u8, next: u8 }
#[inline(always)]
pub(crate) fn find_row(bits: u32, key: u64, side: usize) -> Place {
    let h = (key << 24).wrapping_mul(P1); Place { row: (h >> (64 - bits)) as usize ^ side, tag: (h >> (56 - bits)) as u8, next: (((key >> 40) as u32 & 0xffff).wrapping_mul(0x9e3779b1) >> 24) as u8 }
}
/// How a tier looks up a row.
pub(crate) trait Look: Fn(&Row, Place, usize, &mut [u32; 16]) -> usize + Copy {}
impl<T: Fn(&Row, Place, usize, &mut [u32; 16]) -> usize + Copy> Look for T {}
impl Row {
    #[inline(always)]
    pub fn store(&mut self, at: Place, p: usize, least: u32) {
        // An equal prefix too close to copy from would only displace a usable one. Selects: tags are unpredictable.
        let (p, newest) = (p as u32, (self.newest % 16).min(11) as usize); let old = self.position[newest]; let then = if newest > 0 { newest - 1 } else { 11 }; let close = (self.tag[newest] == at.tag) & (p.wrapping_sub(old) & 0xffffff < least);
        let to = if close { newest } else { then }; self.newest = to as u32; self.position[to] = if close { old } else { p & 0xffffff | u32::from(at.next) << 24 }; self.tag[to] = at.tag;
    }
    /// Returns how many offsets of candidates it wrote, nearest first.
    #[inline(always)]
    pub fn find(&self, at: Place, p: usize, found: &mut [u32; 16]) -> usize {
        let first = self.newest; let mut tag = [0; 16]; tag[..12].copy_from_slice(&self.tag); let next = std::array::from_fn(|i| if i < 12 { (self.position[i] >> 24) as u8 } else { 0 });
        let (mut tags, mut nexts) = (equal16(&tag, &[at.tag; 16]) & 0xfff, equal16(&next, &[at.next; 16]) & 0xfff);
        tags = (tags >> first | tags << (12 - first)) & 0xfff; nexts = nexts >> first | nexts << (12 - first); let mut m = tags & (nexts | tags & tags.wrapping_neg()); let mut n = 0;
        while m != 0 { let i = first + m.trailing_zeros(); found[n & 15] = (p as u32).wrapping_sub(self.position[(if i < 12 { i } else { i - 12 }) as usize]) & 0xffffff; n += 1; m &= m - 1 }
        n
    }
    #[cfg(all(target_arch = "aarch64", target_feature = "neon", feature = "fast"))]
    #[target_feature(enable = "neon")] #[inline]
    pub fn find_in_order(&self, at: Place, p: usize, found: &mut [u32; 16]) -> usize {
        use {crate::wide::cast, std::arch::aarch64::*};
        // Newest first, with four mask bits for each.
        let mask = |x: uint8x16_t| vget_lane_u64::<0>(vreinterpret_u64_u8(vshrn_n_u16::<4>(vreinterpretq_u16_u8(x)))); let [a, b, c, tags]: [uint8x16_t; 4] = cast(*self); let first = self.newest;
        let k = vaddq_u8(vdupq_n_u8(first as u8), cast(std::array::from_fn::<u8, 16, _>(|i| if i < 12 { i as u8 } else { 0 }))); let from = vminq_u8(k, vsubq_u8(k, vdupq_n_u8(12)));
        let m = mask(vceqq_u8(vqtbl1q_u8(tags, from), vdupq_n_u8(at.tag))) & 0x111111111111; let mut m = m & (mask(vceqq_u8(vqtbl3q_u8(uint8x16x3_t(a, b, c), vorrq_u8(vshlq_n_u8::<2>(from), vdupq_n_u8(3))), vdupq_n_u8(at.next))) | m & m.wrapping_neg()); let mut n = 0;
        while m != 0 { let i = first + m.trailing_zeros() / 4; found[n & 15] = (p as u32).wrapping_sub(self.position[(if i < 12 { i } else { i - 12 }) as usize]) & 0xffffff; n += 1; m &= m - 1 }
        n
    }
    #[cfg(all(target_arch = "x86_64", feature = "fast"))]
    #[target_feature(enable = "avx512f,avx512vl,avx512bw,popcnt")] #[inline]
    pub fn find_at_once(&self, at: Place, p: usize, found: &mut [u32; 16]) -> usize {
        use {crate::wide::cast, std::arch::x86_64::*};
        let row = cast(*self); let first = self.newest; let k = _mm512_add_epi32(_mm512_set1_epi32(first as i32), cast::<[i32; 16], _>(std::array::from_fn(|i| i as i32)));
        let tags = _mm_cmpeq_epi8_mask(_mm512_extracti32x4_epi32::<3>(row), _mm_set1_epi8(at.tag as i8)) as u32 & 0xfff; let m = (tags >> first | tags << (12 - first)) & 0xfff;
        let q = _mm512_permutexvar_epi32(_mm512_min_epu32(k, _mm512_sub_epi32(k, _mm512_set1_epi32(12))), row); let hits = m & (u32::from(_mm512_cmpeq_epi32_mask(_mm512_srli_epi32::<24>(q), _mm512_set1_epi32(at.next.into()))) | m & m.wrapping_neg());
        *found = cast(_mm512_maskz_compress_epi32(hits as u16, _mm512_and_si512(_mm512_sub_epi32(_mm512_set1_epi32(p as i32), q), _mm512_set1_epi32(0xffffff)))); hits.count_ones() as usize
    }
}

// Approximate bits a match saves: byte per byte, less command and its offset.
#[derive(Clone, Copy, Default)]
struct Choice { bits: i32, length: u32, offset: u32 }
impl Choice { #[inline(always)] fn offer(&mut self, bits: i32, length: u32, offset: u32) { if bits > self.bits { *self = Choice { bits, length, offset } } } }

// Takes the best match at a position, unless one of the next `LOOKS` does better or it has `ENOUGH` bytes. Positions inside a match are stored
// `STRIDE` apart. Prefixes that alternate between two neighbouring rows, their sides, remember twice as many positions. Both the tables and
// the window are larger than the L2 cache, so rows are prefetched well before.
#[inline(always)]
fn lazy<const LOOKS: usize, const STRIDE: usize, const ENOUGH: u32, const NEARBY: bool, const SIDES: usize, const SMALL: bool>(e: &mut Encoder, s: &mut [u8], source: Source, begin: usize, n: usize, look: impl Look) -> usize {
    let mut tables = std::mem::take(&mut e.tables); let (rows, recent) = (&mut tables.rows[..], &mut tables.recent[..]); let src = source.all; let (least, bits, window, nearest) = (least(SMALL), e.hash_bits, e.window, nearer(SMALL)); let last = (n - 8).min(src.len() - 16);
    // One that starts later has to save patience more per position.
    let (byte, command, near, mut far, patience, fresh) = match (e.entropy, SMALL) { (false, true) => (8, 10, 8, 16, 0, 8), (false, false) => (8, 10, 16, 24, 0, 8), (true, true) => (6, 6, 7, 13, 3, 0), (true, false) => (6, 6, 13, 19, 3, 0) }; let mut stale = far;
    let (mut pos, mut anchor, mut out) = (begin.max(least as usize), begin, e.at); let (back, moved) = (least as usize, e.moved as usize);
    let place = |p: usize, side: usize| find_row(bits, load64(src, p), side);
    macro_rules! ahead { ($p:expr) => { { let q = ($p + AHEAD).min(last); for side in 0..SIDES { prefetch(rows, place(q, side).row) } } } }
    macro_rules! recent { ($p:expr) => { recent[(load32(src, $p).wrapping_mul(2654435761) >> 17) as usize] } }
    // The match at p that saves most among both repeats, the rows' and, if there is a table of them, the latest nearby with four equal bytes.
    macro_rules! search { ($p:expr) => { {
        let p: usize = $p; let limit = (n - p).min(1 << 20); let mut best = Choice::default(); let value = |length: u32, offset: u32, cost: i32| byte * length as i32 - command - cost - if offset < FRESH { fresh } else { 0 };  // Scores stay small; a repeat continues the match.
        for offset in out.repeat { let length = prefix(src, p, p - offset as usize, limit); if length > 1 { best.offer(value(length, offset, 0), length, offset) } }
        if NEARBY {
            recent!(p - back) = (p - back) as u32; let offset = p as u32 - recent!(p);
            if in_reach(offset, least, window.min(nearest - least)) { let length = prefix(src, p, p - offset as usize, limit); if length > 3 { best.offer(value(length, offset, near), length, offset) } }
        }
        ahead!(p); let at = place(p, p % SIDES); let mut found = [0; 16]; let mut count = look(&rows[at.row], at, p + moved, &mut found); rows[at.row].store(at, p + moved, least);
        let mut merged = [0; 32]; let from: &[u32] = if SIDES == 2 {
            let other = place(p, !p % 2); let mut second = [0; 16]; let more = look(&rows[other.row], other, p + moved, &mut second); let (mut i, mut j) = (0, 0);
            for x in &mut merged[..count + more] { let (a, b) = (found[i & 15], second[j & 15]); let other = i == count || (j < more && b < a); *x = if other { b } else { a }; j += usize::from(other); i += usize::from(!other) }
            count += more; &merged
        } else { &found };
        // Each candidate that matches more than every nearer one, and more than what is there. One compare that ends with the first byte that
        // would improve rejects most.
        let mut beat = best.length.max(4); let mut tail = (beat as usize).min(limit - 1) - 3;
        for &offset in &from[..count] {
            if !in_reach(offset, least, window) || load32(src, p - offset as usize + tail) != load32(src, p + tail) { continue }
            let length = prefix(src, p, p - offset as usize, limit); if length > beat { beat = length; tail = (beat as usize).min(limit - 1) - 3; best.offer(value(length, offset, if offset < nearest { near } else if offset < STALE { far } else { stale }), length, offset) }
        }
        best
    } } }
    while pos <= last {
        // Doing without a far match saves a command, unless the literals before it nearly fill one anyway.
        if !e.entropy && !SMALL { let more = if (pos - anchor) % 7 < 4 { 8 } else { 0 }; far = 24 + more; stale = far + more }
        let mut best = search!(pos); if best.bits == 0 { pos += (1 + ((pos - anchor) >> 8)).min(32); continue }
        let (mut skip, mut look) = (0, 1); while look <= skip + LOOKS && best.length < ENOUGH && pos + look <= last { let other = search!(pos + look); if other.bits > best.bits + (look - skip) as i32 * patience { best = other; skip = look } look += 1 }
        let Choice { offset, mut length, .. } = best; let (mut start, o) = (pos + skip, offset as usize); let next = start + length as usize; while start > anchor && start > o && src[start - 1] == src[start - 1 - o] { start -= 1; length += 1 }
        e.sequence(s, &mut out, source, anchor, (start - anchor) as u32, length, offset, SMALL);
        for p in (pos + look..next.min(last + 1)).step_by(STRIDE) { ahead!(p); let at = place(p, p % SIDES); rows[at.row].store(at, p + moved, least); if NEARBY { recent!(p - back) = (p - back) as u32 } }
        pos = next; anchor = next;
    }
    e.at = out; e.tables = tables; anchor
}

macro_rules! matchers {
    ($($name:ident = greedy<$($x:tt),*>;)*) => { $(tiers!(fn $name(e: &mut Encoder, s: &mut [u8], src: Source<'_>, begin: usize, n: usize) -> usize { greedy::<$($x),*>(e, s, src, begin, n) });)* };
    ($($name:ident = lazy<$($x:tt),*>;)*) => { $(tiers!(fn $name(e: &mut Encoder, s: &mut [u8], src: Source<'_>, begin: usize, n: usize) -> usize {
        3 => lazy::<$($x),*>(e, s, src, begin, n, |r, at, p, found| r.find_at_once(at, p, found)), 2 => lazy::<$($x),*>(e, s, src, begin, n, Row::find),
        neon => lazy::<$($x),*>(e, s, src, begin, n, |r, at, p, found| r.find_in_order(at, p, found)), _ => lazy::<$($x),*>(e, s, src, begin, n, Row::find)
    });)* };
}
matchers! {
    a = greedy<8, 5, 0, 17, 1, false>; b = greedy<8, 5, 0, 9, 1, false>; c = greedy<8, 5, 0, 3, 1, false>; m0 = greedy<8, 5, 0, 1, 1, false>; m1 = greedy<7, 5, 0, 1, 1, false>; m2 = greedy<6, 6, 1, 1, 1, false>;
    m3 = greedy<5, 6, 2, 1, 2, false>; m4 = greedy<5, 6, 2, 1, 4, false>;
    small_a = greedy<6, 5, 0, 17, 1, true>; small_b = greedy<6, 5, 0, 9, 1, true>; small_c = greedy<5, 5, 0, 1, 1, true>; small0 = greedy<5, 6, 1, 1, 1, true>; small3 = greedy<4, 6, 2, 1, 2, true>; small3e = greedy<5, 6, 2, 1, 2, true>;
    small4 = greedy<4, 6, 2, 1, 4, true>; small4e = greedy<5, 6, 2, 1, 4, true>;
}
matchers! {
    m5 = lazy<1, 2, 8, false, 1, false>; m6 = lazy<1, 2, 24, false, 1, false>; m7 = lazy<1, 1, 24, true, 1, false>; m8 = lazy<2, 1, 32, true, 1, false>; m9 = lazy<2, 1, 48, true, 2, false>;
    small5 = lazy<1, 1, 24, true, 1, true>; small9 = lazy<2, 1, 48, true, 2, true>;
}
// Huffman coding takes a third of the time at the fastest levels and recovers part of what longer strides lose, so there it gets those of the
// level below.
pub(crate) fn run(e: &mut Encoder, s: &mut [u8], src: Source, begin: usize, n: usize) -> usize {
    let at = |l: i32| (l + 3) as usize; let l = e.level; if l > 9 { return crate::optimal::run(e, s, src, begin, n) }
    let matcher = if e.small { (if e.entropy { [small_a, small_b, small_c, small0, small0, small0, small3e, small4e, small5, small5, small9, small9, small9] } else { [small_a, small_b, small_c, small0, small0, small0, small3, small4, small5, small5, small9, small9, small9] })[at(l)] }
    else { [a, b, c, m0, m1, m2, m3, m4, m5, m6, m7, m8, m9][at(l) + usize::from(e.entropy && l == -3)] }; matcher(e, s, src, begin, n)
}
