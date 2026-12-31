// What instructions do, for proofs, and a test of that against the processor.
use crate::wide::cast;
pub fn adds16(a: __m128i, b: __m128i) -> __m128i { let (a, b): ([u8; 16], [u8; 16]) = (cast(a), cast(b)); cast::<[u8; 16], _>(std::array::from_fn(|i| a[i].saturating_add(b[i]))) }
pub fn adds32(a: __m256i, b: __m256i) -> __m256i { let (a, b): ([u8; 32], [u8; 32]) = (cast(a), cast(b)); cast::<[u8; 32], _>(std::array::from_fn(|i| a[i].saturating_add(b[i]))) }
pub fn sub16(a: __m128i, b: __m128i) -> __m128i { let (a, b): ([u8; 16], [u8; 16]) = (cast(a), cast(b)); cast::<[u8; 16], _>(std::array::from_fn(|i| a[i].wrapping_sub(b[i]))) }
pub fn shuffle16(x: __m128i, i: __m128i) -> __m128i { let (x, i): ([u8; 16], [u8; 16]) = (cast(x), cast(i)); cast::<[u8; 16], _>(std::array::from_fn(|k| if i[k] > 127 { 0 } else { x[i[k] as usize & 15] })) }
pub fn shuffle32(x: __m256i, i: __m256i) -> __m256i { let (x, i): ([u8; 32], [u8; 32]) = (cast(x), cast(i)); cast::<[u8; 32], _>(std::array::from_fn(|k| if i[k] > 127 { 0 } else { x[k & 16 | i[k] as usize & 15] })) }
pub fn permute32(i: __m256i, x: __m256i) -> __m256i { let (x, i): ([u8; 32], [u8; 32]) = (cast(x), cast(i)); cast::<[u8; 32], _>(std::array::from_fn(|k| x[i[k] as usize & 31])) }
pub fn signs(x: __m128i) -> i32 { let x: [u8; 16] = cast(x); let (mut m, mut i) = (0, 0); while i < 16 { m |= i32::from(x[i] >> 7) << i; i += 1 } m }
pub fn deposit(x: u64, mask: u64) -> u64 { let (mut r, mut k, mut i) = (0, 0, 0); while i < 64 { if mask >> i & 1 != 0 { r |= (x >> k & 1) << i; k += 1 } i += 1 } r }
#[cfg(test)]
#[test]
#[allow(unsafe_code)]
fn processor_agrees() {
    if crate::wide::tier() < 3 { return }
    let mut state = 1u64; let mut word = || { state ^= state << 13; state ^= state >> 7; state ^= state << 17; state.wrapping_mul(0x2545f4914f6cdd1d) };
    for _ in 0..if cfg!(miri) { 50 } else { 1_000_000 } {
        let mut wide = || cast::<[u8; 32], __m256i>(std::array::from_fn::<_, 4, _>(|_| word().to_le_bytes()).as_flattened().try_into().unwrap()); let (a, b) = (wide(), wide()); let (x, y) = (word(), word());
        // SAFETY: the processor has all of these.
        unsafe {
            let low = |x: __m256i| _mm256_castsi256_si128(x); let same16 = |x: __m128i, y: __m128i| assert!(cast::<_, [u8; 16]>(x) == cast::<_, [u8; 16]>(y)); let same32 = |x: __m256i, y: __m256i| assert!(cast::<_, [u8; 32]>(x) == cast::<_, [u8; 32]>(y));
            same16(_mm_adds_epu8(low(a), low(b)), adds16(low(a), low(b))); same16(_mm_sub_epi8(low(a), low(b)), sub16(low(a), low(b))); same16(_mm_shuffle_epi8(low(a), low(b)), shuffle16(low(a), low(b)));
            same32(_mm256_adds_epu8(a, b), adds32(a, b)); same32(_mm256_shuffle_epi8(a, b), shuffle32(a, b)); same32(_mm256_permutexvar_epi8(a, b), permute32(a, b));
            assert!(_mm_movemask_epi8(low(a)) == signs(low(a)) && _pdep_u64(x, y) == deposit(x, y));
        }
    }
}
