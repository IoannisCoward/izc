//! The loop over commands, for each tier of processors. It checks next to nothing: what it relies on is what `Streams` can only be made with.
use crate::{BLOCK, CODES, Error, LONG, NEAR, REP1, SHORT, SUBTRACTED, UNPACKED, bias, near_bytes, wide::{piece, piece_mut, tiers}};

// Bytes behind every stream that may be read, and that groups may write behind their output.
pub(crate) const SLACK: usize = 64;

/// A byte for four commands, and how many there are of each class.
pub(crate) struct Classes<'a> { bytes: &'a [u8], commands: usize, pub count: [usize; 4] }
impl<'a> Classes<'a> {
    pub fn new(bytes: &'a [u8], commands: usize) -> Result<Self, Error> {
        assert!(commands <= BLOCK && bytes.len() == commands.div_ceil(4)); if commands % 4 > 0 && bytes[commands / 4] >> (2 * (commands % 4)) != 0 { return Err(Error::Corrupt) }
        let [a, b, c] = count_classes(bytes); Ok(Classes { bytes, commands, count: [commands - a - b - c, a, b, c] })
    }
}
/// Lengths and literal counts, in tokens or a byte each, and their sums.
pub(crate) struct Fields<'a> { bytes: &'a [u8], commands: usize, layout: u32, pub literals: usize, pub matched: usize }
impl<'a> Fields<'a> {
    pub fn packed(bytes: &'a [u8], layout: u32) -> Self { assert!(bytes.len() <= BLOCK && layout < UNPACKED); let (literals, matched) = sum(bytes, if layout == LONG { 8 } else { 0 }); Fields { bytes, commands: bytes.len(), layout, literals, matched } }
    pub fn unpacked(tokens: &[u8], to: &'a mut [u8], layout: u32) -> Self { let to = &mut to[..2 * tokens.len()]; assert!(tokens.len() <= BLOCK && layout >= UNPACKED); let (literals, matched) = unpack(tokens, to.as_chunks_mut().0); Fields { bytes: to, commands: tokens.len(), layout, literals, matched } }
}
/// All that a block's commands read, with SLACK behind it.
pub(crate) struct Streams<'a> { classes: Classes<'a>, fields: Fields<'a>, small: bool, nears: &'a [u8], fars: &'a [u8], literals: &'a [u8] }
impl<'a> Streams<'a> {
    pub fn new(small: bool, classes: Classes<'a>, fields: Fields<'a>, nears: &'a [u8], fars: &'a [u8], literals: &'a [u8]) -> Self {
        let s = Streams { classes, fields, small, nears, fars, literals }; assert!(s.whole()); s
    }
    // The unsafe loop counts on these two, and its proof starts from them.
    fn whole(&self) -> bool { let near = near_bytes(self.small); self.classes.commands == self.fields.commands && self.nears.len() >= self.classes.count[2] * near + SLACK && self.fars.len() >= self.classes.count[3] * (near + 1) + SLACK && self.literals.len() >= self.fields.literals + SLACK }
    fn fits(&self, room: usize, state: &State) -> bool { state.out <= room && self.fields.literals + self.fields.matched <= room - state.out && state.repeats[0].max(state.repeats[1]).max(state.window) <= CODES }
    /// Writes to `out` from `state.out` on. False if an offset is from before it.
    pub fn execute(&self, out: &mut [u8], state: &mut State) -> bool { assert!(self.fits(out.len(), state)); self.classes.commands == 0 || run(self, out, state) }
}
macro_rules! layouts { ($s:ident, $out:ident, $state:ident, $f:path) => { { use $f as f; match ($s.fields.layout, $s.small) {
    (SHORT, false) => f::<SHORT, false>($s, $out, $state), (LONG, false) => f::<LONG, false>($s, $out, $state), (UNPACKED, false) => f::<UNPACKED, false>($s, $out, $state), (_, false) => f::<SUBTRACTED, false>($s, $out, $state),
    (SHORT, _) => f::<SHORT, true>($s, $out, $state), (LONG, _) => f::<LONG, true>($s, $out, $state), (UNPACKED, _) => f::<UNPACKED, true>($s, $out, $state), _ => f::<SUBTRACTED, true>($s, $out, $state),
} } } }
tiers!(fn run(s: &Streams, out: &mut [u8], state: &mut State) -> bool { 3 => layouts!(s, out, state, x86::v4), 2 => layouts!(s, out, state, x86::v3), 1 => layouts!(s, out, state, x86::v2), _ => layouts!(s, out, state, portable) });
/// The repeats, by their codes, a mask for codes, as no offset can exceed the window, and how much output there is.
#[derive(Clone, Copy)]
pub(crate) struct State { pub repeats: [u32; 2], pub window: u32, pub out: usize }
impl State { pub fn new(window: u32, out: usize) -> Self { State { repeats: [CODES; 2], window: !((1 << window.min(24)) - 1) & CODES, out } } }

// Four pairs of a length and a literal count, 16 bits each.
#[inline(always)]
fn spread(tokens: [u8; 4]) -> u64 { let f = u64::from(u32::from_le_bytes(tokens)); let f = (f | f << 16) & 0xffff0000ffff; let f = (f | f << 8) & 0xff00ff00ff00ff; f & 0x1f001f001f001f | f << 3 & 0x700070007000700 }
// Eight literals more for long tokens without a match.
#[inline(always)]
fn extend(f: u64) -> u64 { f | (!((f & 0x1f001f001f001f) + 0x1f001f001f001f) & 0x20002000200020) << 6 }
#[inline(always)]
fn split<const LAYOUT: u32>(x: [u8; 8]) -> u64 { if LAYOUT >= UNPACKED { return u64::from_le_bytes(x) } let f = spread(*x.first_chunk().unwrap()); if LAYOUT == LONG { extend(f) } else { f } }
// The bytes of a group's fields, zeros behind the last.
#[inline(always)]
fn group(bytes: &[u8], at: usize) -> [u8; 8] { let s = &bytes[at..]; s.first_chunk().copied().unwrap_or_else(|| s.iter().rev().fold(0, |x, &b| x << 8 | u64::from(b)).to_le_bytes()) }

// A command byte by byte, near either end of the output. Literals may be added to what lies before them as far as the last match's offset.
#[cold] #[inline(never)]
fn exact(out: &mut [u8], mut at: usize, literals: &[u8], length: usize, offset: usize, back: Option<usize>) -> bool {
    for &x in literals { out[at] = match back { Some(back) if back <= at => x.wrapping_add(out[at - back]), _ => x }; at += 1 }
    if length > 0 && offset > at { return false } for _ in 0..length { out[at] = out[at - offset]; at += 1 }
    true
}

#[derive(Clone, Copy)]
struct Portable { repeats: [u32; 2], window: u32 }
impl Portable {
    #[inline(always)]
    fn step<const SMALL: bool>(&mut self, class: u8, nears: &[u8; 8], fars: &[u8; 16]) -> ([u32; 4], u64) {
        let (mut n, mut f, [mut a, mut b]) = (0, 0, self.repeats); let step = near_bytes(SMALL); let high = CODES << (8 * step) & CODES;
        let mut codes = [0; 4];
        for (i, code) in codes.iter_mut().enumerate() {
            let kind = class >> (2 * i) & 3; let word = |s: &[u8], at: usize| u32::from_le_bytes(s[at..at + 4].try_into().unwrap());
            if kind == REP1 { std::mem::swap(&mut a, &mut b) }
            else if kind == NEAR { b = a; a = u32::from(nears[n]) | if SMALL { 0 } else { u32::from(nears[n + 1]) << 8 } | high; n += step }
            else if kind != 0 { b = a; a = if SMALL { word(fars, f) & 0xffff | 0xff0000 } else { word(fars, f) & CODES }; f += step + 1 }
            *code = a | self.window;
        }
        self.repeats = [a, b]; (codes, n as u64 | (f as u64) << 32)
    }
}
/// Where a group starts in the output and the literals, the near and the far bytes of the one after it, and the code before it.
#[derive(Clone, Copy)]
struct Place { group: usize, at: usize, literals: usize, near: usize, far: usize, previous: u32 }
impl Place {
    fn start(state: &State) -> Self { Place { group: 0, at: state.out, literals: 0, near: 0, far: 0, previous: state.repeats[0] | state.window } }
    fn read(&mut self, bytes: u64) { self.near += bytes as u32 as usize; self.far += (bytes >> 32) as usize }
}
const fn size(layout: u32) -> usize { if layout >= UNPACKED { 8 } else { 4 } }
/// A group with everything checked: by 16 literals and 32 bytes of a match, unless these are not all there.
#[inline(never)]
fn careful<const LAYOUT: u32, const SMALL: bool>(s: &Streams, out: &mut [u8], codes: [u32; 4], p: &mut Place) -> bool {
    let bias = bias(SMALL); let mut f = split::<LAYOUT>(group(s.fields.bytes, size(LAYOUT) * p.group));
    for &code in &codes[..(s.classes.commands - 4 * p.group).min(4)] {
        let (count, length, offset, back) = ((f >> 8) as usize & 255, f as usize & 255, (bias - code) as usize, (bias - p.previous).max(16) as usize); let to = p.at + count;
        let done = 'wide: {
            let mut x: [u8; 16] = *piece(s.literals, p.literals).unwrap(); if LAYOUT == SUBTRACTED { let Some(y) = piece::<16>(out, p.at.wrapping_sub(back)) else { break 'wide false }; for k in 0..16 { x[k] = x[k].wrapping_add(y[k]) } }
            if SMALL && offset < 32 { break 'wide false } let Some(to16) = piece_mut(out, p.at) else { break 'wide false }; *to16 = x;
            let Some(&y) = piece::<32>(out, to.wrapping_sub(offset)) else { break 'wide false }; let Some(to32) = piece_mut(out, to) else { break 'wide false }; *to32 = y; true
        };
        if !done && !exact(out, p.at, &s.literals[p.literals..][..count], length, offset, (LAYOUT == SUBTRACTED).then_some(back)) { return false }
        p.at = to + length; p.literals += count; p.previous = code; f >>= 16;
    }
    p.group += 1; true
}
fn portable<const LAYOUT: u32, const SMALL: bool>(s: &Streams, out: &mut [u8], state: &mut State) -> bool {
    let mut r = Portable { repeats: state.repeats, window: state.window }; let mut p = Place::start(state);
    for &class in s.classes.bytes {
        let (codes, read) = r.step::<SMALL>(class, piece(s.nears, p.near).unwrap(), piece(s.fars, p.far).unwrap()); p.read(read);
        if !careful::<LAYOUT, SMALL>(s, out, codes, &mut p) { return false }
    }
    state.repeats = r.repeats; state.out = p.at; true
}

/// The loop, around what tiers do differently. A resolver turns classes, near and far codes into four codes and keeps the repeats; `fields`
/// splits four tokens; `repeat` makes 32 bytes repeat after a code's offset. Offsets are resolved a group ahead, as their latency would otherwise show.
#[cfg(all(target_arch = "x86_64", feature = "fast"))]
macro_rules! kernel {
    ($(#[$attribute:meta])* $name:ident, $run:ident, $walk:ident, $resolver:ident, $fields:expr, $repeat:expr) => {
        /// What moves from group to group. What is always true of it is what `is_at` in proofs.rs says.
        struct $walk<const LAYOUT: u32, const SMALL: bool> { to: *mut u8, fields: *const u8, classes: *const u8, from: *const u8, near: *const u8, far: *const u8, previous: u32, r: $resolver, codes: __m128i, least: __m128i }
        impl<const LAYOUT: u32, const SMALL: bool> $walk<LAYOUT, SMALL> {
            // Codes from here on are of offsets that the output has at a place.
            $(#[$attribute])* #[inline]
            fn least(at: usize) -> __m128i { let bias = bias(SMALL) as usize; _mm_set1_epi32((bias - at.min(bias)) as i32) }
            $(#[$attribute])* #[inline]
            fn new(s: &Streams, low: *mut u8, p: &Place, r: $resolver, codes: __m128i) -> Self {
                $walk { to: low.wrapping_add(p.at), fields: s.fields.bytes[size(LAYOUT) * p.group..].as_ptr(), classes: s.classes.bytes[p.group + 1..].as_ptr(), from: s.literals[p.literals..].as_ptr(), near: s.nears[p.near..].as_ptr(), far: s.fars[p.far..].as_ptr(), previous: p.previous, r, codes, least: Self::least(p.at) }
            }
            /// # Safety
            /// It is of these streams and this output.
            #[inline(always)] #[allow(unsafe_code, unsafe_op_in_unsafe_fn)]
            unsafe fn place(&self, s: &Streams, low: *const u8) -> Place {
                Place { group: self.classes.offset_from_unsigned(s.classes.bytes.as_ptr()) - 1, at: self.to.cast_const().offset_from_unsigned(low), literals: self.from.offset_from_unsigned(s.literals.as_ptr()), near: self.near.offset_from_unsigned(s.nears.as_ptr()), far: self.far.offset_from_unsigned(s.fars.as_ptr()), previous: self.previous }
            }
            /// Four commands, and the codes of the next four. False if an offset is from before the output.
            /// # Safety
            /// There is another group behind this one, and 32 bytes of output, which starts at `low`.
            $(#[$attribute])* #[inline] #[allow(unsafe_code, unsafe_op_in_unsafe_fn)]
            unsafe fn group(&mut self, low: *const u8) -> bool {
                if self.r.less(self.codes, self.least) { self.least = Self::least(self.to.cast_const().offset_from_unsigned(low)); if self.r.less(self.codes, self.least) { return false } }
                let bias = bias(SMALL) as usize; let f = if LAYOUT >= UNPACKED { u64::from_le_bytes(self.fields.cast::<[u8; 8]>().read()) } else { let f = $fields(self.fields.cast::<[u8; 4]>().read()); if LAYOUT == LONG { extend(f) } else { f } }; self.fields = self.fields.add(size(LAYOUT));
                let (mut to, mut from, codes) = (self.to, self.from, self.codes);
                let read; (self.codes, read) = self.r.step::<SMALL>(*self.classes, &*self.near.cast(), &*self.far.cast()); self.classes = self.classes.add(1); self.near = self.near.add(read as u32 as usize); self.far = self.far.add((read >> 32) as usize);
                macro_rules! one { ($i:literal) => {
                    let x = f >> (16 * $i); let (count, length) = ((x >> 8) as u8 as usize, x as u8 as usize); let code = self.r.lane::<$i>(codes);
                    if LAYOUT == SHORT { to.cast::<[u8; 8]>().write(from.cast::<[u8; 8]>().read()) }
                    else {
                        let mut x = from.cast::<[u8; 16]>().read();
                        if LAYOUT == SUBTRACTED { let back = bias - self.previous as usize; let y = to.sub(if SMALL { back.max(16) } else { back }).cast::<[u8; 16]>().read(); for k in 0..16 { x[k] = x[k].wrapping_add(y[k]) } }
                        to.cast::<[u8; 16]>().write(x);
                    }
                    to = to.add(count); from = from.add(count); let x = to.wrapping_sub(bias).wrapping_add(code as usize).cast::<[u8; 32]>().read();
                    to.cast::<[u8; 32]>().write(if SMALL { $repeat(x, code) } else { x }); to = to.add(length); self.previous = code;
                } }
                one!(0); one!(1); one!(2); one!(3);
                (self.to, self.from) = (to, from); true
            }
        }
        /// Groups up to number `sure`, or one that `group` refuses.
        /// # Safety
        /// `p` is where the groups before it lead, and the groups before `sure` have 32 bytes of output behind them.
        $(#[$attribute])* #[inline(never)] #[allow(unsafe_code)]
        unsafe fn $run<const LAYOUT: u32, const SMALL: bool>(s: &Streams, sure: usize, out: &mut [u8], (p, r, next): (&mut Place, &mut $resolver, &mut __m128i)) {
            if LAYOUT == SUBTRACTED && p.at < (bias(SMALL) - p.previous).max(16) as usize { return }
            let low = out.as_mut_ptr(); let mut walk = $walk::<LAYOUT, SMALL>::new(s, low, p, *r, *next); let end = s.classes.bytes[sure..].as_ptr();
            // SAFETY: classes are one ahead, so these are the groups before `sure`.
            while walk.classes <= end && unsafe { walk.group(low) } {}
            // SAFETY: it has only moved within them.
            (*p, *r, *next) = (unsafe { walk.place(s, low) }, walk.r, walk.codes);
        }
        $(#[$attribute])*
        pub(super) fn $name<const LAYOUT: u32, const SMALL: bool>(s: &Streams, out: &mut [u8], state: &mut State) -> bool {
            let mut r = $resolver::new(state.repeats, state.window); let mut p = Place::start(state); let sure = sure::<LAYOUT>(s, out.len() - state.out);
            loop {
                let (mut next, read) = r.step::<SMALL>(s.classes.bytes[p.group], piece(s.nears, p.near).unwrap(), piece(s.fars, p.far).unwrap()); p.read(read);
                // SAFETY: `careful` and `run` leave `p` where the groups before it lead, and `sure` counts on nothing but the sums.
                #[allow(unsafe_code)] if p.group < sure { unsafe { $run::<LAYOUT, SMALL>(s, sure, out, (&mut p, &mut r, &mut next)) } }
                if !careful::<LAYOUT, SMALL>(s, out, r.all(next), &mut p) { return false } if p.group == s.classes.bytes.len() { break }
            }
            state.repeats = r.repeats(); state.out = p.at; true
        }
    };
}

/// A class byte fixes where four offsets, and the repeats after them, come from. Control bytes index { 16 far bytes | the repeats, 3 bytes each,
/// 0, 255 | 8 near bytes }; the output is { four codes | next repeats }. The last two words say how many near and far bytes were read.
#[cfg(all(target_arch = "x86_64", feature = "fast"))]
mod x86 {
    use super::*;
    use std::arch::x86_64::*;
    use crate::wide::cast;

    fn total(fields: u64) -> usize { fields.to_le_bytes().iter().map(|&x| x as usize).sum() }
    /// How many of the first groups have 32 bytes of output behind them, and another group.
    fn sure<const LAYOUT: u32>(s: &Streams, room: usize) -> usize {
        let (mut groups, mut behind) = (s.classes.bytes.len() - 1, room - s.fields.literals - s.fields.matched);
        #[cfg_attr(kani, kani::loop_invariant(proofs::fits(groups, behind, room)))]
        while groups > 0 && behind < 32 { groups -= 1; behind += total(split::<LAYOUT>(group(s.fields.bytes, size(LAYOUT) * groups))) } groups
    }

    const fn controls(small: bool) -> [[u8; 32]; 256] {
        let mut all = [[0; 32]; 256]; let mut class = 0;
        while class < 256 {
            let (mut a, mut b, mut n, mut f, mut i) = ([16, 17, 18], [19, 20, 21], 0, 0, 0); let r = &mut all[class];
            while i < 4 {
                match class >> (2 * i) & 3 {
                    0 => {}
                    1 => (a, b) = (b, a),
                    2 => { b = a; a = if small { [24 + n, 23, 23] } else { [24 + n, 25 + n, 23] }; n += near_bytes(small) as u8 }
                    _ => { b = a; a = if small { [f, f + 1, 23] } else { [f, f + 1, f + 2] }; f += near_bytes(small) as u8 + 1 }
                }
                (r[4 * i], r[4 * i + 1], r[4 * i + 2], r[4 * i + 3]) = (a[0], a[1], a[2], 22); i += 1;
            }
            (r[16], r[17], r[18], r[19], r[20], r[21], r[22], r[23], r[24], r[28]) = (a[0], a[1], a[2], b[0], b[1], b[2], 22, 23, n, f); class += 1;
        }
        all
    }
    #[repr(align(32))]
    struct Aligned<T>(T);  // For loads that never cross a cache line.
    static CONTROLS: Aligned<[[[u8; 32]; 256]; 2]> = Aligned([controls(false), controls(true)]);
    // By the last five bits of a code: how 32 bytes go on that repeat after its offset. 0 is for 32 and more.
    static SPREADS: Aligned<[[u8; 32]; 32]> = Aligned({ let mut all = [[0; 32]; 32]; let mut o = 0; while o < 32 { let mut i = 0; while i < 32 { all[o][i] = (i % (32 - o)) as u8; i += 1 } o += 1 } all });

    #[target_feature(enable = "sse4.1")] #[inline]
    fn half(x: __m128i, y: __m128i, index: __m128i) -> __m128i { _mm_or_si128(_mm_shuffle_epi8(x, _mm_adds_epu8(index, _mm_set1_epi8(0x70))), _mm_shuffle_epi8(y, _mm_sub_epi8(index, _mm_set1_epi8(16)))) }
    #[target_feature(enable = "sse4.1")] #[inline]
    fn pick2(x: __m128i, y: __m128i, index: &[u8; 32]) -> (__m128i, __m128i) { let [a, b]: [__m128i; 2] = cast(*index); (half(x, y, a), half(x, y, b)) }
    #[target_feature(enable = "avx2")] #[inline]
    fn pick3(x: __m128i, y: __m128i, index: &[u8; 32]) -> (__m128i, __m128i) {
        let (x, y, i) = (_mm256_broadcastsi128_si256(x), _mm256_broadcastsi128_si256(y), cast(*index));
        let r = _mm256_or_si256(_mm256_shuffle_epi8(x, _mm256_adds_epu8(i, _mm256_set1_epi8(0x70))), _mm256_shuffle_epi8(y, _mm256_sub_epi8(i, _mm256_set1_epi8(16)))); (_mm256_castsi256_si128(r), _mm256_extracti128_si256(r, 1))
    }
    #[target_feature(enable = "avx512vl,avx512vbmi")] #[inline]
    fn pick4(x: __m128i, y: __m128i, index: &[u8; 32]) -> (__m128i, __m128i) { let r = _mm256_permutexvar_epi8(cast(*index), _mm256_set_m128i(y, x)); (_mm256_castsi256_si128(r), _mm256_extracti128_si256(r, 1)) }
    #[target_feature(enable = "bmi2")] #[inline]
    fn deposit(tokens: [u8; 4]) -> u64 { _pdep_u64(u64::from(u32::from_le_bytes(tokens)), 0x71f071f071f071f) }

    macro_rules! tier {
        ($name:ident, $run:ident, $walk:ident, $resolver:ident, $pick:ident, $fields:expr, $features:literal) => {
            #[derive(Clone, Copy)]
            struct $resolver { carry: __m128i, window: __m128i }
            impl $resolver {
                #[target_feature(enable = $features)] #[inline] fn new(r: [u32; 2], window: u32) -> Self { $resolver { carry: cast::<[u8; 16], _>((u128::from(r[0]) | u128::from(r[1]) << 24 | 0xff << 56).to_le_bytes()), window: _mm_set1_epi32(window as i32) } }
                #[target_feature(enable = $features)] #[inline] fn lane<const I: i32>(&self, codes: __m128i) -> u32 { _mm_extract_epi32::<I>(codes) as u32 }
                #[target_feature(enable = $features)] #[inline] fn less(&self, codes: __m128i, least: __m128i) -> bool { _mm_movemask_epi8(_mm_cmpgt_epi32(least, codes)) != 0 }
                fn all(&self, codes: __m128i) -> [u32; 4] { let c: [u8; 16] = cast(codes); std::array::from_fn(|i| u32::from_le_bytes(c[4 * i..4 * i + 4].try_into().unwrap())) }
                #[target_feature(enable = $features)] #[inline]
                fn step<const SMALL: bool>(&mut self, class: u8, nears: &[u8; 8], fars: &[u8; 16]) -> (__m128i, u64) {
                    let control = &CONTROLS.0[SMALL as usize][class as usize]; let (codes, carry) = $pick(cast(*fars), _mm_insert_epi64(self.carry, i64::from_le_bytes(*nears), 1), control);
                    self.carry = carry; (_mm_or_si128(codes, self.window), u64::from_le_bytes(*control.last_chunk().unwrap()))
                }
                fn repeats(&self) -> [u32; 2] { let c = u128::from_le_bytes(cast::<_, [u8; 16]>(self.carry)); [c as u32 & CODES, (c >> 24) as u32 & CODES] }
            }
            kernel!(#[target_feature(enable = $features)] $name, $run, $walk, $resolver, $fields, |x: [u8; 32], code: u32| { let x = x.as_chunks::<16>().0; let (a, b) = $pick(cast(x[0]), cast(x[1]), &SPREADS.0[(code.saturating_sub(CODES - 31) & 31) as usize]); let mut r = [0; 32]; r[..16].copy_from_slice(&cast::<_, [u8; 16]>(a)); r[16..].copy_from_slice(&cast::<_, [u8; 16]>(b)); r });
        };
    }
    tier!(v2, run2, Walk2, Sse, pick2, spread, "sse4.1,popcnt");
    tier!(v3, run3, Walk3, Avx2, pick3, deposit, "avx2,bmi1,bmi2,lzcnt,popcnt");
    tier!(v4, run4, Walk4, Vbmi, pick4, deposit, "avx2,bmi1,bmi2,lzcnt,popcnt,avx512f,avx512vl,avx512bw,avx512dq,avx512vbmi,avx512vbmi2");

    #[cfg(kani)]
    pub mod proofs { include!("proofs.rs"); }
    #[cfg(any(kani, test))]
    mod models { use super::*; include!("models.rs"); }
}

// A token's length and literal count: `more` than it says if those bits are all zero.
#[inline(always)]
fn token(x: &u8, bits: u8, more: u8) -> [u8; 2] { [x & 31, (x >> 5) + if x & bits == 0 { more } else { 0 }] }
// All of them, and their sums. In entropy blocks the token 0 has 16 literals.
tiers!(fn unpack(tokens: &[u8], fields: &mut [[u8; 2]]) -> (usize, usize) {
    let (mut literals, mut matched, fields) = (0, 0, &mut fields[..tokens.len()]);
    #[cfg_attr(kani, kani::loop_modifies(&literals, &matched, &fields[..]))] #[cfg_attr(kani, kani::loop_invariant(x86::proofs::summed(kani::index, literals, matched) && x86::proofs::wrote(kani::index, fields)))]
    for (i, x) in tokens.iter().enumerate() { let [length, count] = token(x, 255, 16); fields[i] = [length, count]; matched += u32::from(length); literals += u32::from(count) }
    (literals as usize, matched as usize)
});
tiers!(fn sum(tokens: &[u8], more: u8) -> (usize, usize) {
    let (mut literals, mut matched) = (0, 0);
    #[cfg_attr(kani, kani::loop_invariant(x86::proofs::summed(kani::index, literals, matched)))]
    for x in tokens.iter() { let [length, count] = token(x, 31, more); matched += u32::from(length); literals += u32::from(count) }
    (literals as usize, matched as usize)
});
// How many of four commands have each class but the first.
#[inline(always)]
fn kinds(class: &u8) -> (u32, u32, u32) { let (low, high) = (class & 0x55, class >> 1 & 0x55); ((low & !high).count_ones(), (high & !low).count_ones(), (high & low).count_ones()) }
tiers!(fn count_classes(classes: &[u8]) -> [usize; 3] {
    let (mut a, mut b, mut c) = (0, 0, 0);
    #[cfg_attr(kani, kani::loop_invariant(x86::proofs::counted(kani::index, a, b, c)))]
    for x in classes.iter() { let (x, y, z) = kinds(x); a += x; b += y; c += z }
    [a as usize, b as usize, c as usize]
});
