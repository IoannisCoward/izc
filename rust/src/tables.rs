//! Keeping the matchers' tables: made for a frame, primed with a dictionary, moved along with a stream; and long matches from far back.
use crate::{dictionary::Dictionary, encode::{Encoder, PRESETS, Source, width}, find::Tables, hash::P1, known::{prefix, rows::{Row, Rows}, trees::NO_NODE}, load32, load64, optimal::{SEGMENT, collect_trees}, wide::{prefetch, tiers}};

pub(crate) const NEAREST_COPY: u32 = 22;
const SAMPLED: usize = 4096;
/// A position and more of its hash.
#[derive(Clone, Copy)]
pub(crate) struct Far { at: u32, tag: u32 }
const NOWHERE: Far = Far { at: u32::MAX, tag: u32::MAX };
#[derive(Clone, Copy)]
pub(crate) struct Copied { pub start: usize, pub length: usize, pub offset: u32 }

impl Encoder {
    // Makes room for the positions of a frame of up to n bytes, dictionary included. Twelve positions to a row.
    pub(crate) fn size_tables(&mut self, n: u64) {
        let n = n.min(1 << 31); let (preset, wide, l) = (&PRESETS[(self.level + 3) as usize], width(n | 512), self.level); let rows = l > 4 && self.nodes == 0; self.hash_bits = preset.hash.min(if rows { wide - 2 } else { wide }); let (slots, t) = (1 << self.hash_bits, &mut self.tables);
        t.rows.resize(if rows { slots } else { 0 }, Row::default()); t.slots.size(if rows { 0 } else if l > 4 { slots } else { preset.ways * slots }); t.far.resize(if self.far_bits > 0 { 1 << self.far_bits } else { 0 }, NOWHERE);
        t.recent_bits = if l < 10 { 15 } else { wide.min(17) }; let recent = if l >= 10 { self.entropy } else { l >= if self.small { 5 } else { 7 } }; t.recent.resize(if recent { 1 << t.recent_bits } else { 0 }, 0);
        t.links.resize(if self.nodes > 0 { 2 * (n as usize).next_power_of_two().min(1 << self.window_bits.max(16)) } else { 0 }, 0);
    }
    pub(crate) fn forget(&mut self) { let t = &mut self.tables; t.rows.fill(Row::default()); t.slots.fill(if self.nodes > 0 { NO_NODE } else { 0 }); t.recent.fill(0); t.far.fill(NOWHERE) }

    // Enters positions into the tables, or takes back what these did: every slot they can have changed becomes what was kept of it. Trees are
    // entered by searching them.
    fn visit(&mut self, src: &[u8], from: usize, to: usize, restore: bool) {
        let (t, kept, bits, preset) = (&mut self.tables, &self.kept, self.hash_bits, &PRESETS[(self.level + 3) as usize]); let ways = preset.ways;
        let moved = self.moved as usize; for p in from..to {
            let key = load64(src, p); let short = key as u32;
            if preset.prefix > 0 {
                let h = ways * ((key << (64 - 8 * preset.prefix)).wrapping_mul(P1) >> (64 - bits)) as usize; if restore { t.slots.copy(&kept.slots, h..h + ways) } else { let slot = &mut t.slots.change()[h..h + ways]; slot.copy_within(..ways - 1, 1); slot[0] = p as u32 }
            } else if self.nodes == 0 { let mut rows = Rows::new(&mut t.rows); let side = p % ways != 0; if restore { let i = rows.index(key, side); t.rows[i] = kept.rows[i] } else { let (row, at) = rows.row(key, side); row.store(at, p + moved, 32) } }
            else if restore { let h = (short.wrapping_mul(2654435761) >> (32 - bits)) as usize; t.slots.copy(&kept.slots, h..h + 1) }
            if !t.recent.is_empty() { let h = (if self.level < 10 { short } else { short & 0xffffff }.wrapping_mul(2654435761) >> (32 - t.recent_bits)) as usize; t.recent[h] = if restore { kept.recent[h] } else { p as u32 } }
        }
    }
    // Enters [from, to), after which nothing is known.
    pub(crate) fn index(&mut self, src: &[u8], from: usize, to: usize) {
        self.forget(); if to > from + 8 { self.visit(src, from, to - 8, false) }
        if self.nodes > 0 { let mut parse = std::mem::take(&mut self.parse); for at in (from..to).step_by(SEGMENT) { collect_trees(self, &mut parse, src, at, to.min(at + SEGMENT), to, &mut 0) } self.parse = parse }
    }
    // Tables that know the dictionary's last n bytes, which are the first in history. Most frames are short, so they put right what the one before
    // changed; else all comes from the copy.
    pub(crate) fn prime(&mut self, src: &[u8], d: &Dictionary, n: usize) {
        let key = (d.id(), n, self.level, self.entropy, [self.window_bits, self.far_bits, self.hash_bits]);
        if self.primed != Some(key) {
            self.index(src, n.saturating_sub(self.window as usize), n); if self.far_bits > 0 { self.find_copies(Source { all: src, end: n }, 0, n, None) }
            // Of the trees, only what the dictionary has.
            let (t, k) = (&mut self.tables, &mut self.kept); let (far, links) = (std::mem::take(&mut t.far), std::mem::take(&mut t.links)); k.clone_from(t); k.links.extend(&links[..links.len().min(2 * n)]); (t.far, t.links) = (far, links); self.primed = Some(key); return
        }
        let t = &self.tables; if self.used < (size_of_val(&t.rows[..]) + 4 * (t.slots.len() + t.recent.len())) / 64 { self.visit(src, n.saturating_sub(32), n + self.used, true) }
        else { let (t, k) = (&mut self.tables, &self.kept); t.rows.copy_from_slice(&k.rows); t.slots.copy(&k.slots, 0..k.slots.len()); t.recent.copy_from_slice(&k.recent) }
        let links = &self.kept.links; self.tables.links[..links.len()].copy_from_slice(links);
    }
    /// Lowers all positions, by a multiple of what the trees remember. Those that end up nowhere are out of reach. Rows count on instead.
    pub(crate) fn lower(&mut self, by: u32) {
        let Tables { slots, recent, links, far, .. } = &mut self.tables; let node = |p: &mut u32| *p = if *p < by || *p == NO_NODE { NO_NODE } else { *p - by }; self.moved = self.moved.wrapping_add(by);
        if self.nodes > 0 { slots.change().iter_mut().chain(links).for_each(node) } else { for p in slots.change() { *p = p.saturating_sub(by) } } for p in recent { *p = p.saturating_sub(by) }
        // What is a dictionary's keeps its slot.
        for f in far { f.at = if f.at == u32::MAX { u32::MAX } else if f.at >= by { f.at - by } else if f.at < self.known { 0 } else { u32::MAX } }
        if self.known > 0 { self.known = self.known.saturating_sub(by).max(1) } self.primed = None;
    }

