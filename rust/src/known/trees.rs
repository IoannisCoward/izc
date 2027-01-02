//! Binary trees of suffixes, one per four-byte hash, newest at the root. A node's second child leads to greater suffixes. Positions with different
//! hashes walk disjoint trees, so many walks proceed together in any order and hide each other's cache misses; one whose tree is busy waits. They
//! span fewer positions than DRIFT, so none reads a node another is rewriting.
use super::{FURTHEST, bytes, extension_at, known, known_mut, must, prefix};
use crate::wide::prefetch;
use std::hint::select_unpredictable;
#[cfg(kani)]
mod proofs;

const DRIFT: u32 = 4096;
pub(crate) const NO_NODE: u32 = u32::MAX;
const BUSY: u32 = u32::MAX - 1;
pub(crate) const LONGEST: u32 = 255;
pub(crate) const WALKS: usize = 8;
const FOUND: usize = 40;
#[derive(Clone, Copy, Default)]
pub(crate) struct Found { pub length: u32, pub offset: u32 }
// Where the next lesser and greater nodes are to be linked, and how many bytes these have in common with the position at least.
#[derive(Clone, Copy)]
pub(crate) struct Walk { cursor: [u32; 2], known: [u32; 2], pos: u32, span: u32, hash: u32, node: u32, left: u32, limit: u32, best: u32, count: u32, found: [Found; FOUND] }
pub(crate) const NO_WALKS: [Walk; WALKS] = [Walk { cursor: [0; 2], known: [0; 2], pos: 0, span: 0, hash: 0, node: 0, left: 0, limit: 0, best: 0, count: 0, found: [Found { length: 0, offset: 0 }; FOUND] }; WALKS];
/// Trees for positions of an input up to `end`, of which those from `next` to `to` are still to be entered.
pub(crate) struct Forest<'a> { src: &'a [u8], heads: &'a mut [u32], links: &'a mut [u32], mask: u32, bits: u32, reach: u32, least: u32, nodes: u32, next: u32, to: u32, end: u32, walks: &'a mut [Walk; WALKS] }
impl<'a> Forest<'a> {
    pub fn new(src: &'a [u8], walks: &'a mut [Walk; WALKS], heads: &'a mut [u32], links: &'a mut [u32], window: u32, least: u32, nodes: u32, (next, to, end): (usize, usize, usize)) -> Self {
        let (mask, bits) = ((links.len() as u32).wrapping_sub(1), heads.len().trailing_zeros());
        let t = Forest { src, heads, links, mask, bits, reach: window.min(window.max(0xffff) - DRIFT), least, nodes, next: next as u32, to: to.min(end.saturating_sub(3)) as u32, end: end as u32, walks }; must!(t.sound() && (0..WALKS).all(|i| t.safe(i))); t
    }
    fn sound(&self) -> bool {
        self.end as usize <= self.src.len() && self.end <= FURTHEST && (self.to == 0 || self.end >= 3 && self.to <= self.end - 3) && self.nodes as usize <= FOUND && (1..32).contains(&self.bits) && self.heads.len() == 1 << self.bits && self.mask % 2 == 1 && self.links.len() == self.mask as usize + 1
    }
    fn safe(&self, i: usize) -> bool {
        let (n, w) = (self.src.len(), &self.walks[i]); w.cursor.iter().all(|&c| c <= self.mask) && w.known.iter().all(|&k| k <= w.limit) && w.pos as usize <= n && w.limit as usize <= n - w.pos as usize && w.span <= w.pos && w.hash >> self.bits == 0 && w.count <= FOUND as u32 && w.left <= FOUND as u32 - w.count
    }
    #[inline(always)] fn hash(&self, p: u32) -> u32 { u32::from_le_bytes(bytes(self.src, p as usize)).wrapping_mul(2654435761) >> (32 - self.bits) }
    #[inline(always)] fn child(&self, node: u32) -> u32 { node.wrapping_mul(2) & self.mask }
    #[inline(always)] fn link(&mut self, at: u32, node: u32) { *known_mut(self.links, at as usize) = node }
    #[inline(always)] fn visit(&self, node: u32) { prefetch(self.src, node as usize); prefetch(self.links, self.child(node) as usize) }
    /// Begins another search, from `skip` on, if there is one that need not wait.
    #[inline(always)]
    pub fn launch(&mut self, i: usize, skip: u32) -> bool {
        if self.next < skip { self.next = skip.min(self.to) } let pos = self.next; if pos >= self.to { return false }
        let (hash, c) = (self.hash(pos), self.child(pos)); let node = std::mem::replace(known_mut(self.heads, hash as usize), BUSY); if node == BUSY { return false }
        let w = &mut self.walks[i & (WALKS - 1)]; w.cursor = [c | 1, c]; w.known = [0; 2]; w.count = 0; w.pos = pos; w.span = pos.min(self.reach); w.hash = hash; w.node = node; w.best = 3; w.left = self.nodes; w.limit = (self.end - pos).min(LONGEST);
        self.visit(node); self.next += 1; if self.next + 12 < self.to { prefetch(self.heads, self.hash(self.next + 12) as usize) } true
    }
    /// Goes down by a node, or ends a search: its position is the root now.
    #[inline(always)]
    pub fn step(&mut self, i: usize) -> bool {
        let w = &mut self.walks[i & (WALKS - 1)]; let (node, offset) = (w.node, w.pos.wrapping_sub(w.node)); let (mut less, mut equal) = (NO_NODE, false);
        if (w.left != 0) & (offset.wrapping_sub(1) < w.span) {
            w.left -= 1; let (here, there) = (w.pos as usize, node as usize); let sure = w.known[0].min(w.known[1]); let length = sure + extension_at(self.src, here + sure as usize, there + sure as usize, (w.limit - sure) as usize);
            let better = (length > w.best) & (offset >= self.least); *known_mut(&mut w.found, w.count as usize) = Found { length, offset }; w.count += u32::from(better); w.best = select_unpredictable(better, length, w.best);
            if length < w.limit {
                // Indexing by the comparison keeps its outcome, a coin toss, out of the branch predictor.
                let greater = usize::from(known(self.src, there + length as usize) < known(self.src, here + length as usize)); let c = node.wrapping_mul(2) & self.mask | greater as u32; let at = std::mem::replace(&mut w.cursor[greater], c); w.known[greater] = length;
                *known_mut(self.links, at as usize) = node; let node = *known(self.links, c as usize); w.node = node; self.visit(node); return true
            }
            // Equal up to the limit: keep the older node below this one, and look past it only for a legal distance.
            // Near the end of the input so far, though, their order is not known yet: there the older ones go.
            less = if w.limit < LONGEST { NO_NODE } else { node }; equal = true;
        }
        let &mut Walk { cursor: [a, b], hash, pos, .. } = w; self.link(a, less); self.link(b, NO_NODE); *known_mut(self.heads, hash as usize) = pos; if equal { self.older(i, node) } false
    }
    #[inline(never)]
    fn older(&mut self, i: usize, mut node: u32) { while let Some(next) = self.past(i, node) { node = next } }
    // One further down, if it is as equal as can be and there is none yet at a legal distance. Those that are nearer do not count: there are at
    // most 31, and in a run of one byte they come first.
    #[inline(always)]
    fn past(&mut self, i: usize, node: u32) -> Option<u32> {
        let w = &mut self.walks[i & (WALKS - 1)]; if w.best >= w.limit || w.left == 0 { return None }
        let q = self.links[(node.wrapping_mul(2) & self.mask | 1) as usize]; if q >= node || q >= w.pos || w.pos - q > self.reach || prefix(self.src, w.pos as usize, q as usize, w.limit as usize) != w.limit { return None }
        if w.pos - q >= self.least { w.best = w.limit; w.found[w.count as usize] = Found { length: w.limit, offset: w.pos - q }; w.count += 1; w.left -= 1 } Some(q)
    }
    /// The position of a search that has ended, successively longer matches, nearest first, and how many they are.
    #[inline(always)] pub fn found(&self, i: usize) -> (usize, &[Found; FOUND], usize) { let w = &self.walks[i & (WALKS - 1)]; (w.pos as usize, &w.found, w.count as usize) }
    /// Another search takes the place of one that has ended.
    #[inline(always)] pub fn replace(&mut self, i: usize, by: usize) { self.walks[i & (WALKS - 1)] = self.walks[by & (WALKS - 1)] }
}
