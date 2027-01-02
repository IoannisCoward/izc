//! What the encoder knows to be in bounds: positions of an input, tables of such positions, a block's streams, and searches through trees. Each
//! type is made by a function that checks, and every operation leaves it as sound as it was, so that nothing has to be checked again. Nobody else
//! can make one. With `fast`, this is all of the encoder's unsafe code; without, and in tests, the same accesses are checked.
#![cfg_attr(feature = "fast", allow(unsafe_code))]
use crate::{hash::P1, wide::{prefetch, prefix32}};
use std::{marker::PhantomData, ops::Range};
#[cfg(kani)]
mod proofs;
pub(crate) mod rows;
pub(crate) mod sink;
pub(crate) mod trees;

// An element of a slice, N bytes read from one, and N bytes written to one. SAFETY: callers have proofs, in the files of that name.
#[inline(always)]
fn known<T>(s: &[T], i: usize) -> &T { debug_assert!(i < s.len()); #[cfg(feature = "fast")] { unsafe { s.get_unchecked(i) } } #[cfg(not(feature = "fast"))] { &s[i] } }
#[inline(always)]
fn known_mut<T>(s: &mut [T], i: usize) -> &mut T { debug_assert!(i < s.len()); #[cfg(feature = "fast")] { unsafe { s.get_unchecked_mut(i) } } #[cfg(not(feature = "fast"))] { &mut s[i] } }
#[inline(always)]
fn bytes<const N: usize>(s: &[u8], i: usize) -> [u8; N] { debug_assert!(i <= s.len() && s.len() - i >= N); #[cfg(feature = "fast")] { unsafe { s.as_ptr().add(i).cast::<[u8; N]>().read() } } #[cfg(not(feature = "fast"))] { *s[i..].first_chunk().unwrap() } }
#[inline(always)]
fn put<const N: usize>(s: &mut [u8], i: usize, x: [u8; N]) { debug_assert!(i <= s.len() && s.len() - i >= N); #[cfg(feature = "fast")] unsafe { s.as_mut_ptr().add(i).cast::<[u8; N]>().write(x) } #[cfg(not(feature = "fast"))] { *s[i..].first_chunk_mut().unwrap() = x } }
// What has to hold or there is a panic, so the proofs are about what comes after.
macro_rules! must { ($x:expr) => { { #[cfg(kani)] kani::assume($x); #[cfg(not(kani))] assert!($x) } } }
use must;

fn load64(s: &[u8], at: usize) -> u64 { u64::from_le_bytes(bytes(s, at)) }
// Four bytes at the sum, modulo the word. What stays the same in a loop goes first: the loop then needs only one address for it and the input.
#[inline(always)]
fn load32(s: &[u8], by: usize, at: u32) -> u32 {
    let i = by.wrapping_add(at as usize); debug_assert!(i <= s.len() && s.len() - i >= 4);
    #[cfg(feature = "fast")] let x = unsafe { s.as_ptr().wrapping_add(by).wrapping_add(at as usize).cast::<[u8; 4]>().read() }; #[cfg(not(feature = "fast"))] let x = *s[i..].first_chunk().unwrap(); u32::from_le_bytes(x)
}
#[inline(never)]
fn prefix_from(src: &[u8], a: usize, b: usize, mut i: usize, n: usize) -> u32 {
    must!(n <= src.len() && a <= src.len() - n && b <= src.len() - n && i <= n);
    // Constant steps: where to go on must not depend on what was found, or no compare starts before the last has ended.
    #[cfg_attr(kani, kani::loop_invariant(i <= n))]
    while i + 32 <= n { let k = prefix32(&bytes(src, a + i), &bytes(src, b + i)); if k < 32 { return (i + k as usize) as u32 } i += 32 }
    #[cfg_attr(kani, kani::loop_invariant(i <= n))]
    while i + 8 <= n { let x = load64(src, a + i) ^ load64(src, b + i); if x != 0 { return (i + x.trailing_zeros() as usize / 8) as u32 } i += 8 }
    #[cfg_attr(kani, kani::loop_invariant(i <= n))]
    while i < n { if known(src, a + i) != known(src, b + i) { return i as u32 } i += 1 } i as u32
}
// These two want 8 and 32 bytes at a and b, or n if that is less.
#[inline(always)]
fn prefix_at(src: &[u8], a: usize, b: usize, n: usize) -> u32 {
    if n < 8 { return prefix_from(src, a, b, 0, n) } let x = load64(src, a) ^ load64(src, b); if x != 0 { x.trailing_zeros() / 8 } else { prefix_from(src, a, b, 8, n) }
}
#[inline(always)]
fn extension_at(src: &[u8], a: usize, b: usize, n: usize) -> u32 {
    if n < 32 { return prefix_at(src, a, b, n) } let x = prefix32(&bytes(src, a), &bytes(src, b)); if x < 32 { x } else { prefix_from(src, a, b, 32, n) }
}
/// How many of the n bytes at a and b are equal.
#[inline(always)]
pub(crate) fn prefix(src: &[u8], a: usize, b: usize, n: usize) -> u32 { must!(n <= src.len() && a <= src.len() - n && b <= src.len() - n); prefix_at(src, a, b, n) }
/// The same for lengths that vary from call to call: only 32 equal bytes or a nearby end cost a branch.
#[inline(always)]
pub(crate) fn extension(src: &[u8], a: usize, b: usize, n: usize) -> u32 { must!(n <= src.len() && a <= src.len() - n && b <= src.len() - n); extension_at(src, a, b, n) }

// Positions start again once they pass 2^31, but a block may begin right before. Adding to one of these never overflows.
const FURTHEST: u32 = 3 << 30;

// A lifetime that is equal to no other stands for one input, and ties to it all that was made for it: a seal is lent out once and for good, and
// as a tie still has its loan when it is dropped, no two can share a lifetime. Only the macros make them, so none is forgotten early.
type Brand<'id> = PhantomData<fn(&'id ()) -> &'id ()>;
pub(crate) struct Seal<'id>(Brand<'id>);
impl Seal<'_> { pub fn new() -> Self { Seal(PhantomData) } }
pub(crate) struct Tie<'a, 'id, const AFTER: usize>(View<'a, 'id, AFTER>, #[allow(dead_code)] &'id mut Seal<'id>);
impl<const AFTER: usize> Drop for Tie<'_, '_, AFTER> { #[inline(always)] fn drop(&mut self) {} }
impl<'a, 'id, const AFTER: usize> Tie<'a, 'id, AFTER> {
    #[inline(always)] pub fn new(s: &'id mut Seal<'id>, src: &'a [u8], last: usize) -> Self { const { assert!(AFTER >= 16) } must!(last <= FURTHEST as usize && src.len() >= AFTER && last <= src.len() - AFTER); Tie(View { src, last: At(last as u32, PhantomData) }, s) }
    #[inline(always)] pub fn view(&self) -> View<'a, 'id, AFTER> { self.0 }
}
/// Binds a view of an input whose positions up to `last` have so many bytes behind them.
macro_rules! view { ($v:ident: $after:literal = $src:expr, $last:expr) => { let mut seal = $crate::known::Seal::new(); let tie = $crate::known::Tie::<$after>::new(&mut seal, $src, $last); let $v = tie.view(); } }
pub(crate) use view;

/// A position of a view's input with as many bytes behind it, usually no later than the last.
#[derive(Clone, Copy)]
pub(crate) struct At<'id>(u32, Brand<'id>);
impl<'id> At<'id> {
    #[inline(always)] pub fn get(self) -> u32 { self.0 }
    #[inline(always)] pub fn ahead(self, step: u32, limit: Self) -> Option<Self> { let p = self.0 + (step & 0xffff); if p <= limit.0 { Some(At(p, PhantomData)) } else { None } }
}
/// A position that only moves ahead, and a repeat that reaches back from the one after it.
#[derive(Clone, Copy)]
pub(crate) struct Walk<'id> { pos: At<'id>, back: u32 }
/// A search at a position for offsets from `least` on, over as many as `span`. Who matches more than what is there has the four bytes `end` at `tail`.
pub(crate) struct Here<'id> { at: At<'id>, least: u32, span: u32, tail: u32, end: u32 }
#[derive(Clone, Copy)]
pub(crate) struct View<'a, 'id, const AFTER: usize> { src: &'a [u8], last: At<'id> }
impl<'id, const AFTER: usize> View<'_, 'id, AFTER> {
    #[inline(always)] fn end(&self) -> u32 { (self.src.len() - AFTER).min(FURTHEST as usize) as u32 }
    #[inline(always)] pub fn last(&self) -> At<'id> { self.last }
    #[inline(always)] pub fn at(&self, p: u32) -> Option<At<'id>> { if p <= self.last.0 { Some(At(p, PhantomData)) } else { None } }
    #[inline(always)] pub fn up_to(&self, p: u32) -> At<'id> { At(p.min(self.last.0), PhantomData) }
    #[inline(always)] pub fn before(&self, p: At<'id>, offset: u32) -> Option<At<'id>> { if offset <= p.0 { Some(At(p.0 - offset, PhantomData)) } else { None } }
    /// The positions at these offsets before p, or p itself for those out of the window.
    #[inline(always)] pub fn sources(&self, p: At<'id>, offsets: &[u32; 16], window: u32) -> [At<'id>; 16] { let span = window.min(p.0); std::array::from_fn(|k| At(p.0 - if offsets[k] <= span { offsets[k] } else { 0 }, PhantomData)) }

    #[inline(always)] pub fn load32(&self, p: At<'id>) -> u32 { load32(self.src, 0, p.0) }
    #[inline(always)] pub fn load64(&self, p: At<'id>) -> u64 { load64(self.src, p.0 as usize) }
    /// The last four of the first `length` bytes at p and two more.
    #[inline(always)] pub fn tail(&self, p: At<'id>, length: u32) -> u32 { const { assert!(AFTER >= 42) } load32(self.src, length.clamp(2, 40) as usize - 2, p.0) }
    /// Of the literals right before p, 16 from the kth on, or what is behind them.
    #[inline(always)] fn before16(&self, p: At<'id>, count: u32, k: u32) -> [u8; 16] { bytes(self.src, (p.0 - count + k) as usize) }
    /// How many bytes are equal at p and q: of 32, up to n, and up to position n for lengths that vary from call to call.
    #[inline(always)] pub fn prefix32(&self, p: At<'id>, q: At<'id>) -> u32 { const { assert!(AFTER >= 32) } prefix32(&bytes(self.src, p.0 as usize), &bytes(self.src, q.0 as usize)) }
    #[inline(always)] pub fn prefix(&self, p: At<'id>, q: At<'id>, n: u32) -> u32 { prefix_at(self.src, p.0 as usize, q.0 as usize, n as usize) }
    #[inline(always)] pub fn extension(&self, p: At<'id>, q: At<'id>, n: usize) -> u32 { const { assert!(AFTER >= 32) } extension_at(self.src, p.0 as usize, q.0 as usize, n.wrapping_sub(p.0 as usize)) }

    #[inline(always)] pub fn walk(&self, pos: At<'id>, repeat: u32) -> Walk<'id> { must!(repeat.wrapping_sub(1) < pos.0); Walk { pos, back: repeat - 1 } }
    /// Four bytes one repeat before the next position.
    #[inline(always)] pub fn repeated(&self, w: &Walk<'id>) -> u32 { load32(self.src, (w.back as usize).wrapping_neg(), w.pos.0) }

    /// Prepares a search at p for matches of more than `beat` bytes, of up to `limit`.
    #[inline(always)] pub fn here(&self, p: At<'id>, least: u32, window: u32, beat: u32, limit: u32) -> Here<'id> { must!(least <= window && least <= p.0); let mut h = Here { at: p, least, span: window.min(p.0) - least, tail: 0, end: 0 }; self.beat(&mut h, beat, limit); h }
    #[inline(always)] pub fn beat(&self, h: &mut Here<'id>, beat: u32, limit: u32) { let tail = beat.min(limit.wrapping_sub(1)).wrapping_sub(3); must!(tail as usize <= self.src.len() - 4 - h.at.0 as usize); h.tail = tail; h.end = load32(self.src, tail as usize, h.at.0) }
    /// Where a match at this offset starts, if it is in reach and its last four bytes, of the first that would do, are equal: most are not.
    #[inline(always)] pub fn rival(&self, h: &Here<'id>, offset: u32) -> Option<At<'id>> { if offset.wrapping_sub(h.least) > h.span { return None } let q = h.at.0 - offset; if load32(self.src, h.tail as usize, q) == h.end { Some(At(q, PhantomData)) } else { None } }
}
impl<'id> Walk<'id> {
    #[inline(always)] pub fn pos(&self) -> At<'id> { self.pos }
    #[inline(always)] pub fn ahead(&self, step: u32, limit: At<'id>) -> Option<Self> { Some(Walk { pos: self.pos.ahead(step, limit)?, back: self.back }) }
}

fn most(slots: &[u32]) -> u32 {
    let (mut i, mut x) = (0, 0);
    #[cfg_attr(kani, kani::loop_invariant(i <= slots.len() && proofs::covers(slots, i, x)))]
    while i < slots.len() { x = x.max(slots[i]); i += 1 } x
}
/// What a table keeps from one call to the next: positions of which none is beyond `most`, so that only what others wrote has to be looked through.
#[derive(Clone, Default)]
pub(crate) struct Slots { all: Vec<u32>, most: u32 }
impl std::ops::Deref for Slots { type Target = [u32]; fn deref(&self) -> &[u32] { &self.all } }
impl Slots {
    pub fn size(&mut self, n: usize) { self.all.resize(n, 0) }
    pub fn fill(&mut self, x: u32) { self.all.fill(x); self.most = x }
    pub fn copy(&mut self, from: &Self, at: Range<usize>) { self.all[at.clone()].copy_from_slice(&from.all[at]); self.most = self.most.max(from.most) }
    pub fn change(&mut self) -> &mut [u32] { self.most = u32::MAX; &mut self.all }
}
/// Which slot of its own table, and no other.
#[derive(Clone, Copy)]
pub(crate) struct Slot<'own>(usize, Brand<'own>);
/// Slots are as many as `shift` leaves of a hash. Each holds the latest positions whose first bytes hash to it, the newest first: none but of one
/// input.
pub(crate) struct Table<'t, 'id, 'own, const WAYS: usize> { slots: &'t mut [[u32; WAYS]], shift: u32, brand: Brand<'id>, #[allow(dead_code)] own: &'own mut Seal<'own> }
impl<const WAYS: usize> Drop for Table<'_, '_, '_, WAYS> { #[inline(always)] fn drop(&mut self) {} }
impl<'t, 'id, 'own, const WAYS: usize> Table<'t, 'id, 'own, WAYS> {
    #[inline(always)]
    pub fn new<const AFTER: usize>(own: &'own mut Seal<'own>, v: &View<'_, 'id, AFTER>, slots: &'t mut Slots) -> Self {
        let (bits, end) = ((slots.len() / WAYS).trailing_zeros(), v.end()); must!(bits > 0 && bits < 32 && slots.len() == WAYS << bits && (slots.most <= end || most(slots) <= end));
        slots.most = end; Table { slots: slots.all.as_chunks_mut().0, shift: 64 - bits, brand: PhantomData, own }
    }
    #[inline(always)] pub fn slot(&self, key: u64) -> Slot<'own> { Slot((key.wrapping_mul(P1) >> self.shift) as usize, PhantomData) }
    #[inline(always)] pub fn get(&self, i: Slot<'own>) -> [At<'id>; WAYS] { known(self.slots, i.0).map(|p| At(p, PhantomData)) }
    #[inline(always)] pub fn set(&mut self, i: Slot<'own>, x: [At<'id>; WAYS]) { *known_mut(self.slots, i.0) = x.map(At::get) }
    #[inline(always)] pub fn push(&mut self, i: Slot<'own>, old: [At<'id>; WAYS], p: At<'id>) { let mut new = [p; WAYS]; new[1..].copy_from_slice(&old[..WAYS - 1]); self.set(i, new) }
    #[inline(always)] pub fn prefetch(&self, i: Slot<'own>) { prefetch(self.slots, i.0) }
}
/// Binds a table for positions of a view.
macro_rules! table { ($t:ident: $ways:ident = $v:expr, $slots:expr) => { let mut seal = $crate::known::Seal::new(); let mut $t = $crate::known::Table::<$ways>::new(&mut seal, &$v, $slots); } }
pub(crate) use table;
