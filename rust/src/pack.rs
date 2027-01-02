//! Huffman coding: which codes are worth having, and the lanes they go to.
use crate::huffman::{BITS, LANES, reverse};
use crate::wide::{piece_mut, tiers};

pub(crate) fn put_varint(out: &mut Vec<u8>, mut x: u64) { while x > 127 { out.push(x as u8 | 128); x >>= 7 } out.push(x as u8) }
pub(crate) fn cost(lengths: &[u8; 256], count: &[u64; 256]) -> u64 { lengths.iter().zip(count).map(|(&l, &n)| n * u64::from(l)).sum() }

// Huffman's algorithm fixes how many codes have each length; where some are longer than `bits`, pairs of them make room for each other below
// the longest code that is short enough. Weights ascend; inner nodes are counted by depth.
pub(crate) struct Tree { weight: [u64; 257], inner: [u32; 65], n: usize, symbol: [u8; 256] }
impl Tree {
    /// Of two symbols or more.
    pub fn new(count: &[u64; 256]) -> Self {
        let (mut leaf, mut node, mut n, mut all) = ([0; 257], [0; 257], 0, 0);
        for (s, &c) in count.iter().enumerate() { leaf[n] = c << 8 | s as u64; n += usize::from(c != 0); all |= c }
        // Radix sort: comparing random counts would mispredict half the time.
        let mut shift = 8;
        while all != 0 {
            let mut start = [0; 257]; for x in &leaf[..n] { start[(x >> shift) as usize % 256 + 1] += 1 }
            for b in 1..256 { start[b] += start[b - 1] }
            for &x in &leaf[..n] { let to = &mut start[(x >> shift) as usize % 256]; node[*to] = x; *to += 1 }
            leaf[..n].copy_from_slice(&node[..n]); all >>= 8; shift += 8;
        }
        let mut t = Tree { weight: leaf, inner: [0; 65], n, symbol: [0; 256] };
        for i in 0..n { t.symbol[i] = t.weight[i] as u8; t.weight[i] >>= 8; node[i] = u64::MAX }
        // Join the two lightest of the remaining leaves and nodes, both of which come in order of weight.
        t.weight[n] = u64::MAX - 1; let (mut l, mut r, mut parent, mut depth) = (0, 0, [0u8; 512], [0u8; 256]);
        for i in 0..n - 1 {
            let mut sum = 0; for _ in 0..2 { let (x, y) = (t.weight[l], node[r]); let first = x <= y; sum += if first { x } else { y }; parent[r] = i as u8; l += usize::from(first); r += usize::from(!first) }
            node[i] = sum;
        }
        t.inner[0] = 1; for i in (0..n - 2).rev() { depth[i] = depth[parent[i] as usize] + 1; t.inner[depth[i] as usize] += 1 }
        t
    }
    pub fn lengths(&self, bits: u32) -> [u8; 256] {
        let mut count = [0u32; 65]; for d in 1..65 { count[d.min(bits as usize)] += 2 * self.inner[d - 1] - self.inner[d] }
        let mut excess = (1..=bits).map(|b| count[b as usize] << (bits - b)).sum::<u32>() as i32 - (1 << bits);
        // Lengthen the code that costs least per slot it frees until all fit, then give what is left over to those that gain most.
        while excess != 0 {
            let over = excess > 0; let size = excess.unsigned_abs(); let (mut best, mut from, mut end) = (if over { 1e300 } else { -1. }, 0, 0);
            for b in (1..=bits).rev() {
                let (begin, moved) = (end, 1 << (bits - b) >> u32::from(over)); end += count[b as usize] as usize; if end == begin || moved == 0 || (!over && moved > size) { continue }
                let value = self.weight[if over { begin } else { end - 1 }] as f64 / f64::from(moved.min(size)); if if over { value < best } else { value > best } { best = value; from = b }
            }
            count[from as usize] -= 1; count[if over { from + 1 } else { from - 1 } as usize] += 1; excess += if over { -(1 << (bits - from) >> 1) } else { 1 << (bits - from) };
        }
        let mut lengths = [0; 256]; let mut symbols = self.symbol[..self.n].iter(); for b in (1..=bits).rev() { for &s in symbols.by_ref().take(count[b as usize] as usize) { lengths[s as usize] = b as u8 } }
        lengths
    }
}

pub(crate) fn nibbles(lengths: &[u8; 256]) -> Vec<u8> {
    let (mut all, mut s) = (Vec::with_capacity(257), 0);
    while s < 256 {
        let l = lengths[s]; let run = lengths[s..].iter().take_while(|&&x| x == l).count();
        if l == 0 && run >= 19 { let x = run - 19; all.extend([13, x as u8 & 15, (x >> 4) as u8]); s += run; continue }
        if l == 0 && run >= 3 { all.extend([12, run as u8 - 3]); s += run; continue }
        all.push(l); s += 1; if run >= 5 { let run = (run - 1).min(19); all.extend([14, run as u8 - 4]); s += run }
    }
    all
}

