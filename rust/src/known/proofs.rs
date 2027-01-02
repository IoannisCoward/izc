// Proofs of the encoder's unchecked accesses, by Kani: each operation, from any state that its type allows, stays in bounds and leaves one. What a
// constructor checks is such a state, so loops of any length need no proof. `must` ends the program if it is not so, and a proof goes on from there.
use super::*;
use kani::{any, any_where, assume};

/// So many of anything, up to 2^40 bytes.
pub fn some<T>(n: usize) -> &'static mut [T] {
    let size = size_of::<T>(); assume(n <= (1 << 40) / size); let all = std::alloc::Layout::from_size_align(if n == 0 { 1 } else { n * size }, align_of::<T>()).unwrap();
    unsafe { std::slice::from_raw_parts_mut(std::alloc::alloc(all).cast(), n) }
}
// Stand for what is proven of them, or for any outcome at all.
pub fn equal16_(_: &[u8; 16], _: &[u8; 16]) -> u32 { any() }
pub fn prefix_from_(src: &[u8], a: usize, b: usize, i: usize, n: usize) -> u32 { must!(inside(src, a, b, n) && i <= n); any_where(|&x: &u32| x as usize <= n) }
pub fn inside(src: &[u8], a: usize, b: usize, n: usize) -> bool { n <= src.len() && a <= src.len() - n && b <= src.len() - n }
pub fn prefetch_(_: *const u8) {}
macro_rules! proof { ($(#[$a:meta])* fn $name:ident() $body:block) => { $crate::known::proofs::proof! { 18, $(#[$a])* fn $name() $body } }; ($turns:literal, $(#[$a:meta])* fn $name:ident() $body:block) => { #[kani::proof] #[kani::unwind($turns)] #[kani::solver(cadical)] #[kani::stub(crate::wide::equal16, crate::known::proofs::equal16_)] #[kani::stub(crate::wide::prefetch_at, crate::known::proofs::prefetch_)] $(#[$a])* fn $name() $body } }
pub(crate) use proof;

fn sound<const AFTER: usize>(v: &View<'_, '_, AFTER>) -> bool { v.src.len() >= AFTER && v.last.0 <= v.end() }
pub fn view<const AFTER: usize>() -> View<'static, 'static, AFTER> { let v = View { src: some(any()), last: At(any(), PhantomData) }; assume(sound(&v)); v }
pub fn at<const AFTER: usize>(v: &View<'static, 'static, AFTER>) -> At<'static> { At(any_where(|&p| p <= v.end()), PhantomData) }

proof! { fn ties() { let mut s = Seal::new(); let t = Tie::<16>::new(&mut s, some(any()), any()); assert!(sound(&t.view())); let mut s = Seal::new(); let t = Tie::<48>::new(&mut s, some(any()), any()); assert!(sound(&t.view())) } }
proof! { fn positions() {
    let v = view::<16>(); let (p, q) = (at(&v), at(&v)); let good = |x: At| x.0 <= v.end(); assert!(good(v.last()) && good(v.up_to(any())));
    if let Some(x) = v.at(any()) { assert!(good(x)) } if let Some(x) = v.before(p, any()) { assert!(good(x)) } if let Some(x) = p.ahead(any(), q) { assert!(good(x)) } for x in v.sources(p, &any(), any()) { assert!(good(x)) }
} }
proof! { #[kani::stub(prefix_from, prefix_from_)] fn loads() {
    let v = view::<16>(); let (p, q) = (at(&v), at(&v)); v.load32(p); v.load64(p); v.prefix(p, q, any()); let (count, k): (u32, u32) = (any(), any()); assume(count <= p.0 && (k == 0 || k < count)); v.before16(p, count, k);
} }
proof! { #[kani::stub(prefix_from, prefix_from_)] fn longer_loads() { let v = view::<48>(); let (p, q) = (at(&v), at(&v)); v.tail(p, any()); v.prefix32(p, q); v.extension(p, q, any()); } }
proof! { fn rest() { let n = any(); assert!(prefix_from(some(any()), any(), any(), any(), n) as usize <= n) } }
proof! { #[kani::stub(prefix_from, prefix_from_)] fn prefixes() { let (s, n) = (some(any()), any()); if any() { assert!(prefix(s, any(), any(), n) as usize <= n) } else { assert!(extension(s, any(), any(), n) as usize <= n) } } }
proof! { fn walks() {
    let v = view::<16>(); assert!({ let w = v.walk(at(&v), any()); w.back < w.pos.0 });
    let w = Walk { pos: at(&v), back: any() }; assume(w.back < w.pos.0); v.repeated(&w); if let Some(x) = w.ahead(any(), at(&v)) { assert!(x.back < x.pos.0 && x.pos.0 <= v.end()) }
} }
proof! { fn rivals() {
    let v = view::<16>(); let good = |h: &Here| h.at.0 <= v.end() && h.least as u64 + h.span as u64 <= h.at.0 as u64 && h.at.0 as usize + h.tail as usize + 4 <= v.src.len(); assert!(good(&v.here(at(&v), any(), any(), any(), any())));
    let mut h = Here { at: at(&v), least: any(), span: any(), tail: any(), end: any() }; assume(good(&h)); if let Some(q) = v.rival(&h, any()) { assert!(q.0 <= v.end()) } v.beat(&mut h, any(), any()); assert!(good(&h));
} }

// Any one slot stands for all.
static mut PLACE: usize = 0;
fn place() -> usize { unsafe { PLACE } }
pub fn covers(slots: &[u32], i: usize, x: u32) -> bool { place() >= i || slots[place()] <= x }
proof! { fn greatest() { let s = some(any()); unsafe { PLACE = any_where(|&j| j < s.len()) } let x = most(s); assert!(s[place()] <= x) } }
fn most_(s: &[u32]) -> u32 { any_where(|&x| s[place()] <= x) }
fn slots<const WAYS: usize>() -> (&'static mut [u32], u32) { let bits = any_where(|b| (1..32u32).contains(b)); (some(WAYS << bits), 64 - bits) }
fn made<const WAYS: usize>() { let (v, s) = (view::<16>(), slots::<WAYS>().0); unsafe { PLACE = any_where(|&j| j < s.len()) } let (x, mut own) = (s[place()], Seal::new()); let mut s = std::mem::ManuallyDrop::new(Slots { all: unsafe { Vec::from_raw_parts(s.as_mut_ptr(), s.len(), s.len()) }, most: any_where(|&m| x <= m) });
    { let t = Table::<WAYS>::new(&mut own, &v, &mut s); assert!(x <= v.end() && t.slot(any()).0 < t.slots.len()) } assert!(s.most == v.end()) }
fn used<const WAYS: usize>() {
    let (v, (s, shift), mut own) = (view::<16>(), slots::<WAYS>(), Seal::new()); let within = |x: &[u32; WAYS]| x.iter().all(|&p| p <= v.end()); let mut t = Table::<WAYS> { slots: s.as_chunks_mut().0, shift, brand: PhantomData, own: &mut own };
    let i = t.slot(any()); assert!(i.0 < t.slots.len()); t.prefetch(i); if any() { assume(within(&t.slots[i.0])); assert!(within(&t.get(i).map(At::get))) } else { let x = std::array::from_fn(|_| at(&v)); if any() { t.push(i, x, at(&v)) } else { t.set(i, x) } assert!(within(&t.slots[i.0])) }
}
proof! { #[kani::stub(most, most_)] fn makes_tables() { made::<1>(); } }
proof! { #[kani::stub(most, most_)] fn makes_tables_of_two() { made::<2>(); } }
proof! { #[kani::stub(most, most_)] fn makes_tables_of_four() { made::<4>(); } }
proof! { fn uses_tables() { used::<1>() } }
proof! { fn uses_tables_of_two() { used::<2>() } }
proof! { fn uses_tables_of_four() { used::<4>() } }
