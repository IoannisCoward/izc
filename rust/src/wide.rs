//! Vectors, and what a processor has of them. Everything unsafe is here, in the decoder's two inner loops, and in what the encoder knows.
#![cfg_attr(feature = "fast", allow(unsafe_code))]

/// 1 with SSE4.1, 2 with AVX2, 3 with AVX-512, 4 with NEON. For tests, `izc_tier` is the most.
#[cfg(all(target_arch = "x86_64", feature = "fast"))]
pub(crate) fn tier() -> u32 {
    macro_rules! has { ($($x:tt)*) => { $(is_x86_feature_detected!($x))&&* } }
    if cfg!(izc_tier = "0") || !has!("sse4.1" "popcnt") { return 0 }
    if cfg!(izc_tier = "1") || !has!("avx2" "bmi1" "bmi2" "lzcnt") { return 1 }
    if !cfg!(izc_tier = "2") && has!("avx512f" "avx512vl" "avx512bw" "avx512dq" "avx512vbmi" "avx512vbmi2") { 3 } else { 2 }
}
#[cfg(all(target_arch = "aarch64", target_feature = "neon", feature = "fast"))]
pub(crate) const fn tier() -> u32 { const { assert!(cfg!(target_endian = "little")) } 4 }
/// Compiles a function for each tier, with everything that is inlined into it, and picks one when called. Tiers may differ in what they do: the
/// compiler sees to it that this needs no more than they have.
macro_rules! tiers {
    (@ $least:literal $v:vis fn $name:ident $([$($g:tt)*])? ($($a:ident: $t:ty),*) $(-> $r:ty)? { 3 => $three:expr, 2 => $two:expr, 1 => $one:expr, neon => $neon:expr, _ => $any:expr }) => {
        #[cfg_attr(feature = "fast", allow(unsafe_code, unreachable_code))]
        #[allow(clippy::too_many_arguments)]
        $v fn $name $(<$($g)*>)? ($($a: $t),*) $(-> $r)? {
            #[cfg(all(target_arch = "x86_64", feature = "fast"))]
            {
                #[allow(unused_variables)] #[target_feature(enable = "sse4.1,popcnt")] #[inline(never)] fn v2 $(<$($g)*>)? ($($a: $t),*) $(-> $r)? { $one }
                #[target_feature(enable = "popcnt,avx2,bmi1,bmi2,lzcnt")] #[inline(never)] fn v3 $(<$($g)*>)? ($($a: $t),*) $(-> $r)? { $two }
                #[target_feature(enable = "popcnt,avx2,bmi1,bmi2,lzcnt,avx512f,avx512vl,avx512bw,avx512dq,avx512vbmi,avx512vbmi2")] #[inline(never)] fn v4 $(<$($g)*>)? ($($a: $t),*) $(-> $r)? { $three }
                // SAFETY: `tier` has asked the processor for these very features.
                unsafe { match $crate::wide::tier() { 3 => return v4($($a),*), 2 => return v3($($a),*), $least => return v2($($a),*), _ => {} } }
            }
            #[cfg(all(target_arch = "aarch64", target_feature = "neon", feature = "fast"))]
            {
                #[target_feature(enable = "neon")] #[inline(never)] fn neon $(<$($g)*>)? ($($a: $t),*) $(-> $r)? { $neon }
                // SAFETY: all of this is compiled for processors that have it.
                return unsafe { neon($($a),*) }
            }
            $any
        }
    };
    ($v:vis fn $name:ident $([$($g:tt)*])? ($($a:ident: $t:ty),* $(,)?) $(-> $r:ty)? { 3 => $three:expr, 2 => $two:expr, 1 => $one:expr, neon => $neon:expr, _ => $any:expr $(,)? }) => { $crate::wide::tiers!(@ 1 $v fn $name $([$($g)*])? ($($a: $t),*) $(-> $r)? { 3 => $three, 2 => $two, 1 => $one, neon => $neon, _ => $any }); };
    // The lowest vectors gain nothing: no x86-64 is of tier 4.
    ($v:vis fn $name:ident $([$($g:tt)*])? ($($a:ident: $t:ty),* $(,)?) $(-> $r:ty)? { 3 => $three:expr, 2 => $two:expr, neon => $neon:expr, _ => $any:expr $(,)? }) => { $crate::wide::tiers!(@ 4 $v fn $name $([$($g)*])? ($($a: $t),*) $(-> $r)? { 3 => $three, 2 => $two, 1 => unreachable!(), neon => $neon, _ => $any }); };
    ($v:vis fn $name:ident $([$($g:tt)*])? ($($a:ident: $t:ty),* $(,)?) $(-> $r:ty)? { 3 => $three:expr, 2 => $two:expr, _ => $any:expr $(,)? }) => { $crate::wide::tiers!($v fn $name $([$($g)*])? ($($a: $t),*) $(-> $r)? { 3 => $three, 2 => $two, neon => $any, _ => $any }); };
    ($v:vis fn $name:ident $([$($g:tt)*])? ($($a:ident: $t:ty),* $(,)?) $(-> $r:ty)? $body:block) => { $crate::wide::tiers!($v fn $name $([$($g)*])? ($($a: $t),*) $(-> $r)? { 3 => $body, 2 => $body, _ => $body }); };
}
pub(crate) use tiers;

