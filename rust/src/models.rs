// What instructions do, for proofs, and a test of that against the processor.
#[cfg(target_arch = "x86_64")]
pub mod x86 {
    use {crate::wide::cast, std::arch::x86_64::*};
    pub fn adds16(a: __m128i, b: __m128i) -> __m128i { let (a, b): ([u8; 16], [u8; 16]) = (cast(a), cast(b)); cast::<[u8; 16], _>(std::array::from_fn(|i| a[i].saturating_add(b[i]))) }
    pub fn adds32(a: __m256i, b: __m256i) -> __m256i { let (a, b): ([u8; 32], [u8; 32]) = (cast(a), cast(b)); cast::<[u8; 32], _>(std::array::from_fn(|i| a[i].saturating_add(b[i]))) }
    pub fn sub16(a: __m128i, b: __m128i) -> __m128i { let (a, b): ([u8; 16], [u8; 16]) = (cast(a), cast(b)); cast::<[u8; 16], _>(std::array::from_fn(|i| a[i].wrapping_sub(b[i]))) }
    pub fn shuffle16(x: __m128i, i: __m128i) -> __m128i { let (x, i): ([u8; 16], [u8; 16]) = (cast(x), cast(i)); cast::<[u8; 16], _>(std::array::from_fn(|k| if i[k] > 127 { 0 } else { x[i[k] as usize & 15] })) }
    pub fn shuffle32(x: __m256i, i: __m256i) -> __m256i { let (x, i): ([u8; 32], [u8; 32]) = (cast(x), cast(i)); cast::<[u8; 32], _>(std::array::from_fn(|k| if i[k] > 127 { 0 } else { x[k & 16 | i[k] as usize & 15] })) }
    pub fn permute32(i: __m256i, x: __m256i) -> __m256i { let (x, i): ([u8; 32], [u8; 32]) = (cast(x), cast(i)); cast::<[u8; 32], _>(std::array::from_fn(|k| x[i[k] as usize & 31])) }
    pub fn signs(x: __m128i) -> i32 { let x: [u8; 16] = cast(x); let (mut m, mut i) = (0, 0); while i < 16 { m |= i32::from(x[i] >> 7) << i; i += 1 } m }
    pub fn deposit(x: u64, mask: u64) -> u64 { let (mut r, mut k, mut i) = (0, 0, 0); while i < 64 { if mask >> i & 1 != 0 { r |= (x >> k & 1) << i; k += 1 } i += 1 } r }
}
// All of them, as proofs run on x86-64.
#[cfg(any(kani, target_arch = "aarch64"))]
#[allow(non_camel_case_types)]
pub mod neon {
    macro_rules! vectors { ($($name:ident $t:ty;)*) => { $( #[derive(Clone, Copy)] #[repr(transparent)] pub struct $name(pub $t); impl crate::wide::Plain for $name {} )* } }
    vectors! { uint8x16_t [u8; 16]; uint32x4_t [u32; 4]; uint64x2_t [u64; 2]; }
    impl crate::wide::Plain for [uint8x16_t; 2] {}
    #[derive(Clone, Copy)] pub struct uint8x16x2_t(pub uint8x16_t, pub uint8x16_t);
    pub fn vdupq_n_u32(x: u32) -> uint32x4_t { uint32x4_t([x; 4]) }
    pub fn vdupq_n_u64(x: u64) -> uint64x2_t { uint64x2_t([x; 2]) }
    pub fn vgetq_lane_u32<const I: i32>(x: uint32x4_t) -> u32 { x.0[I as usize] }
    pub fn vgetq_lane_u64<const I: i32>(x: uint64x2_t) -> u64 { x.0[I as usize] }
    pub fn vsetq_lane_u64<const I: i32>(x: u64, mut to: uint64x2_t) -> uint64x2_t { to.0[I as usize] = x; to }
    pub fn vorrq_u32(a: uint32x4_t, b: uint32x4_t) -> uint32x4_t { let (a, b) = (a.0, b.0); uint32x4_t([a[0] | b[0], a[1] | b[1], a[2] | b[2], a[3] | b[3]]) }
    pub fn vcltq_u32(a: uint32x4_t, b: uint32x4_t) -> uint32x4_t { let is = |i: usize| if a.0[i] < b.0[i] { u32::MAX } else { 0 }; uint32x4_t([is(0), is(1), is(2), is(3)]) }
    pub fn vmaxvq_u32(x: uint32x4_t) -> u32 { x.0[0].max(x.0[1]).max(x.0[2].max(x.0[3])) }
    pub fn vqtbl2q_u8(x: uint8x16x2_t, i: uint8x16_t) -> uint8x16_t { let mut r = [0; 16]; let mut k = 0; while k < 16 { let i = i.0[k] as usize; r[k] = if i < 16 { x.0.0[i] } else if i < 32 { x.1.0[i - 16] } else { 0 }; k += 1 } uint8x16_t(r) }
}
#[cfg(all(test, target_arch = "x86_64"))]
#[test]
#[allow(unsafe_code)]
fn processor_agrees() {
    use {crate::wide::cast, std::arch::x86_64::*};
    if crate::wide::tier() < 3 { return }
    let mut state = 1u64; let mut word = || { state ^= state << 13; state ^= state >> 7; state ^= state << 17; state.wrapping_mul(0x2545f4914f6cdd1d) };
    for _ in 0..if cfg!(miri) { 50 } else { 1_000_000 } {
        let mut wide = || cast::<[u8; 32], __m256i>(std::array::from_fn::<_, 4, _>(|_| word().to_le_bytes()).as_flattened().try_into().unwrap()); let (a, b) = (wide(), wide()); let (x, y) = (word(), word());
        // SAFETY: the processor has all of these.
        unsafe {
            use x86::*; let low = |x: __m256i| _mm256_castsi256_si128(x); let same16 = |x: __m128i, y: __m128i| assert!(cast::<_, [u8; 16]>(x) == cast::<_, [u8; 16]>(y)); let same32 = |x: __m256i, y: __m256i| assert!(cast::<_, [u8; 32]>(x) == cast::<_, [u8; 32]>(y));
            same16(_mm_adds_epu8(low(a), low(b)), adds16(low(a), low(b))); same16(_mm_sub_epi8(low(a), low(b)), sub16(low(a), low(b))); same16(_mm_shuffle_epi8(low(a), low(b)), shuffle16(low(a), low(b)));
            same32(_mm256_adds_epu8(a, b), adds32(a, b)); same32(_mm256_shuffle_epi8(a, b), shuffle32(a, b)); same32(_mm256_permutexvar_epi8(a, b), permute32(a, b));
            assert!(_mm_movemask_epi8(low(a)) == signs(low(a)) && _pdep_u64(x, y) == deposit(x, y));
        }
    }
}
#[cfg(all(test, target_arch = "aarch64"))]
#[test]
#[allow(unsafe_code)]
fn processor_agrees() {
    use {crate::wide::cast, std::arch::aarch64 as real}; let mut state = 1u64; let mut word = || { state ^= state << 13; state ^= state >> 7; state ^= state << 17; state.wrapping_mul(0x2545f4914f6cdd1d) };
    for _ in 0..200_000 {
        let mut some = || -> [u8; 16] { cast([word() as u32, word() as u32, word() as u32, word() as u32]) }; let (a, b, i, x) = (some(), some(), some().map(|x| x & 63), word());
        macro_rules! same { ($($f:ident $(::<$k:literal>)? ($($x:expr),*);)*) => { $( assert!(cast::<_, [u8; 16]>(real::$f$(::<$k>)?($($x),*)) == cast::<_, [u8; 16]>(neon::$f$(::<$k>)?($($x),*))); )* } }
        // SAFETY: the processor has all of these.
        unsafe {
            same! { vdupq_n_u32(x as u32); vdupq_n_u64(x); vsetq_lane_u64::<1>(x, cast(a)); vorrq_u32(cast(a), cast(b)); vcltq_u32(cast(a), cast(b)); }
            assert!(real::vgetq_lane_u32::<3>(cast(a)) == neon::vgetq_lane_u32::<3>(cast(a)) && real::vgetq_lane_u64::<0>(cast(a)) == neon::vgetq_lane_u64::<0>(cast(a)) && real::vmaxvq_u32(cast(a)) == neon::vmaxvq_u32(cast(a)));
            assert!(cast::<_, [u8; 16]>(real::vqtbl2q_u8(real::uint8x16x2_t(cast(a), cast(b)), cast(i))) == cast::<_, [u8; 16]>(neon::vqtbl2q_u8(neon::uint8x16x2_t(cast(a), cast(b)), cast(i))));
        }
    }
}
