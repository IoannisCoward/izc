//! Recent positions by five-byte prefix, for levels 5 to 10.
use super::{known, known_mut, must};
use crate::{hash::P1, wide::{equal16, prefetch}};
use std::hint::select_unpredictable;
#[cfg(kani)]
mod proofs;

// A cache line: twelve recent positions of a five-byte prefix, modulo the greatest window, with a tag for the bytes that follow the prefix on
// top. Of the candidates only the nearest and those that match seven bytes are worth a visit, so most cost no cache miss.
#[derive(Clone, Copy, Default)]
#[repr(C, align(64))]
pub(crate) struct Row { position: [u32; 12], tag: [u8; 12], newest: u32 }
/// A tag for the same five bytes as a row's, and one for the two that follow.
#[derive(Clone, Copy)]
pub(crate) struct Place { tag: u8, next: u8 }
/// Two to the power of 64 - shift rows, at least two.
pub(crate) struct Rows<'r> { rows: &'r mut [Row], shift: u32 }
impl<'r> Rows<'r> {
    #[inline(always)] pub fn new(rows: &'r mut [Row]) -> Self { let bits = rows.len().trailing_zeros(); must!(bits > 0 && bits < 32 && rows.len() == 1 << bits); Rows { rows, shift: 64 - bits } }
    #[inline(always)] fn at(&self, h: u64, side: bool) -> usize { (h >> self.shift) as usize ^ usize::from(side) }
    pub fn index(&self, key: u64, side: bool) -> usize { self.at((key << 24).wrapping_mul(P1), side) }
    #[inline(always)] pub fn prefetch(&self, key: u64, side: bool) { prefetch(self.rows, self.at((key << 24).wrapping_mul(P1), side)) }
    #[inline(always)] pub fn row(&mut self, key: u64, side: bool) -> (&mut Row, Place) {
        let h = (key << 24).wrapping_mul(P1); let i = self.at(h, side); (known_mut(self.rows, i), Place { tag: (h >> (self.shift - 8)) as u8, next: (((key >> 40) as u32 & 0xffff).wrapping_mul(0x9e3779b1) >> 24) as u8 })
    }
}
/// How a tier looks up a row.
pub(crate) trait Look: Fn(&Row, Place, usize, &mut [u32; 16]) -> usize + Copy {}
impl<T: Fn(&Row, Place, usize, &mut [u32; 16]) -> usize + Copy> Look for T {}
impl Row {
    // Bits make no row: its newest is less than twelve.
    #[cfg(all(any(target_arch = "x86_64", target_arch = "aarch64"), feature = "fast"))] #[inline(always)] fn bits(self) -> [u32; 16] { unsafe { std::mem::transmute(self) } }
    #[inline(always)]
    pub fn store(&mut self, at: Place, p: usize, least: u32) {
        // An equal prefix too close to copy from would only displace a usable one. Selects: tags are unpredictable.
        let (p, newest) = (p as u32, self.newest); let old = *known(&self.position, newest as usize); let then = if newest > 0 { newest - 1 } else { 11 }; let close = (*known(&self.tag, newest as usize) == at.tag) & (p.wrapping_sub(old) & 0xffffff < least);
        let to = select_unpredictable(close, newest, then); self.newest = to; *known_mut(&mut self.position, to as usize) = select_unpredictable(close, old, p & 0xffffff | u32::from(at.next) << 24); *known_mut(&mut self.tag, to as usize) = at.tag;
    }
    // For each group of bits set, by age.
    #[inline(always)]
    fn offsets<const BITS: u32>(&self, mut m: u64, p: usize, found: &mut [u32; 16]) -> usize {
        must!(m >> (12 * BITS) == 0); let mut n = 0;
        while m != 0 { let i = self.newest + m.trailing_zeros() / BITS; found[n & 15] = (p as u32).wrapping_sub(*known(&self.position, (if i < 12 { i } else { i - 12 }) as usize)) & 0xffffff; n += 1; m &= m - 1 } n
    }
    /// Returns how many offsets of candidates it wrote, nearest first.
    #[inline(always)]
    pub fn find(&self, at: Place, p: usize, found: &mut [u32; 16]) -> usize {
        let first = self.newest; let mut tag = [0; 16]; tag[..12].copy_from_slice(&self.tag); let next = std::array::from_fn(|i| if i < 12 { (self.position[i] >> 24) as u8 } else { 0 });
        let (mut tags, mut nexts) = (equal16(&tag, &[at.tag; 16]) & 0xfff, equal16(&next, &[at.next; 16]) & 0xfff);
        tags = (tags >> first | tags << (12 - first)) & 0xfff; nexts = nexts >> first | nexts << (12 - first); let m = tags & (nexts | tags & tags.wrapping_neg()); self.offsets::<1>(u64::from(m), p, found)
    }
    #[cfg(all(target_arch = "aarch64", target_feature = "neon", feature = "fast"))]
    #[target_feature(enable = "neon")] #[inline]
    pub fn find_in_order(&self, at: Place, p: usize, found: &mut [u32; 16]) -> usize {
        use {crate::wide::cast, std::arch::aarch64::*};
        // Newest first, with four mask bits for each.
        let mask = |x: uint8x16_t| vget_lane_u64::<0>(vreinterpret_u64_u8(vshrn_n_u16::<4>(vreinterpretq_u16_u8(x)))); let [a, b, c, tags]: [uint8x16_t; 4] = cast(self.bits()); let first = self.newest;
        let k = vaddq_u8(vdupq_n_u8(first as u8), cast(std::array::from_fn::<u8, 16, _>(|i| if i < 12 { i as u8 } else { 0 }))); let from = vminq_u8(k, vsubq_u8(k, vdupq_n_u8(12)));
        let m = mask(vceqq_u8(vqtbl1q_u8(tags, from), vdupq_n_u8(at.tag))) & 0x111111111111; let m = m & (mask(vceqq_u8(vqtbl3q_u8(uint8x16x3_t(a, b, c), vorrq_u8(vshlq_n_u8::<2>(from), vdupq_n_u8(3))), vdupq_n_u8(at.next))) | m & m.wrapping_neg());
        self.offsets::<4>(m, p, found)
    }
    #[cfg(all(target_arch = "x86_64", feature = "fast"))]
    #[target_feature(enable = "avx512f,avx512vl,avx512bw,popcnt")] #[inline]
    pub fn find_at_once(&self, at: Place, p: usize, found: &mut [u32; 16]) -> usize {
        use {crate::wide::cast, std::arch::x86_64::*};
        let row = cast(self.bits()); let first = self.newest; let k = _mm512_add_epi32(_mm512_set1_epi32(first as i32), cast::<[i32; 16], _>(std::array::from_fn(|i| i as i32)));
        let tags = _mm_cmpeq_epi8_mask(_mm512_extracti32x4_epi32::<3>(row), _mm_set1_epi8(at.tag as i8)) as u32 & 0xfff; let m = (tags >> first | tags << (12 - first)) & 0xfff;
        let q = _mm512_permutexvar_epi32(_mm512_min_epu32(k, _mm512_sub_epi32(k, _mm512_set1_epi32(12))), row); let hits = m & (u32::from(_mm512_cmpeq_epi32_mask(_mm512_srli_epi32::<24>(q), _mm512_set1_epi32(at.next.into()))) | m & m.wrapping_neg());
        *found = cast(_mm512_maskz_compress_epi32(hits as u16, _mm512_and_si512(_mm512_sub_epi32(_mm512_set1_epi32(p as i32), q), _mm512_set1_epi32(0xffffff)))); hits.count_ones() as usize
    }
}