#[cfg(all(any(target_arch = "x86_64", all(target_arch = "aarch64", target_feature = "neon")), feature = "fast"))]
mod plain {
    #[cfg(target_arch = "aarch64")] use std::arch::aarch64::*;
    #[cfg(target_arch = "x86_64")] use std::arch::x86_64::*;
    /// Types without padding, all of whose bits may be anything.
    pub trait Plain: Copy {}
    macro_rules! plain { ($($t:ty)*) => { $(impl Plain for $t {})* } }
    plain!([u32; 4] [u8; 16] [u8; 32] [u8; 64] [i32; 4] [i32; 8] [i32; 16] [u32; 16]);
    #[cfg(target_arch = "x86_64")] plain!(__m128i [__m128i; 2] __m256i __m512i);
    #[cfg(target_arch = "aarch64")] plain!(int32x4_t uint8x16_t [uint8x16_t; 2] [uint8x16_t; 4] uint32x4_t uint64x2_t [u64; 2]);
    #[inline(always)]
    pub fn cast<A: Plain, B: Plain>(x: A) -> B {
        const { assert!(size_of::<A>() == size_of::<B>()) }
        // SAFETY: both are plain, and of one size.
        unsafe { std::mem::transmute_copy(&x) }
    }
}
#[cfg(all(any(target_arch = "x86_64", all(target_arch = "aarch64", target_feature = "neon")), feature = "fast"))]
pub(crate) use plain::cast;
#[cfg(all(any(kani, test), feature = "fast"))] #[allow(unused_imports)] pub(crate) use plain::Plain;

#[inline(always)]
pub(crate) fn prefetch_at(at: *const u8) {
    // SAFETY: every processor has it, and it takes any address.
    #[cfg(all(target_arch = "x86_64", feature = "fast"))]
    unsafe { std::arch::x86_64::_mm_prefetch::<{ std::arch::x86_64::_MM_HINT_T0 }>(at.cast()) }
    #[cfg(all(target_arch = "aarch64", feature = "fast"))]
    unsafe { std::arch::asm!("prfm pldl1keep, [{}]", in(reg) at, options(nostack, readonly, preserves_flags)) }
    #[cfg(not(all(any(target_arch = "x86_64", all(target_arch = "aarch64", target_feature = "neon")), feature = "fast")))]
    let _ = at;
}
#[inline(always)]
pub(crate) fn prefetch<T>(s: &[T], at: usize) { prefetch_at(s.as_ptr().wrapping_add(at).cast()) }

/// N bytes at a place, if they are all there. In these words the compiler needs a single comparison, where a range takes two.
#[inline(always)]
pub(crate) fn piece<const N: usize>(s: &[u8], at: usize) -> Option<&[u8; N]> { let last = s.len().checked_sub(N)?; if at > last { return None } s[at..].first_chunk() }
#[inline(always)]
pub(crate) fn piece_mut<const N: usize>(s: &mut [u8], at: usize) -> Option<&mut [u8; N]> { let last = s.len().checked_sub(N)?; if at > last { return None } s[at..].first_chunk_mut() }

/// Which of 16 bytes are equal.
#[inline(always)]
pub(crate) fn equal16(a: &[u8; 16], b: &[u8; 16]) -> u32 {
    // SAFETY: every x86-64 has SSE2.
    #[cfg(all(target_arch = "x86_64", feature = "fast"))]
    unsafe { use std::arch::x86_64::*; _mm_movemask_epi8(_mm_cmpeq_epi8(cast(*a), cast(*b))) as u32 }
    #[cfg(not(all(target_arch = "x86_64", feature = "fast")))]
    { let mut m = 0; for i in 0..16 { m |= u32::from(a[i] == b[i]) << i } m }
}
/// How many of the first 32 bytes are equal.
#[inline(always)]
pub(crate) fn prefix32(a: &[u8; 32], b: &[u8; 32]) -> u32 {
    // SAFETY: all of this is compiled for processors that have it.
    #[cfg(all(target_arch = "aarch64", target_feature = "neon", feature = "fast"))]
    unsafe {
        use std::arch::aarch64::*; let ([a, c], [b, d]): ([uint8x16_t; 2], [uint8x16_t; 2]) = (cast(*a), cast(*b)); let bit = cast(vdupq_n_u64(0x8040201008040201));
        let x = vpaddq_u8(vbicq_u8(bit, vceqq_u8(a, b)), vbicq_u8(bit, vceqq_u8(c, d))); let x = vpaddq_u8(x, x); (u64::from(vgetq_lane_u32::<0>(cast(vpaddq_u8(x, x)))) | 1 << 32).trailing_zeros()
    }
    #[cfg(not(all(target_arch = "aarch64", target_feature = "neon", feature = "fast")))]
    { let half = |i: usize| equal16(a[i..].first_chunk().unwrap(), b[i..].first_chunk().unwrap()); (!(half(0) | half(16) << 16)).trailing_zeros() }
}
