use super::*;
use crate::known::proofs::{at, proof, some, view};
use kani::{any, assume};

fn sink() -> Sink { let s = some(any()); let x = Sink { s: unsafe { Vec::from_raw_parts(s.as_mut_ptr(), s.len(), s.len()) }, base: any(), c: any() }; assume(x.sound()); x }
// Memory is not given back, for the sake of time.
fn sound(x: Sink) { assert!(x.sound()); std::mem::forget(x) }
fn sure(x: &Sink) { assume(x.c.commands < x.c.most + STEP) }
proof! { fn commands() { let mut x = sink(); sure(&x); x.command(any(), any(), any()); sound(x) } }
proof! { fn links() { let mut x = sink(); sure(&x); let run = any(); assume(run > LITERALS); let left = x.link(run); assert!(left < run && run - left >= LITERALS); sound(x) } }
proof! { fn copies() { let mut x = sink(); sure(&x); x.copy(any(), any(), any(), any()); sound(x) } }
proof! { fn literals() { let (mut x, v) = (sink(), view::<16>()); let (to, count) = (at(&v), any()); assume(count <= LONGEST && count <= to.get() && count <= x.c.room); x.c.room -= count; x.literals(&v, to, count); sound(x) } }
proof! { fn takes() { let mut x = sink(); x.take(any()); sound(x) } }
proof! { fn between() { let mut x = sink(); if any() { x.at_once(any()) } else { x.clear(any()) } sound(x) } }

// A sequence, with what is proven of its parts in their place: each asks for what its proof does.
fn command_(x: &mut Sink, _: u32, _: u32, _: u8) { assert!(x.c.commands < x.c.most + STEP); x.c.commands += 1 }
fn link_(x: &mut Sink, run: u32) -> u32 { command_(x, 0, 0, 0); run - kani::any_where(|&n: &u32| n >= LITERALS && n <= run) }
fn copy_(x: &mut Sink, _: u32, _: u32, _: u32, _: bool) { command_(x, 0, 0, 0) }
fn literals_<'id, const AFTER: usize>(_: &mut Sink, _: &View<'_, 'id, AFTER>, to: At<'id>, count: u32) { assert!(count <= LONGEST && count <= to.get()) }
proof! { #[kani::stub(Sink::command, command_)] #[kani::stub(Sink::link, link_)] #[kani::stub(Sink::copy, copy_)] #[kani::stub(Sink::literals, literals_)] fn sequences() {
    let (mut x, v) = (sink(), view::<16>()); let (count, length, before) = (any::<u32>(), any::<u32>(), x.c.room); if x.sequence(&v, at(&v), count, length, any(), any()) { assert!(length > 0 && x.c.room as u64 + count as u64 + length as u64 == before as u64) } else { assert!(x.c.room == before) } std::mem::forget(x)
} }
