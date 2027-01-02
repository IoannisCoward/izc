//! What a block's commands are written to. Its streams always have room for all commands and literals that may still come, so writing one asks for
//! none: `sound` says what that means, and that each operation here keeps it is what the proofs are about.
use crate::{NEAR, REP1, bias, least, near_bytes};
use super::{At, View, known_mut, must, put};
#[cfg(kani)]
mod proofs;

pub(crate) const REP0: u8 = 0;
pub(crate) const FAR: u8 = 3;
pub(crate) const LITERALS: u32 = 7;
pub(crate) const MATCH: u32 = 31;
const LINK: u32 = 16;
pub(crate) const SLACK: usize = 64;
// A block ends once it has 2048 commands more than one for every four bytes, and no sequence takes another 2048.
const STEP: u32 = 2048;
// The longest sequence that is written at once.
const LONGEST: u32 = 96;
// The first offset too far for the near class.
pub(crate) const fn nearer(small: bool) -> u32 { least(small) + (1 << (8 * near_bytes(small))) }

// Where the streams end.
#[derive(Clone, Copy)] #[cfg_attr(kani, derive(kani::Arbitrary))]
struct Cursor { tokens: [usize; 4], classes: usize, nears: usize, fars: usize, literals: usize, subtracted: usize, commands: u32, most: u32, room: u32, longest: u32, held: u32, repeat: [u32; 2], entropy: bool, extended: bool, small: bool }
/// Matchers hold it by value: a cursor whose address escapes leaves its registers.
pub(crate) struct Sink { s: Vec<u8>, base: Cursor, c: Cursor }
pub(crate) struct Streams<'s> { pub classes: &'s [u8], pub tokens: [&'s [u8]; 4], pub nears: &'s [u8], pub fars: &'s [u8], pub plain: &'s [u8], pub differences: &'s [u8], pub commands: usize }
impl Sink {
    /// For blocks of up to n bytes, in the memory of another.
    pub fn new(old: Option<Self>, n: u32, entropy: bool, extended: bool, small: bool) -> Self {
        let (most, kinds) = (n / 4 + 2048, if entropy { 4 } else { 1 }); let (n, m) = (n as usize, (most + STEP) as usize + SLACK);
        let (c, l) = (kinds * m, (kinds + 6) * m); let subtracted = if entropy { n + SLACK } else { 0 }; let mut s = old.map_or(Vec::new(), |x| x.s); if s.len() < l + subtracted + n + SLACK { s = vec![0; l + subtracted + n + SLACK] }  // Memory that is new is zero already.
        let base = Cursor { tokens: std::array::from_fn(|k| if k < kinds { k * m } else { 0 }), classes: c, nears: c + m, fars: c + 3 * m, literals: l, subtracted, commands: 0, most, room: n as u32, longest: LONGEST, held: 0, repeat: [least(small); 2], entropy, extended, small };
        let x = Sink { s, base, c: base }; must!(x.sound()); x
    }
    fn sound(&self) -> bool {
        let n = self.s.len(); [self.base, self.c].iter().all(|c| {
            if c.most > 1 << 20 { return false } let most = (c.most + STEP) as usize; let Some(left) = most.checked_sub(c.commands as usize) else { return false }; let has = |at: usize, room: usize| at <= n && room <= n - at;
            c.longest <= LONGEST && c.tokens.iter().all(|&x| has(x, left)) && has(c.classes, most / 4 + 1) && has(c.nears, 2 * left + 4) && has(c.fars, 3 * left + 4)
                && c.literals <= n && c.subtracted <= n && has(c.literals + c.subtracted, c.room as usize + 16)
        })
    }
    // One at a time: as they were stored singly, loading both at once would stall.
    #[inline(always)] pub fn repeat(&self, k: usize) -> u32 { self.c.repeat[k] }
    #[inline(always)] pub fn room(&self) -> u32 { self.c.room }
    #[inline(always)] pub fn full(&self) -> bool { self.c.commands > self.c.most }
    /// How many bytes the block stands for.
    pub fn bytes(&self) -> usize { (self.base.room - self.c.room) as usize }
    /// Until the first literals have something before them to differ from, nothing is written at once.
    pub fn at_once(&mut self, yes: bool) { self.c.longest = if yes { LONGEST } else { 0 } }

    // Takes one of the commands that there is room for.
    #[inline(always)]
    fn command(&mut self, count: u32, length: u32, kind: u8) {
        let c = &mut self.c; c.held = (c.held & 0xff) >> 2 | u32::from(kind) << 6; *known_mut(&mut self.s, c.classes + (c.commands >> 2) as usize) = c.held as u8; c.commands += 1;
        let to = &mut c.tokens[if c.entropy { kind as usize & 3 } else { 0 }]; *known_mut(&mut self.s, *to) = (count << 5 | length) as u8; *to += 1;
    }
    // A command without a match takes some of a run too long for a token with one.
    #[inline(always)]
    fn link(&mut self, run: u32) -> u32 { let n = if self.c.entropy && run >= LINK { LINK } else { run.min(if self.c.extended { 15 } else { LITERALS }) }; self.command(n & 7, 0, REP0); run - n }
    #[inline(always)]
    fn copy(&mut self, count: u32, length: u32, offset: u32, small: bool) {
        let c = &mut self.c; let same = offset == c.repeat[0]; let carries = !same & (offset != c.repeat[1]); let close = offset < nearer(small); let code = bias(small).wrapping_sub(offset).to_le_bytes();
        put(&mut self.s, c.nears, code); put(&mut self.s, c.fars, code); c.nears += near_bytes(small) * usize::from(carries & close); c.fars += (near_bytes(small) + 1) * usize::from(carries & !close);
        c.repeat = [offset, if same { c.repeat[1] } else { c.repeat[0] }]; self.command(count, length, if carries { if close { NEAR } else { FAR } } else if same { REP0 } else { REP1 });
    }
    // Entropy blocks choose at their end between literals and their differences from the last command's source.
    #[inline(always)]
    fn literals<'id, const AFTER: usize>(&mut self, v: &View<'_, 'id, AFTER>, to: At<'id>, count: u32) {
        let c = &mut self.c; let back = c.repeat[0].max(16); if c.entropy { must!(back <= to.get() - count) } let mut k = 0;
        loop {
            let mut x = v.before16(to, count, k); put(&mut self.s, c.literals + k as usize, x);
            if c.entropy { let y = v.before16(to, count + back, k); for j in 0..16 { x[j] = x[j].wrapping_sub(y[j]) } put(&mut self.s, c.literals + c.subtracted + k as usize, x) }
            k += 16; if k >= count { break }
        }
        c.literals += count as usize;
    }
    /// Writes the literals before `to` and a match there, unless that is for `split` to do.
    #[inline(always)]
    pub fn sequence<'id, const AFTER: usize>(&mut self, v: &View<'_, 'id, AFTER>, to: At<'id>, mut count: u32, length: u32, offset: u32, small: bool) -> bool {
        let c = &mut self.c; let total = u64::from(count) + u64::from(length.wrapping_sub(1)) + 1; if total > u64::from(c.room) || total > u64::from(c.longest) || c.commands > c.most { return false } must!(count <= to.get());  // No length is too long as well.
        c.room -= total as u32; self.literals(v, to, count); while count > LITERALS { count = self.link(count) }
        // The remainder comes first: its cost hardly depends on where it is, and the links that follow are then all alike.
        let links = (length - 1) / MATCH; self.copy(count, length - links * MATCH, offset, small); for _ in 0..links { self.command(0, MATCH, REP0) } true
    }

    fn take(&mut self, n: u32) { let c = &mut self.c; must!(n <= c.room); c.room -= n; c.literals += n as usize }
    /// Adds n literals, either of a command or those that end a block and stay as they are.
    pub fn append(&mut self, src: &[u8], from: usize, n: u32, command: bool) {
        self.take(n); let c = &self.c; let (back, n) = (c.repeat[0].max(16) as usize, n as usize); let (at, whole) = (c.literals - n, n.next_multiple_of(16));
        if command && from >= back && src.len() - from >= whole {
            let (x, y) = (src[from..][..whole].as_chunks::<16>().0, src[from - back..][..whole].as_chunks::<16>().0); for (to, x) in self.s[at..][..whole].as_chunks_mut().0.iter_mut().zip(x) { *to = *x }
            if c.entropy { for ((to, x), y) in self.s[at + c.subtracted..][..whole].as_chunks_mut::<16>().0.iter_mut().zip(x).zip(y) { *to = std::array::from_fn(|j| x[j].wrapping_sub(y[j])) } } return
        }
        self.s[at..][..n].copy_from_slice(&src[from..][..n]); if c.entropy { self.s[at + c.subtracted..][..n].copy_from_slice(&src[from..][..n]) }
        if command && c.entropy { for p in from.max(back)..from + n { self.s[at + c.subtracted + p - from] = src[p].wrapping_sub(src[p - back]) } }
    }
    /// The commands for literals that are there, and for as much of a match as the block has room for.
    pub fn long(&mut self, mut count: u32, length: u32, offset: u32) -> u32 {
        let sure = |k: &Self| must!(k.c.commands < k.c.most + STEP); while count > LITERALS { sure(self); count = self.link(count) }
        let mut left = length; while left > 0 && self.c.room > 0 { sure(self); let part = ((left - 1) % MATCH + 1).min(self.c.room); self.c.room -= part; self.copy(count, part, offset, self.c.small); count = 0; left -= part } length - left
    }

    pub fn streams(&mut self) -> Streams<'_> {
        let (c, b) = (self.c, self.base); let (n, part) = (c.commands as usize, c.commands & 3); if part > 0 { self.s[c.classes + n / 4] = ((c.held & 0xff) >> (2 * (4 - part))) as u8 } let s = &self.s[..];
        Streams { classes: &s[b.classes..][..n.div_ceil(4)], tokens: std::array::from_fn(|k| &s[b.tokens[k]..c.tokens[k]]), nears: &s[b.nears..c.nears], fars: &s[b.fars..c.fars], plain: &s[b.literals..c.literals], differences: &s[b.literals + b.subtracted..c.literals + b.subtracted], commands: n }
    }
    /// Starts the next block. If this one's commands never happened, neither did their repeats.
    pub fn clear(&mut self, kept: bool) { if kept { self.base.repeat = self.c.repeat } self.c = self.base }
}
