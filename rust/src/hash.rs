//! XXH3 of 64 bits, by Yann Collet, without a seed.
use crate::{load32, load64};

const SECRET: [u8; 192] = [
    0xb8, 0xfe, 0x6c, 0x39, 0x23, 0xa4, 0x4b, 0xbe, 0x7c, 0x01, 0x81, 0x2c, 0xf7, 0x21, 0xad, 0x1c, 0xde, 0xd4, 0x6d, 0xe9, 0x83, 0x90, 0x97, 0xdb, 0x72, 0x40, 0xa4, 0xa4, 0xb7, 0xb3, 0x67, 0x1f,
    0xcb, 0x79, 0xe6, 0x4e, 0xcc, 0xc0, 0xe5, 0x78, 0x82, 0x5a, 0xd0, 0x7d, 0xcc, 0xff, 0x72, 0x21, 0xb8, 0x08, 0x46, 0x74, 0xf7, 0x43, 0x24, 0x8e, 0xe0, 0x35, 0x90, 0xe6, 0x81, 0x3a, 0x26, 0x4c,
    0x3c, 0x28, 0x52, 0xbb, 0x91, 0xc3, 0x00, 0xcb, 0x88, 0xd0, 0x65, 0x8b, 0x1b, 0x53, 0x2e, 0xa3, 0x71, 0x64, 0x48, 0x97, 0xa2, 0x0d, 0xf9, 0x4e, 0x38, 0x19, 0xef, 0x46, 0xa9, 0xde, 0xac, 0xd8,
    0xa8, 0xfa, 0x76, 0x3f, 0xe3, 0x9c, 0x34, 0x3f, 0xf9, 0xdc, 0xbb, 0xc7, 0xc7, 0x0b, 0x4f, 0x1d, 0x8a, 0x51, 0xe0, 0x4b, 0xcd, 0xb4, 0x59, 0x31, 0xc8, 0x9f, 0x7e, 0xc9, 0xd9, 0x78, 0x73, 0x64,
    0xea, 0xc5, 0xac, 0x83, 0x34, 0xd3, 0xeb, 0xc3, 0xc5, 0x81, 0xa0, 0xff, 0xfa, 0x13, 0x63, 0xeb, 0x17, 0x0d, 0xdd, 0x51, 0xb7, 0xf0, 0xda, 0x49, 0xd3, 0x16, 0x55, 0x26, 0x29, 0xd4, 0x68, 0x9e,
    0x2b, 0x16, 0xbe, 0x58, 0x7d, 0x47, 0xa1, 0xfc, 0x8f, 0xf8, 0xb8, 0xd1, 0x7a, 0xd0, 0x31, 0xce, 0x45, 0xcb, 0x3a, 0x8f, 0x95, 0x16, 0x04, 0x28, 0xaf, 0xd7, 0xfb, 0xca, 0xbb, 0x4b, 0x40, 0x7e];
pub(crate) const P1: u64 = 0x9e3779b185ebca87;
const P2: u64 = 0xc2b2ae3d27d4eb4f;
const P3: u64 = 0x165667b19e3779f9;
const P4: u64 = 0x165667919e3779f9;

fn fold(a: u64, b: u64) -> u64 { let x = u128::from(a) * u128::from(b); x as u64 ^ (x >> 64) as u64 }
fn avalanche(h: u64) -> u64 { let h = (h ^ h >> 37).wrapping_mul(P4); h ^ h >> 32 }
fn secret(at: usize) -> u64 { load64(&SECRET, at) }
fn mix(p: &[u8], at: usize, s: usize) -> u64 { fold(load64(p, at) ^ secret(s), load64(p, at + 8) ^ secret(s + 8)) }

#[inline(always)]
fn stripe(sum: &mut [u64; 8], p: &[u8; 64], secret: &[u8; 64]) {
    let word = |s: &[u8; 64], i: usize| u64::from_le_bytes(s[8 * i..8 * i + 8].try_into().unwrap());
    let x: [u64; 8] = std::array::from_fn(|i| word(p, i)); let k: [u64; 8] = std::array::from_fn(|i| x[i] ^ word(secret, i));
    for i in 0..8 { sum[i] = sum[i].wrapping_add(x[i ^ 1]).wrapping_add((k[i] & 0xffffffff) * (k[i] >> 32)) }
}
#[inline(always)]
fn long(p: &[u8]) -> u64 {
    let n = p.len(); let mut sum = [0xc2b2ae3d, P1, P2, P3, 0x85ebca77c2b2ae63, 0x85ebca77, 0x27d4eb2f165667c5, 0x9e3779b1]; let (stripes, _) = p[..n - 1].as_chunks::<64>();
    for batch in stripes.chunks(16) {
        for (s, x) in batch.iter().enumerate() { stripe(&mut sum, x, SECRET[8 * s..][..64].try_into().unwrap()) }
        if batch.len() == 16 { for (i, x) in sum.iter_mut().enumerate() { *x = (*x ^ *x >> 47 ^ secret(128 + 8 * i)).wrapping_mul(0x9e3779b1) } }
    }
    stripe(&mut sum, p.last_chunk().unwrap(), SECRET[121..185].try_into().unwrap());
    avalanche((0..4).fold((n as u64).wrapping_mul(P1), |h, i| h.wrapping_add(fold(sum[2 * i] ^ secret(11 + 16 * i), sum[2 * i + 1] ^ secret(19 + 16 * i)))))
}
crate::wide::tiers!(fn long_any(p: &[u8]) -> u64 { long(p) });

pub(crate) fn hash(p: &[u8]) -> u64 {
    let n = p.len(); let size = (n as u64).wrapping_mul(P1);
    match n {
        241.. => long_any(p),
        129.. => {
            let h = avalanche((0..8).fold(size, |h, i| h.wrapping_add(mix(p, 16 * i, 16 * i))));
            avalanche((8..n / 16).fold(h, |h, i| h.wrapping_add(mix(p, 16 * i, 16 * i - 125))).wrapping_add(mix(p, n - 16, 119)))
        }
        17.. => avalanche((0..=(n - 1) / 32).fold(size, |h, i| h.wrapping_add(mix(p, 16 * i, 32 * i)).wrapping_add(mix(p, n - 16 * (i + 1), 32 * i + 16)))),
        9.. => { let (a, b) = (load64(p, 0) ^ secret(24) ^ secret(32), load64(p, n - 8) ^ secret(40) ^ secret(48)); avalanche((n as u64).wrapping_add(a.swap_bytes()).wrapping_add(b).wrapping_add(fold(a, b))) }
        4.. => {
            let mut h = (u64::from(load32(p, n - 4)) + (u64::from(load32(p, 0)) << 32)) ^ secret(8) ^ secret(16);
            h ^= h.rotate_left(49) ^ h.rotate_left(24); h = h.wrapping_mul(0x9fb21c651e98df25); h ^= (h >> 35) + n as u64; h = h.wrapping_mul(0x9fb21c651e98df25); h ^ h >> 28
        }
        _ => {
            let mut h = if n > 0 { u64::from((u32::from(p[0]) << 16 | u32::from(p[n / 2]) << 24 | u32::from(p[n - 1]) | (n as u32) << 8) ^ load32(&SECRET, 0) ^ load32(&SECRET, 4)) } else { secret(56) ^ secret(64) };
            h = (h ^ h >> 33).wrapping_mul(P2); h = (h ^ h >> 29).wrapping_mul(P3); h ^ h >> 32
        }
    }
}
// Of a frame's blocks, one after another.
pub(crate) fn check(check: u64, p: &[u8]) -> u64 { check.wrapping_add(hash(p)).wrapping_mul(P1) }
