#![no_main]
use compare::{Known, play::*};

thread_local! { static START: (Source, Vec<Known>) = { let s = Source::new(); let known = dictionaries(&mut Random::new(1), &s); (s, known) } }

// The input chooses calls and what they are given, and both libraries have to agree on everything that comes of them.
libfuzzer_sys::fuzz_target!(|p: &[u8]| START.with(|(s, known)| { let (mut r, mut both) = (Random::given(p), Both::default()); while r.more() { both.turn(&mut r, s, known) } }));
