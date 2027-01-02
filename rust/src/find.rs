//! Matchers for all levels but the highest: tables of recent positions, and which match to take.
use crate::{known::{rows::{Look, Row, Rows}, sink::nearer, table, view}, encode::{Encoder, FRESH, STALE, Source}, least, tables::Far, wide::tiers};

#[derive(Clone, Default)]
pub(crate) struct Tables { pub rows: Vec<Row>, pub slots: Vec<u32>, pub recent: Vec<u32>, pub recent_bits: u32, pub links: Vec<u32>, pub far: Vec<Far> }
pub(crate) const AHEAD: usize = 32;

#[inline(always)]
pub(crate) fn in_reach(offset: u32, least: u32, window: u32) -> bool { offset.wrapping_sub(least) <= window - least }

// Matchers find sequences for [begin, n) and return where the literals after the last one start.
//
// Takes the first match, or a longer one at the next `LOOKS` positions. Slots go by the first PREFIX bytes. The stride grows after every
// 2^SKIP strides' worth of bytes without a match. Each slot holds the latest positions whose first bytes hash to it, the newest first.
#[inline(always)]
fn greedy<const PREFIX: u32, const SKIP: u32, const LOOKS: u32, const STRIDE: u32, const WAYS: usize, const SMALL: bool>(e: &mut Encoder, source: Source, begin: usize, n: usize) -> usize {
    let mut out = e.sink.take().unwrap();
    let mut slots = std::mem::take(&mut e.tables.slots); view!(v: 48 = source.all, (n - 8).min(source.all.len() - 48)); table!(t: WAYS = v, &mut slots);
    let (least, window, unused, src) = (least(SMALL), e.window, 64 - 8 * PREFIX, source.all); let (mut pos, mut anchor) = ((begin as u32).max(least), begin as u32);
    let picky = PREFIX < 8 && !SMALL && !e.entropy;
    macro_rules! write { ($to:expr, $count:expr, $length:expr, $offset:expr) => { { let (to, count) = ($to, $count); if !out.sequence(&v, to, count, $length, $offset, SMALL) { out = e.split(out, source, (to.get() - count) as usize, count, $length, $offset) } } } }
    macro_rules! insert { ($p:expr) => { { let p = v.at($p).unwrap(); let h = t.slot(v.load64(p) << unused); let old = t.get(h); t.push(h, old, p) } } }
    'search: while let Some(first) = v.at(pos) {
        let mut w = v.walk(first, out.repeat(0)); let mut key = v.load64(first); let mut h = t.slot(key << unused); let mut slot = t.get(h); let (mut step, mut limit) = (STRIDE, v.up_to(pos + (STRIDE << SKIP))); let (mut p, mut from, mut length);
        loop {
            let next = if let Some(x) = w.ahead(step, limit) { x } else { let Some(x) = w.ahead(step, v.last()) else { break 'search }; step = (step + 1).min(32); limit = v.up_to(x.pos().get() + (STRIDE << SKIP)); x };
            let next_key = v.load64(next.pos()); let g = t.slot(next_key << unused); t.push(h, slot, w.pos()); let mut next_slot = t.get(g);
            // Larger tables miss the cache more, and the candidates' own misses fill the window of instructions that could hide it.
            if WAYS > 1 { t.prefetch(t.slot(v.load64(v.up_to(next.pos().get() + 8 * step)) << unused)) }
            // A repeat costs no offset: four bytes one position ahead beat most table matches.
            if v.repeated(&w) == (key >> 8) as u32 { p = v.at(w.pos().get() + 1).unwrap(); from = v.at(p.get() - out.repeat(0)).unwrap(); length = v.extension(p, from, n); break }
            p = w.pos();
            if slot.iter().any(|&way| (v.load64(way) ^ key) << unused == 0) {
                from = slot[0]; length = 0; let offset = p.get() - from.get();
                // Retain a near equal prefix until its distance permits a 32-byte copy.
                if offset < least { t.set(h, slot); next_slot = t.get(g) } else if offset <= window { length = v.extension(p, from, n) }
                for &way in &slot[1..] { if in_reach(p.get().wrapping_sub(way.get()), least, window) { let l = v.extension(p, way, n); if l > length { length = l; from = way } } }
                // Matches that decode slowly have to save more.
                if length >= PREFIX + if picky && !(FRESH..STALE).contains(&(p.get() - from.get())) { 4 } else { 0 } {
                    if LOOKS > 0 && step == 1 {
                        let (mut rivals, mut i, mut q, mut look) = (next_slot, g, next.pos(), 1);
                        loop {
                            // One compare that ends past the current match rejects most rivals.
                            let held = length; let end = v.end(q, held);
                            for k in 0..WAYS { let way = rivals[k]; if v.end(way, held) == end && in_reach(q.get().wrapping_sub(way.get()), least, window) { let l = v.extension(q, way, n); if l > length + 1 { t.push(i, rivals, q); p = q; from = way; length = l } } }
                            if look == LOOKS { break } let Some(more) = v.at(q.get() + 1) else { break }; look += 1; q = more; i = t.slot(v.load64(q) << unused); rivals = t.get(i);
                        }
                    }
                    break;
                }
            }
            w = next; key = next_key; h = g; slot = next_slot;
        }
        // Extend backwards: how far is unpredictable, but rarely eight bytes.
        let (found, offset) = (p.get(), p.get() - from.get()); pos = found; let mut back = 8;
        if from.get() >= 8 { let x = v.load64(v.at(pos - 8).unwrap()) ^ v.load64(v.at(from.get() - 8).unwrap()); back = (x.leading_zeros() / 8).min(pos - anchor); pos -= back; length += back }
        if back == 8 { while pos > anchor && pos > offset && src[pos as usize - 1] == src[(pos - 1 - offset) as usize] { pos -= 1; length += 1 } }
        write!(v.at(pos).unwrap(), pos - anchor, length, offset); pos += length; anchor = pos; if pos > v.last().get() { break }
        insert!(pos - 2); insert!(found + 2); insert!(found + 4);
        // A record with one changed field returns to the offset before last.
        while let Some(at) = v.at(pos) {
            let offset = out.repeat(1); let from = v.at(pos - offset).unwrap(); if v.load64(at) as u32 != v.load64(from) as u32 { break }
            length = v.extension(at, from, n); insert!(pos); write!(at, 0, length, offset); pos += length; anchor = pos;
        }
    }
    drop(t); e.tables.slots = slots; e.sink = Some(out); anchor as usize
}

// Approximate bits a match saves: byte per byte, less command and its offset.
#[derive(Clone, Copy, Default)]
struct Choice { bits: i32, length: u32, offset: u32 }
impl Choice { #[inline(always)] fn offer(&mut self, bits: i32, length: u32, offset: u32) { if bits > self.bits { *self = Choice { bits, length, offset } } } }

// Takes the best match at a position, unless one of the next `LOOKS` does better or it has `ENOUGH` bytes. Positions inside a match are stored
// `STRIDE` apart. Prefixes that alternate between two neighbouring rows, their sides, remember twice as many positions. Both the tables and
// the window are larger than the L2 cache, so rows are prefetched well before.
#[inline(always)]
fn lazy<const LOOKS: usize, const STRIDE: u32, const ENOUGH: u32, const NEARBY: bool, const SIDES: u32, const SMALL: bool>(e: &mut Encoder, source: Source, begin: usize, n: usize, look: impl Look) -> usize {
    let mut out = e.sink.take().unwrap();
    let mut tables = std::mem::take(&mut e.tables); let mut rows = Rows::new(&mut tables.rows); let mut recent = tables.recent.first_chunk_mut::<{ 1 << 15 }>(); let src = source.all; let (least, window, nearest) = (least(SMALL), e.window, nearer(SMALL)); let last = (n - 8).min(src.len() - 16);
    // One that starts later has to save patience more per position.
    let (byte, command, near, mut far, patience, fresh) = match (e.entropy, SMALL) { (false, true) => (8, 10, 8, 16, 0, 8), (false, false) => (8, 10, 16, 24, 0, 8), (true, true) => (6, 6, 7, 13, 3, 0), (true, false) => (6, 6, 13, 19, 3, 0) }; let mut stale = far;
    view!(v: 16 = src, last); let (n, mut pos, mut anchor) = (n as u32, (begin as u32).max(least), begin as u32); let moved = e.moved as usize;
    macro_rules! write { ($to:expr, $count:expr, $length:expr, $offset:expr) => { { let (to, count) = ($to, $count); if !out.sequence(&v, to, count, $length, $offset, SMALL) { out = e.split(out, source, (to.get() - count) as usize, count, $length, $offset) } } } }
    macro_rules! ahead { ($p:expr) => { { let key = v.load64(v.up_to($p.get() + AHEAD as u32)); rows.prefetch(key, false); if SIDES == 2 { rows.prefetch(key, true) } } } }
    macro_rules! recent { ($p:expr) => { recent.as_mut().unwrap()[(v.load32($p).wrapping_mul(2654435761) >> 17) as usize] } }
    // Notes an earlier position, which is far enough to be copied from.
    macro_rules! note { ($p:expr) => { if let Some(old) = v.before($p, least) { recent!(old) = old.get() } } }
    // The match at p that saves most among both repeats, the rows' and, if there is a table of them, the latest nearby with four equal bytes.
    macro_rules! search { ($p:expr) => { {
        let p = $p; let limit = (n - p.get()).min(1 << 20); let mut best = Choice::default(); let value = |length: u32, offset: u32, cost: i32| byte * length as i32 - command - cost - if offset < FRESH { fresh } else { 0 };  // Scores stay small; a repeat continues the match.
        for k in 0..2 { let offset = out.repeat(k); let length = v.prefix(p, v.before(p, offset).unwrap(), limit); if length > 1 { best.offer(value(length, offset, 0), length, offset) } }
        if NEARBY {
            note!(p); let offset = p.get().wrapping_sub(recent!(p));
            if in_reach(offset, least, window.min(nearest - least)) { let length = v.prefix(p, v.before(p, offset).unwrap(), limit); if length > 3 { best.offer(value(length, offset, near), length, offset) } }
        }
        ahead!(p); let (key, side, now) = (v.load64(p), SIDES == 2 && p.get() % 2 != 0, p.get() as usize + moved); let mut found = [0; 16]; let (row, at) = rows.row(key, side); let mut count = look(row, at, now, &mut found); row.store(at, now, least);
        let mut merged = [0; 32]; let from: &[u32] = if SIDES == 2 {
            let (row, at) = rows.row(key, !side); let mut second = [0; 16]; let more = look(row, at, now, &mut second); let (mut i, mut j) = (0, 0);
            for x in &mut merged[..count + more] { let (a, b) = (found[i & 15], second[j & 15]); let other = i == count || (j < more && b < a); *x = if other { b } else { a }; j += usize::from(other); i += usize::from(!other) }
            count += more; &merged
        } else { &found };
        // Each candidate that matches more than every nearer one, and more than what is there. One compare that ends with the first byte that
        // would improve rejects most.
        let mut beat = best.length.max(4); let mut here = v.here(p, least, window, beat, limit);
        for &offset in &from[..count] {
            let Some(q) = v.rival(&here, offset) else { continue };
            let length = v.prefix(p, q, limit); if length > beat { beat = length; v.beat(&mut here, beat, limit); best.offer(value(length, offset, if offset < nearest { near } else if offset < STALE { far } else { stale }), length, offset) }
        }
        best
    } } }
    while let Some(first) = v.at(pos) {
        // Doing without a far match saves a command, unless the literals before it nearly fill one anyway.
        if !e.entropy && !SMALL { let more = if (pos - anchor) % 7 < 4 { 8 } else { 0 }; far = 24 + more; stale = far + more }
        let mut best = search!(first); if best.bits == 0 { pos += (1 + ((pos - anchor) >> 8)).min(32); continue }
        let (mut skip, mut look) = (0, 1); while look <= skip + LOOKS as u32 && best.length < ENOUGH { let Some(p) = first.ahead(look, v.last()) else { break }; let other = search!(p); if other.bits > best.bits + (look - skip) as i32 * patience { best = other; skip = look } look += 1 }
        let Choice { offset, mut length, .. } = best; let mut start = pos + skip; let next = start + length; while start > anchor && start > offset && src[start as usize - 1] == src[(start - 1 - offset) as usize] { start -= 1; length += 1 }
        write!(v.at(start).unwrap(), start - anchor, length, offset);
        let stop = v.up_to(next - 1); let mut p = first.ahead(look, stop); while let Some(q) = p { ahead!(q); let (row, at) = rows.row(v.load64(q), SIDES == 2 && q.get() % 2 != 0); row.store(at, q.get() as usize + moved, least); if NEARBY { note!(q) } p = q.ahead(STRIDE, stop) }
        pos = next; anchor = next;
    }
    e.tables = tables; e.sink = Some(out); anchor as usize
}

macro_rules! matchers {
    ($($name:ident = greedy<$($x:tt),*>;)*) => { $(tiers!(fn $name(e: &mut Encoder, src: Source<'_>, begin: usize, n: usize) -> usize { greedy::<$($x),*>(e, src, begin, n) });)* };
    ($($name:ident = lazy<$($x:tt),*>;)*) => { $(tiers!(fn $name(e: &mut Encoder, src: Source<'_>, begin: usize, n: usize) -> usize {
        3 => lazy::<$($x),*>(e, src, begin, n, |r, at, p, found| r.find_at_once(at, p, found)), 2 => lazy::<$($x),*>(e, src, begin, n, Row::find),
        neon => lazy::<$($x),*>(e, src, begin, n, |r, at, p, found| r.find_in_order(at, p, found)), _ => lazy::<$($x),*>(e, src, begin, n, Row::find)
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
pub(crate) fn run(e: &mut Encoder, src: Source, begin: usize, n: usize) -> usize {
    let at = |l: i32| (l + 3) as usize; let l = e.level; if l > 9 { return crate::optimal::run(e, src, begin, n) }
    let matcher = if e.small { (if e.entropy { [small_a, small_b, small_c, small0, small0, small0, small3e, small4e, small5, small5, small9, small9, small9] } else { [small_a, small_b, small_c, small0, small0, small0, small3, small4, small5, small5, small9, small9, small9] })[at(l)] }
    else { [a, b, c, m0, m1, m2, m3, m4, m5, m6, m7, m8, m9][at(l) + usize::from(e.entropy && l == -3)] }; matcher(e, src, begin, n)
}
