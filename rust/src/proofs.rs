// Proofs for all blocks, by Kani: `cargo kani`. Loops are proven by induction, so only the format bounds a block, and 2^40 bytes a stream or the output.
// Each part is proven to keep a promise, and in the proof of what calls it, the promise stands for it.
use super::*;
use kani::{any, any_where, assume};

fn code() -> u32 { any_where(|&c| c <= CODES) }
fn no_tier() -> u32 { 0 }
macro_rules! stubbed { ($(#[$a:meta])* fn $name:ident() $body:block) => {
    #[kani::proof] #[kani::unwind(65)] #[kani::solver(cadical)] #[allow(unsafe_code)]
    #[kani::stub(_mm_adds_epu8, models::adds16)] #[kani::stub(_mm_sub_epi8, models::sub16)] #[kani::stub(_mm_shuffle_epi8, models::shuffle16)]
    #[kani::stub(_mm256_adds_epu8, models::adds32)] #[kani::stub(_mm256_shuffle_epi8, models::shuffle32)] #[kani::stub(_mm256_permutexvar_epi8, models::permute32)] #[kani::stub(_mm_movemask_epi8, models::signs)] #[kani::stub(_pdep_u64, models::deposit)] $(#[$a])*
    fn $name() $body
} }
#[allow(unsafe_code)] fn bytes(n: usize) -> &'static mut [u8] { let size = any_where(|&m| m == if n == 0 { 1 } else { n }); unsafe { std::slice::from_raw_parts_mut(std::alloc::alloc(std::alloc::Layout::from_size_align_unchecked(size, 1)), n) } }
fn some(least: usize) -> &'static mut [u8] { bytes(any_where(|&n| n >= least && n < 1 << 40)) }

// Everything is measured by two pairs of sums: lengths and literals of the commands before one, and near and far codes of the groups before one. A
// proof sees them at a few places of its choice. All it knows is what `rise` proves, and what one command or group adds, by definition.
const TOKENS: usize = 0; const CLASSES: usize = 1;
static mut PLACES: [[usize; 7]; 2] = [[0; 7]; 2]; static mut A: [[u32; 7]; 2] = [[0; 7]; 2]; static mut B: [[u32; 7]; 2] = [[0; 7]; 2];
fn rising(i: usize, a: (usize, usize), j: usize, b: (usize, usize)) -> bool { i > j || a.0 <= b.0 && a.1 <= b.1 && b.0 <= 256 * j && b.1 <= 256 * j }
#[allow(unsafe_code)] fn seen<const K: usize>(k: usize) -> (usize, (usize, usize)) { unsafe { (PLACES[K][k], (A[K][k] as usize, B[K][k] as usize)) } }
#[allow(unsafe_code)]
fn sample<const K: usize>(places: [usize; 7]) {
    unsafe { PLACES[K] = places; A[K] = any(); B[K] = any() }
    macro_rules! pairs { ($($i:literal)*) => { $( let (p, x) = seen::<K>($i); assume(rising(0, (0, 0), p, x) && (p > 0 || x == (0, 0))); pairs!(@ p x 0 1 2 3 4 5 6); )* }; (@ $p:ident $x:ident $($j:literal)*) => { $( let (q, y) = seen::<K>($j); assume(rising($p, $x, q, y)); )* } }
    pairs!(0 1 2 3 4 5 6);
}
#[allow(unsafe_code)] fn find<const K: usize>(at: usize) -> (usize, usize) { macro_rules! look { ($($k:literal)*) => { $( let (p, x) = seen::<K>($k); if p == at { return x } )* } } look!(0 1 2 3 4 5 6); (any::<u32>() as usize, any::<u32>() as usize) }
fn adds<const K: usize>(i: usize, by: usize, x: (usize, usize)) { let (a, b) = (find::<K>(i), find::<K>(i + by)); assume(b.0 == a.0 + x.0 && b.1 == a.1 + x.1) }
#[kani::proof]
fn rise() {
    let (from, to) = (any_where(|&n| n <= BLOCK), any_where(|&n| n <= BLOCK)); assume(from <= to); let (mut i, mut a, mut b) = (0usize, 0usize, 0usize);
    #[kani::loop_invariant(i <= from && rising(0, (0, 0), i, (a, b)))] while i < from { a += any::<u8>() as usize; b += any::<u8>() as usize; i += 1 } let first = (a, b);
    #[kani::loop_invariant(i >= from && i <= to && rising(from, first, i, (a, b)))] while i < to { a += any::<u8>() as usize; b += any::<u8>() as usize; i += 1 }
    assert!(rising(from, first, to, (a, b)));
}

// What a proof is about: a block of so many commands, written from START on, whose first SURE groups are sure to have room. Loops are proven for a
// turn of any number, TURN, and to begin and end anywhere, at BEGIN and END.
macro_rules! ghosts { ($($name:ident $store:ident $set:ident $t:ty = $none:expr;)*) => { $( static mut $store: $t = $none; #[allow(unsafe_code)] fn $name() -> $t { unsafe { $store } } #[allow(unsafe_code)] fn $set(x: $t) -> $t { unsafe { $store = x } x } )* } }
ghosts! { commands COMMANDS set_commands usize = 0; start START set_start usize = 0; sure_groups SURE set_sure usize = 0; turn TURN set_turn usize = 0; begin BEGIN set_begin usize = 0; end END set_end usize = 0; layout KIND set_layout u32 = 0; one ONE set_one usize = 0; sizes SIZES set_sizes [usize; 6] = [0; 6]; calls CALLS set_calls usize = 0; ran RAN set_ran bool = false; first FIRST set_first *const u8 = std::ptr::null(); value_0 V0 set_0 u8 = 0; value_1 V1 set_1 u8 = 0; }
// Where the classes, the fields, the literals, the near and the far bytes, and the output start.
static mut STARTS: [*const u8; 6] = [std::ptr::null(); 6];
#[allow(unsafe_code)] fn starts() -> [*const u8; 6] { unsafe { STARTS } }
#[allow(unsafe_code)] fn set_out(s: &Streams, out: &mut [u8]) -> *mut u8 { let low = out.as_mut_ptr(); set_sizes([s.literals.len(), s.nears.len(), s.fars.len(), out.len(), s.classes.bytes.len(), s.fields.bytes.len()]); unsafe { STARTS = [s.classes.bytes.as_ptr(), s.fields.bytes.as_ptr(), s.literals.as_ptr(), s.nears.as_ptr(), s.fars.as_ptr(), low] } low }
fn groups() -> usize { commands().div_ceil(4) }
fn command(group: usize) -> usize { if 4 * group < commands() { 4 * group } else { commands() } }
// What the groups before one write, and how many of these bytes are literals.
fn before(group: usize) -> (usize, usize) { let (lengths, literals) = find::<TOKENS>(command(group)); (lengths.wrapping_add(literals), literals) }
fn block() { set_commands(any_where(|&n| n > 0 && n <= BLOCK)); set_turn(any()); set_begin(any()); set_end(any()); set_sure(any()); assume(turn() < commands() && begin() < groups() && end() < groups() && sure_groups() < groups()) }
fn by_groups() {
    block(); let (a, b, class) = (begin(), turn(), |g: usize| if g < groups() { g } else { groups() }); assume(b < groups());
    sample::<TOKENS>([command(a), command(a + 1), command(b), command(b + 1), command(sure_groups()), commands(), 0]); sample::<CLASSES>([a + 1, class(a + 2), b + 1, class(b + 2), groups(), 0, 0]);
}
fn by_ones() { block(); sample::<TOKENS>([0, turn(), turn() + 1, commands(), 0, 0, 0]); sample::<CLASSES>([0, turn(), turn() + 1, groups(), 0, 0, 0]) }

// The loops that make the sums.
fn plain(x: u8, bits: u8, more: u8) -> [u8; 2] { [x & 31, (x >> 5) + if x & bits == 0 { more } else { 0 }] }
fn four(class: u8) -> (u32, u32, u32) { let of = |k: u8| u32::from(class & 3 == k) + u32::from(class >> 2 & 3 == k) + u32::from(class >> 4 & 3 == k) + u32::from(class >> 6 == k); (of(1), of(2), of(3)) }
#[kani::proof] fn tokens() { let (x, bits, more) = (any(), any(), any_where(|&m| m <= 16)); let f = plain(x, bits, more); assert!(token(&x, bits, more) == f && f[0] < 32 && f[1] < 24 && kinds(&x) == four(x)) }
fn this_turn(x: &u8) -> usize { let i = (x as *const u8).addr() - first().addr(); assume(i == turn()); i }
fn token_(x: &u8, bits: u8, more: u8) -> [u8; 2] { assert!((bits, more) == match layout() { SHORT => (31, 0), LONG => (31, 8), _ => (255, 16) }); let r = plain(*x, bits, more); adds::<TOKENS>(this_turn(x), 1, (r[0] as usize, r[1] as usize)); r }
fn kinds_(x: &u8) -> (u32, u32, u32) { let r = four(*x); adds::<CLASSES>(this_turn(x), 1, (r.1 as usize, r.2 as usize)); r }
pub fn summed(i: usize, literals: u32, matched: u32) -> bool { i <= commands() && find::<TOKENS>(i) == (matched as usize, literals as usize) }
pub fn wrote(i: usize, fields: &[[u8; 2]]) -> bool { one() >= i || fields[one()][0] == value_0() && fields[one()][1] == value_1() }
pub fn counted(i: usize, others: u32, nears: u32, fars: u32) -> bool { i <= groups() && find::<CLASSES>(i) == (nears as usize, fars as usize) && others as usize + nears as usize + fars as usize <= command(i) }
fn made(f: &Fields, size: usize) { assert!(f.bytes.len() == size && f.commands == commands() && f.layout == layout() && find::<TOKENS>(commands()) == (f.matched, f.literals)) }
#[kani::proof] #[kani::stub(token, token_)] #[kani::stub(crate::wide::tier, no_tier)]
fn sum_() { by_ones(); let x = bytes(commands()); set_first(x.as_ptr()); let f = Fields::packed(x, set_layout(any_where(|&l| l < UNPACKED))); made(&f, commands()) }
#[kani::proof] #[kani::stub(token, token_)] #[kani::stub(crate::wide::tier, no_tier)]
fn unpack_() {
    by_ones(); let x = bytes(commands()); set_first(x.as_ptr()); let v = plain(x[set_one(any_where(|&k| k < commands()))], 255, 16); (set_0(v[0]), set_1(v[1])); 
    let f = Fields::unpacked(x, some(2 * commands()), set_layout(any_where(|&l| l == UNPACKED || l == SUBTRACTED))); made(&f, 2 * commands()); assert!(wrote(commands(), f.bytes.as_chunks().0));
}
#[kani::proof] #[kani::stub(kinds, kinds_)] #[kani::stub(crate::wide::tier, no_tier)]
fn count_() { by_ones(); let x = bytes(groups()); set_first(x.as_ptr()); if let Ok(c) = Classes::new(x, commands()) { assert!(c.bytes.len() == groups() && c.commands == commands() && find::<CLASSES>(groups()) == (c.count[2], c.count[3])) } }

// Where fields lead in the output and the literals, one command after the other.
fn after(f: u64, to: usize, from: usize) -> (usize, usize) { (to + count(f, 0) + length(f, 0) + count(f, 1) + length(f, 1) + count(f, 2) + length(f, 2) + count(f, 3) + length(f, 3), from + count(f, 0) + count(f, 1) + count(f, 2) + count(f, 3)) }
// Four fields of a group, and their sum.
fn split_<const LAYOUT: u32>(x: [u8; 8]) -> u64 { if LAYOUT >= UNPACKED { return u64::from_le_bytes(x) } let of = |i: usize| plain(x[i], 31, if LAYOUT == LONG { 8 } else { 0 }); let (a, b, c, d) = (of(0), of(1), of(2), of(3)); u64::from_le_bytes([a[0], a[1], b[0], b[1], c[0], c[1], d[0], d[1]]) }
fn total_(f: u64) -> usize { let x = f.to_le_bytes().map(usize::from); (x[0] + x[2] + x[4] + x[6]) + (x[1] + x[3] + x[5] + x[7]) }
#[kani::proof] #[kani::unwind(9)] fn splits() { let x = any(); assert!(split::<SHORT>(x) == split_::<SHORT>(x) && split::<LONG>(x) == split_::<LONG>(x) && split::<UNPACKED>(x) == split_::<UNPACKED>(x)) }
#[kani::proof] #[kani::unwind(9)] fn totals() { let f = any(); assert!(total(f) == total_(f)) }
// A group's fields, where `here` of its commands are of the block, and what they and its class add to the sums.
fn here(g: usize) -> u64 { let n = commands() - 4 * g; if n < 4 { u64::MAX >> (64 - 16 * n) } else { u64::MAX } }
fn fields<const LAYOUT: u32>(s: &Streams, g: usize) -> u64 { let b = s.fields.bytes; let at = |i: usize| if i < b.len() { b[i] } else { 0 }; let i = size(LAYOUT) * g; split_::<LAYOUT>(if LAYOUT >= UNPACKED { [at(i), at(i + 1), at(i + 2), at(i + 3), at(i + 4), at(i + 5), at(i + 6), at(i + 7)] } else { [at(i), at(i + 1), at(i + 2), at(i + 3), 0, 0, 0, 0] }) }
fn length(f: u64, i: u32) -> usize { (f >> (16 * i)) as u8 as usize } fn count(f: u64, i: u32) -> usize { (f >> (16 * i + 8)) as u8 as usize }
fn group_adds(f: u64, g: usize) { let (f, a, b) = (f & here(g), find::<TOKENS>(4 * g), find::<TOKENS>(command(g + 1))); assume(b.0 == a.0 + length(f, 0) + length(f, 1) + length(f, 2) + length(f, 3) && b.1 == a.1 + count(f, 0) + count(f, 1) + count(f, 2) + count(f, 3)) }
fn reads(class: u8, small: bool) -> u64 { let (_, n, f) = four(class); let near = near_bytes(small) as u64; near * u64::from(n) | ((near + 1) * u64::from(f)) << 32 }
fn class_adds(class: u8, g: usize) { let r = four(class); adds::<CLASSES>(g, 1, (r.1 as usize, r.2 as usize)) }

// Any block that `Streams` can be made of: its sums are those of what it holds.
fn streams<const LAYOUT: u32, const SMALL: bool>() -> Streams<'static> {
    let (n, (matched, literals), (nears, fars)) = (commands(), find::<TOKENS>(commands()), find::<CLASSES>(groups()));
    let s = Streams { classes: Classes { bytes: bytes(groups()), commands: n, count: [0, 0, nears, fars] }, fields: Fields { bytes: bytes(size(LAYOUT) / 4 * n), commands: n, layout: LAYOUT, literals, matched }, small: SMALL, nears: some(0), fars: some(0), literals: some(0) }; assume(s.whole()); s
}
// Any output and state that it may be executed on.
fn output(s: &Streams) -> (&'static mut [u8], State) { let (out, state) = (some(0), State { repeats: any(), window: any(), out: any() }); assume(s.fits(out.len(), &state)); set_start(state.out); assume(sure_groups() == 0 || start() + before(sure_groups()).0 + 32 <= out.len()); (out, state) }
// Where the groups before one lead, in the output, the literals, and the near and far bytes, before (0) and after (1) its own class has been resolved.
fn lead(g: usize, resolved: usize, small: bool) -> [usize; 4] { let (near, (written, literals), (nears, fars)) = (near_bytes(small), before(g), find::<CLASSES>(g + resolved)); [start() + written, literals, near * nears, (near + 1) * fars] }
fn leads(p: &Place, g: usize, resolved: usize, small: bool) -> bool { let [at, literals, near, far] = lead(g, resolved, small); p.group == g && p.at == at && p.literals == literals && p.near == near && p.far == far && p.previous <= CODES }
fn place(g: usize, resolved: usize, small: bool) -> Place { let [at, literals, near, far] = lead(g, resolved, small); Place { group: g, at, literals, near, far, previous: code() } }

// The first groups, which are sure to have room.
pub fn fits(groups: usize, behind: usize, room: usize) -> bool { groups < self::groups() && behind <= room && before(groups).0 <= room - behind }
// Fields lead from where the groups before one do to where it does: adding up one command after the other, or lengths and literals apart, is the same.
#[kani::proof] #[kani::solver(cadical)]
fn account() {
    let small = || any_where(|&n: &usize| n < 1 << 40); let (start, l, m, f) = (small(), small(), small(), any()); let (first, mut to, mut lengths, mut literals) = (start + (l + m), start + (l + m), l, m);
    macro_rules! one { ($($i:literal)*) => { $( to = to + count(f, $i) + length(f, $i); lengths += length(f, $i); literals += count(f, $i); let same = to == start + (lengths + literals); assert!(same); assume(same); )* } } one!(0 1 2 3);
    assert!(after(f, first, m) == (start + (lengths + literals), literals));
    let (nears, fars, class, small) = (small(), small(), any(), any()); let ((_, n, f), near, read) = (four(class), near_bytes(small), reads(class, small)); assert!(near * nears + read as u32 as usize == near * (nears + n as usize) && (near + 1) * fars + (read >> 32) as usize == (near + 1) * (fars + f as usize));
}
fn exact_(out: &mut [u8], at: usize, literals: &[u8], length: usize, _: usize, _: Option<usize>) -> bool { assert!(at <= out.len() && literals.len() <= out.len() - at && length <= out.len() - at - literals.len() && literals.len() < 24 && length < 32); any() }
#[kani::proof] #[kani::unwind(33)]
fn exact_does() { let (literals, length) = (bytes(any_where(|&n| n < 24)), any_where(|&n| n < 32)); let at = any_where(|&n| n < 1 << 40); let back: Option<usize> = any(); assume(back.is_none_or(|b| b > 0)); exact(some(at + literals.len() + length), at, literals, length, any_where(|&n| n > 0), back); }
fn group_(b: &[u8], i: usize) -> [u8; 8] { assert!(i < b.len()); let at = |i: usize| if i < b.len() { b[i] } else { 0 }; [at(i), at(i + 1), at(i + 2), at(i + 3), at(i + 4), at(i + 5), at(i + 6), at(i + 7)] }
// With everything checked, a group gets to where its fields lead, too. That these are no larger than here, `tokens` and `unpack_` show.
fn careful_<const LAYOUT: u32, const SMALL: bool>() {
    block(); let g = turn(); assume(g < groups()); let (at, literals) = (any_where(|&n| n < 1 << 40), any_where(|&n| n < 1 << 40)); let field = bytes(size(LAYOUT) / 4 * commands());
    let mut s = Streams { classes: Classes { bytes: &[], commands: commands(), count: [0; 4] }, fields: Fields { bytes: field, commands: commands(), layout: LAYOUT, literals: 0, matched: 0 }, small: SMALL, nears: &[], fars: &[], literals: &[] };
    let f = fields::<LAYOUT>(&s, g) & here(g); assume(f & 0xe000e000e000e0 == 0 && count(f, 0) < 24 && count(f, 1) < 24 && count(f, 2) < 24 && count(f, 3) < 24); let (to, from) = after(f, at, literals); s.literals = some(from + 16); let out = some(to); let mut p = Place { group: g, at, literals, near: any(), far: any(), previous: code() }; let (near, far) = (p.near, p.far);
    if careful::<LAYOUT, SMALL>(&s, out, [code(), code(), code(), code()], &mut p) { assert!((p.group, p.at, p.literals) == (g + 1, to, from) && (p.near, p.far) == (near, far) && p.previous <= CODES) }
}
macro_rules! each { ($($name:ident $layout:ident;)*) => { $( mod $name {
    use super::*;
    fn group_(b: &[u8], i: usize) -> [u8; 8] { let g = turn() - 1; assume(i == size($layout) * g); let x = super::group_(b, i); group_adds(split_::<$layout>(if $layout >= UNPACKED { x } else { [x[0], x[1], x[2], x[3], 0, 0, 0, 0] }), g); x }
    #[kani::proof] #[kani::unwind(9)] #[kani::stub(super::group, group_)] #[kani::stub(split, split_)] #[kani::stub(total, total_)]
    fn sure_() {
        block(); let (n, last) = (commands(), groups() - 1); assume(turn() > 0 && turn() < groups()); sample::<TOKENS>([command(turn() - 1), command(turn()), command(last), n, 0, 0, 0]); let ((matched, literals), room) = (find::<TOKENS>(n), any_where(|&n| n < 1 << 40)); assume(room >= matched + literals);
        let s = Streams { classes: Classes { bytes: bytes(groups()), commands: n, count: [0; 4] }, fields: Fields { bytes: bytes(size($layout) / 4 * n), commands: n, layout: $layout, literals, matched }, small: false, nears: &[], fars: &[], literals: &[] };
        let g = sure::<$layout>(&s, room); assume(g == 0 || g == last || g == turn()); assert!(g <= last && (g == 0 || before(g).0 + 32 <= room));
    }
    #[kani::proof] #[kani::unwind(17)] #[kani::stub(exact, exact_)] #[kani::stub(split, split_)] #[kani::stub(super::group, super::group_)] fn careful() { careful_::<$layout, false>() }
    #[kani::proof] #[kani::unwind(17)] #[kani::stub(exact, exact_)] #[kani::stub(split, split_)] #[kani::stub(super::group, super::group_)] fn careful_small() { careful_::<$layout, true>() }
} )* } }
each! { short SHORT; long LONG; unpacked UNPACKED; subtracted SUBTRACTED; }

macro_rules! each_layout { ($wrap:ident $f:ident; $($stub:tt)*) => {
    $wrap! { $($stub)* fn short() { $f::<SHORT, false>() } } $wrap! { $($stub)* fn short_small() { $f::<SHORT, true>() } } $wrap! { $($stub)* fn long() { $f::<LONG, false>() } } $wrap! { $($stub)* fn long_small() { $f::<LONG, true>() } }
    $wrap! { $($stub)* fn unpacked() { $f::<UNPACKED, false>() } } $wrap! { $($stub)* fn unpacked_small() { $f::<UNPACKED, true>() } } $wrap! { $($stub)* fn subtracted() { $f::<SUBTRACTED, false>() } } $wrap! { $($stub)* fn subtracted_small() { $f::<SUBTRACTED, true>() } }
} }
macro_rules! looped { ($(#[$a:meta])* fn $name:ident() $body:block) => { #[kani::proof] #[kani::unwind(12)] $(#[$a])* fn $name() $body } }
// For each tier: its vectors do what the plain code does; a group keeps its promise; so do the loop over groups, and all of it.
macro_rules! tiers_ { ($($tier:ident $resolver:ident $walk:ident $run:ident $all:ident;)*) => { $( mod $tier {
    use super::*;
    // Any state of a resolver: `step` shows that there are no others.
    #[allow(unsafe_code)] fn resolver() -> $resolver { unsafe { $resolver::new([code(), code()], code()) } }
    fn codes() -> __m128i { cast([code(), code(), code(), code()]) }
    fn sound(codes: __m128i) -> bool { let [a, b, c, d]: [u32; 4] = cast(codes); a <= CODES && b <= CODES && c <= CODES && d <= CODES }
    stubbed! { fn step() {
        let (repeats, window, class, nears, fars) = ([code(), code()], code(), any(), any(), any()); let mut plain = Portable { repeats, window }; let mut r = unsafe { $resolver::new(repeats, window) }; let small = any();
        let (a, b) = if small { (unsafe { r.step::<true>(class, &nears, &fars) }, plain.step::<true>(class, &nears, &fars)) } else { (unsafe { r.step::<false>(class, &nears, &fars) }, plain.step::<false>(class, &nears, &fars)) };
        let carry = |x: __m128i| u128::from_le_bytes(cast(x)) as u64; assert!(r.all(a.0) == b.0 && a.1 == b.1 && carry(r.carry) == carry(unsafe { $resolver::new(plain.repeats, window) }.carry) && sound(a.0) && b.1 == reads(class, small));
    } }
    fn step_<const SMALL: bool>(r: &mut $resolver, class: u8, _: &[u8; 8], _: &[u8; 16]) -> (__m128i, u64) { r.carry = resolver().carry; (codes(), reads(class, SMALL)) }

    // What is true of a walk: it is at a place, and offsets are of what is there.
    impl<const LAYOUT: u32, const SMALL: bool> $walk<LAYOUT, SMALL> {
        fn is_at(&self, g: usize, [at, literals, near, far]: [usize; 4]) -> bool {
            let (s, bias) = (starts(), bias(SMALL)); let [least, b, c, d]: [u32; 4] = cast(self.least);
            self.classes == s[0].wrapping_add(g).wrapping_add(1) && self.fields == s[1].wrapping_add(size(LAYOUT) * g) && self.from == s[2].wrapping_add(literals) && self.near == s[3].wrapping_add(near) && self.far == s[4].wrapping_add(far) && self.to.cast_const() == s[5].wrapping_add(at)
                && self.previous <= CODES && sound(self.codes)
                && (least, least, least) == (b, c, d) && least <= bias && (bias - least) as usize <= at && (LAYOUT != SUBTRACTED || (bias - self.previous).max(16) as usize <= at)
        }
    }
    // Where there is room for a group and what it reads, it does that and no more: it gets to where its fields and the next class lead, or stays.
    #[allow(unsafe_code)]
    fn group<const LAYOUT: u32, const SMALL: bool>() {
        let g = any_where(|&g| g < BLOCK); let fields = bytes(size(LAYOUT) * (g + 1)); let classes = bytes(g + 2); let f = split_::<LAYOUT>(any()); let class = any();
        let i = size(LAYOUT) * g; if LAYOUT >= UNPACKED { assume(*fields[i..].first_chunk::<8>().unwrap() == f.to_le_bytes()) } else { let x: [u8; 8] = any(); assume(fields[i] == x[0] && fields[i + 1] == x[1] && fields[i + 2] == x[2] && fields[i + 3] == x[3] && split_::<LAYOUT>(x) == f) } assume(classes[g + 1] == class);
        let (at, literals) = (any_where(|&n| n < 1 << 40), any_where(|&n| n < 1 << 40)); let (to, from) = after(f, at, literals); let (near, far, read) = (any_where(|&n| n < 1 << 40), any_where(|&n| n < 1 << 40), reads(class, SMALL)); let (n, f) = (near + (read as u32) as usize, far + (read >> 32) as usize);
        let s = Streams { classes: Classes { bytes: classes, commands: 0, count: [0; 4] }, fields: Fields { bytes: fields, commands: 0, layout: LAYOUT, literals: 0, matched: 0 }, small: SMALL, nears: some(n + 8), fars: some(f + 16), literals: some(from + 16) }; let out = some(to + 32);
        let p = Place { group: g, at, literals, near, far, previous: code() }; let mut w = unsafe { $walk::<LAYOUT, SMALL>::new(&s, set_out(&s, out), &p, resolver(), codes()) }; w.least = cast([any::<u32>(); 4]); assume(w.is_at(g, [at, literals, near, far]));
        if unsafe { w.group(starts()[5]) } { assert!(w.is_at(g + 1, [to, from, n, f])) } else { assert!(w.is_at(g, [at, literals, near, far])) }
    }
    each_layout! { stubbed group; #[kani::stub($resolver::step, step_)] }

    // Loops are proven by induction: what stands for their last part finds the promise kept at first, goes to any later state that keeps it, finds all
    // that it needs there too, and ends. So it stands for any number of turns.
    #[allow(unsafe_code)]
    unsafe fn walk_<const LAYOUT: u32, const SMALL: bool>(w: &mut $walk<LAYOUT, SMALL>, low: *const u8) -> bool {
        let (g, s, first) = (if calls() == 0 { begin() } else { turn() }, starts(), set_calls(calls() + 1) == 1); assert!(g < sure_groups() && low == s[5] && w.is_at(g, lead(g, 1, SMALL)));
        let [to, from, n, f] = lead(g + 1, 1, SMALL); assert!(g + 2 <= sizes()[4] && size(LAYOUT) * (g + 1) <= sizes()[5] && to + 32 <= sizes()[3] && from + 16 <= sizes()[0] && n + 8 <= sizes()[1] && f + 16 <= sizes()[2]);
        w.least = cast([any::<u32>(); 4]); let on = first && any(); if !on { assume(w.is_at(g, lead(g, 1, SMALL))); return false }
        let (g, [at, literals, near, far]) = (turn(), lead(turn(), 1, SMALL)); (w.classes, w.fields, w.from) = (s[0].wrapping_add(g + 1), s[1].wrapping_add(size(LAYOUT) * g), s[2].wrapping_add(literals));
        (w.near, w.far, w.to, w.previous, w.codes, w.r) = (s[3].wrapping_add(near), s[4].wrapping_add(far), s[5].wrapping_add(at).cast_mut(), code(), codes(), resolver()); assume(g > begin() && g <= sure_groups() && w.is_at(g, lead(g, 1, SMALL))); true
    }
    // From any group before number SURE, where the groups before lead, to any up to that number.
    #[allow(unsafe_code)]
    fn run<const LAYOUT: u32, const SMALL: bool>() {
        by_groups(); let s = streams::<LAYOUT, SMALL>(); let (out, _) = output(&s); assume(begin() < sure_groups() && turn() <= sure_groups());
        set_out(&s, out); let (mut p, mut r, mut next) = (place(begin(), 1, SMALL), resolver(), codes()); unsafe { $run::<LAYOUT, SMALL>(&s, sure_groups(), out, (&mut p, &mut r, &mut next)) } assert!((leads(&p, begin(), 1, SMALL) || leads(&p, turn(), 1, SMALL)) && sound(next));
    }
    mod runs { use super::*; each_layout! { looped run; #[kani::stub($walk::group, walk_)] } }

    // All groups, from the first to the last. Its loop is proven like that of `run`: its last part is `careful`, and it is entered anew at any group.
    #[allow(unsafe_code)]
    unsafe fn run_<const LAYOUT: u32, const SMALL: bool>(_: &Streams, sure: usize, out: &mut [u8], (p, r, next): (&mut Place, &mut $resolver, &mut __m128i)) {
        let (from, to) = if calls() < 3 { (0, begin()) } else { (turn(), end()) }; assert!(sure == sure_groups() && from < sure && leads(p, from, 1, SMALL) && sound(*next) && out.len() == sizes()[3]); assume(from <= to && to <= sure); *p = place(to, 1, SMALL); (*r, *next) = (resolver(), codes()); set_ran(true);
    }
    fn careful_<const LAYOUT: u32, const SMALL: bool>(_: &Streams, out: &mut [u8], codes: [u32; 4], p: &mut Place) -> bool {
        let first = calls() < 3; let (from, to) = if first { (0, begin()) } else { (turn(), end()) }; let at = if ran() { to } else { from }; assert!(at < groups() && leads(p, at, 1, SMALL) && codes[0].max(codes[1]).max(codes[2]).max(codes[3]) <= CODES && out.len() == sizes()[3]); set_ran(false); set_calls(3);
        let next = if first { any_where(|&g| g == turn() || g == groups()) } else { groups() }; *p = place(next, 0, SMALL); any()
    }
    fn sure_<const LAYOUT: u32>(s: &Streams, room: usize) -> usize { assert!(room == sizes()[3] - start() && room >= s.fields.literals + s.fields.matched); sure_groups() }
    #[allow(unsafe_code)]
    fn read_(p: &mut Place, bytes: u64) { class_adds(unsafe { *starts()[0].add(p.group) }, p.group); p.near += bytes as u32 as usize; p.far += (bytes >> 32) as usize }
    #[allow(unsafe_code)]
    fn whole<const LAYOUT: u32, const SMALL: bool>() {
        block(); let (a, b, c) = (begin(), turn(), end()); assume(b < groups() && b > 0); sample::<TOKENS>([0, command(a), command(b), command(c), command(sure_groups()), commands(), 0]); sample::<CLASSES>([0, 1, a + 1, b, b + 1, c + 1, groups()]);
        let s = streams::<LAYOUT, SMALL>(); let (out, mut state) = output(&s); set_out(&s, out);
        if unsafe { $all::<LAYOUT, SMALL>(&s, out, &mut state) } { assert!(state.out == start() + before(groups()).0 && state.repeats[0] <= CODES && state.repeats[1] <= CODES) }
    }
    mod wholes { use super::*; each_layout! { looped whole; #[kani::stub($resolver::step, step_)] #[kani::stub($run, run_)] #[kani::stub(careful, careful_)] #[kani::stub(sure, sure_)] #[kani::stub(Place::read, read_)] } }
} )* } }
tiers_! { v2_ Sse Walk2 run2 v2; v3_ Avx2 Walk3 run3 v3; v4_ Vbmi Walk4 run4 v4; }
