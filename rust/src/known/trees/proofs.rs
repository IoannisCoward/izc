use super::*;
use crate::known::proofs::{proof, some};
use kani::{any, any_where, assume};

// Every operation is about one search, and there is nothing else that it changes.
fn forest(i: usize) -> Forest<'static> {
    let (bits, mask) = (any_where(|b| (1..32u32).contains(b)), any_where(|m| m % 2 == 1)); let walks = some::<Walk>(WALKS).first_chunk_mut().unwrap();
    let t = Forest { src: some(any()), heads: some(1usize << bits), links: some(mask as usize + 1), mask, bits, reach: any(), least: any(), nodes: any(), next: any(), to: any(), end: any(), walks }; assume(t.sound() && t.safe(i)); t
}
// Each of them on its own: a constant keeps the arrays apart.
fn each(f: impl Fn(usize)) { for i in 0..WALKS { if any() { return f(i) } } }
impl<'a> Forest<'a> { fn older_(&mut self, i: usize, _: u32) { let w = &mut self.walks[i & (WALKS - 1)]; let by = any_where(|&k| k <= w.left); w.left -= by; w.count += any_where::<u32, _>(|&k| k <= by); w.best = any() } }
fn prefix_(_: &[u8], _: usize, _: usize, _: usize) -> u32 { any() }
proof! { fn launches() { each(|i| { let mut t = forest(i); t.launch(i, any()); assert!(t.sound() && t.safe(i)) }) } }
proof! { #[kani::stub(crate::known::prefix_from, crate::known::proofs::prefix_from_)] #[kani::stub(Forest::older, Forest::older_)] fn steps() { each(|i| { let mut t = forest(i); t.step(i); assert!(t.sound() && t.safe(i)) }) } }
// Of any number of these, the stand-in above is the sum.
proof! { #[kani::stub(crate::known::prefix, prefix_)] fn turns() { each(|i| {
    let mut t = forest(i); let (left, count) = (t.walks[i].left, t.walks[i].count); let on = t.past(i, any()).is_some(); let w = &t.walks[i]; let by = left - w.left; assert!(w.count >= count && w.count - count <= by && by <= u32::from(on) && t.sound() && t.safe(i))
}) } }