    // Long matches from further back than most tables remember become copy blocks. Both sides are found by what they contain: one position in 64
    // is sampled, by its first eight bytes, and known by the hash of 32. Enters [begin, stop), and lists what to copy unless it is a dictionary's.
    pub(crate) fn find_copies(&mut self, source: Source, begin: usize, stop: usize, mut to: Option<&mut Vec<Copied>>) {
        let Source { all: src, end } = source; let (table, shift) = (&mut self.tables.far[..], 64 - self.far_bits); let (mut found, mut from, mut anchor) = (Vec::with_capacity(SAMPLED / 32), begin, begin);
        while from < stop && from + 136 <= end {
            let n = (stop - from).min(SAMPLED).min((end - from - 72) & !63); found.clear(); sample(&src[from..], n, &mut found);
            for (at, hash) in &mut found { *at += from; let h = (0..4).fold(0, |h, i| { let h = (h ^ load64(src, *at + 8 * i)).wrapping_mul(P1); h ^ h >> 32 }); *hash = h.wrapping_mul(P1); prefetch(table, (*hash >> shift) as usize) }
            for &(p, hash) in &found {
                let slot = &mut table[(hash >> shift) as usize]; let (old, tag) = (*slot, hash as u32); if old.at >= self.known { *slot = Far { at: p as u32, tag } }
                let Some(to) = &mut to else { continue }; let (q, offset) = (old.at as usize, (p as u32).wrapping_sub(old.at)); if old.tag != tag || q >= p || offset >> NEAREST_COPY == 0 || offset > self.reach || p < anchor { continue }
                let back = src[anchor..p].iter().rev().zip(src[..q].iter().rev()).take_while(|(x, y)| x == y).count(); let length = back + prefix(src, p, q, stop - p) as usize; if length < if self.entropy { 256 } else { 128 } { continue }
                to.push(Copied { start: p - back, length, offset }); anchor = p - back + length;
            }
            from += n;
        }
    }
}
tiers!(fn sample(p: &[u8], n: usize, at: &mut Vec<(usize, u64)>) {
    for i in (0..n).step_by(32) {
        let p: &[u8; 39] = p[i..].first_chunk().unwrap(); let mut flags = [0u32; 8];  // Each of the four alignments has its byte.
        for o in 0..4 { let (x, y): (&[u8; 32], &[u8; 32]) = (p[o..].first_chunk().unwrap(), p[o + 4..].first_chunk().unwrap()); for k in 0..8 { flags[k] |= u32::from(load32(x, 4 * k).wrapping_mul(2654435761).wrapping_add(load32(y, 4 * k).wrapping_mul(3266489917)) >> 26 == 1) << (8 * o) } }
        for (k, w) in flags.as_chunks::<2>().0.iter().enumerate() { let mut w = u64::from(w[0]) | u64::from(w[1]) << 32; while w != 0 { at.push((i + 8 * k + w.trailing_zeros() as usize / 8, 0)); w &= w - 1 } }
    }
    while at.last().is_some_and(|x| x.0 >= n) { at.pop(); }
});