/// How a unit is coded: with none `used`, raw. `bytes` includes the table, not the unit's head.
pub(crate) struct Code { pub lengths: [u8; 256], pub only: u8, pub used: u32, pub bytes: u32 }
impl Code {
    pub const RAW: Self = Code { lengths: [0; 256], only: 0, used: 0, bytes: 0 };
    pub fn plan(count: &[u32; 256]) -> Self {
        let mut c = Self::RAW; for (s, &n) in count.iter().enumerate() { if n != 0 { c.used += 1; c.only = s as u8 } }
        if c.used < 2 { c.bytes = c.used; return c }
        let wide = count.map(u64::from); let tree = Tree::new(&wide); c.lengths = tree.lengths(BITS); let mut bits = cost(&c.lengths, &wide);
        // A nine-bit table decodes a sixth symbol per refill; accept it within one percent.
        if tree.inner[9] != 0 { let nine = tree.lengths(9); let other = cost(&nine, &wide); if other * 100 <= bits * 101 { c.lengths = nine; bits = other } }
        c.bytes = (bits / 8) as u32 + nibbles(&c.lengths).len().div_ceil(2) as u32 + 1; c
    }
}

// Codes of a length ascend with their symbols, and those of each length follow the ones before. Lengths are below.
pub(crate) fn codes(lengths: &[u8; 256]) -> [u32; 256] {
    let mut next = [0u32; BITS as usize + 2]; for &l in lengths { next[l as usize + 1] += 1 } next[1] = 0; let mut first = 0; for x in &mut next[1..=BITS as usize] { first = (first + *x) << 1; *x = first }
    lengths.map(|l| if l == 0 { 0 } else { let x = &mut next[l as usize]; *x += 1; reverse(*x - 1, l.into()) << 8 | u32::from(l) })
}

/// A block's lanes: where each ends, `room` bytes apart, and up to seven bits that are not there yet.
#[derive(Default)]
pub(crate) struct Writer { data: Vec<u8>, room: usize, to: [usize; LANES], bits: [u64; LANES], held: [u32; LANES] }
impl Writer {
    pub fn open(&mut self, room: usize) { self.data.resize(LANES * room, 0); self.room = room; self.to = std::array::from_fn(|k| k * room); self.bits = [0; LANES]; self.held = [0; LANES] }
    pub fn fits(&self, n: u32) -> bool { self.to.iter().enumerate().map(|(k, to)| to - k * self.room).max().unwrap() + n as usize / LANES * BITS as usize / 8 + 16 <= self.room }
    /// Appends `src` as a unit, whose table may be the stream's last one so far, and its codes `ready`. What is not in the lanes goes to `out`.
    pub fn unit(&mut self, out: &mut Vec<u8>, src: &[u8], c: &Code, ready: Option<&[u32; 256]>, again: bool, last: bool) {
        let n = src.len(); let count = if last { 0 } else { (n as u64) << 2 };
        if c.used == 0 || n < c.bytes as usize { put_varint(out, count); out.extend_from_slice(src); return }
        if c.used == 1 { put_varint(out, count | 1); out.push(c.only); return }
        put_varint(out, count | if again { 3 } else { 2 }); if !again { out.extend(nibbles(&c.lengths).chunks(2).map(|x| x[0] | x.get(1).unwrap_or(&0) << 4)) }
        let made; let code = if let Some(x) = ready { x } else { made = codes(&c.lengths); &made };
        for k in 0..LANES { let (bits, held, to) = write(code, &src[k.min(n)..], (self.bits[k], self.held[k]), &mut self.data, self.to[k]); (self.bits[k], self.held[k], self.to[k]) = (bits, held, to) }
    }
    /// Completes the lanes and appends them behind their sizes.
    pub fn close(&mut self, out: &mut Vec<u8>) {
        for k in 0..LANES { if self.held[k] > 0 { self.data[self.to[k]] = self.bits[k] as u8; self.to[k] += 1 } }
        let size: [usize; LANES] = std::array::from_fn(|k| self.to[k] - k * self.room); let (least, most) = (size.into_iter().min().unwrap(), size.into_iter().max().unwrap()); let bits = usize::BITS - (most - least).leading_zeros();
        put_varint(out, (least as u64) << 5 | u64::from(bits)); let (mut held, mut n) = (0, 0);
        for x in size { held |= ((x - least) as u64) << n; n += bits; while n >= 8 { out.push(held as u8); held >>= 8; n -= 8 } }
        if n > 0 { out.push(held as u8) }
        for (k, n) in size.into_iter().enumerate() { out.extend_from_slice(&self.data[k * self.room..][..n]) }
    }
}
// Every twelfth byte. Five codes occupy at most 55 bits; at most seven bits remain from the previous store.
tiers!(fn write(code: &[u32; 256], src: &[u8], state: (u64, u32), data: &mut [u8], at: usize) -> (u64, u32, usize) {
    let ((mut bits, mut held), mut to) = (state, at);
    let mut put = |some: &[u8]| {
        // Shifts ignore what a code adds above its length.
        for x in some.iter().step_by(LANES) { let c = code[*x as usize]; bits |= u64::from(c >> 8).wrapping_shl(held); held = held.wrapping_add(c) } held &= 255;
        *piece_mut(data, to).unwrap() = bits.to_le_bytes(); to += (held >> 3) as usize; bits >>= held & !7; held &= 7;
    };
    let (groups, rest) = src.as_chunks::<{ 5 * LANES }>(); for x in groups { put(x) } for x in rest.chunks(LANES) { put(&x[..1]) }
    (bits, held, to)
});
