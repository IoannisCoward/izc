use super::*;
use crate::known::proofs::{proof, some};
use kani::{any, any_where, assume};

fn row() -> Row { Row { position: any(), tag: any(), newest: any_where(|&n| n < 12) } }
proof! { fn rows() { let bits: u32 = any_where(|b| (1..32).contains(b)); let mut r = Rows::new(some(1 << bits)); r.prefetch(any(), any()); assert!(r.index(any(), any()) < 1 << bits); r.row(any(), any()); } }
proof! { fn stores() { let mut r = row(); r.store(Place { tag: any(), next: any() }, any(), any()); assert!(r.newest < 12) } }
proof! { fn finds() { assert!(row().find(Place { tag: any(), next: any() }, any(), &mut any()) <= 12) } }
proof! { fn offsets_of_four_bits() { let m: u64 = any(); assume(m & !0x111111111111 == 0); assert!(row().offsets::<4>(m, any(), &mut any()) <= 12) } }
