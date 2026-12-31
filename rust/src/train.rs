//! Making dictionaries of samples.
use std::sync::Arc;
use crate::{dictionary::{Dictionary, TRAINED}, encode::{Encoder, Entropy, Options, Part}, hash::P1, load64, pack::{Code, nibbles}};

const GRAM: usize = 8;
const GRAMS: usize = 1 << 20;
const TABLES: usize = 4 + 12 * 129;
fn gram(p: &[u8], at: usize) -> usize { (load64(p, at).wrapping_mul(P1) >> 44) as usize }

// Content is made of segments of the samples, each the best of its stretch, by how many samples have its strings of eight bytes. What one covers
// counts for nothing in the next. The best come last, where offsets are short.
fn choose(src: &[u8], room: usize, seen: &[u32], length: usize) -> Vec<u8> {
    let stretch = src.len() / (room / length).max(1); if stretch < length + GRAM { return Vec::new() }
    let (mut left, mut inside, mut segments) = (seen.to_vec(), vec![0u16; GRAMS], Vec::new());
    for s in 0..(room / length).max(1) {
        let (from, to) = (s * stretch, (s + 1) * stretch - GRAM); let (mut best, mut score, mut tail) = ((0, 0), 0u64, from);
        for p in from..to {
            let g = gram(src, p); if inside[g] == 0 { score += u64::from(left[g]) } inside[g] += 1;
            if p - tail > length - GRAM { let h = gram(src, tail); tail += 1; inside[h] -= 1; if inside[h] == 0 { score -= u64::from(left[h]) } }
            if score > best.0 { best = (score, tail) }
        }
        for p in tail..to { inside[gram(src, p)] = 0 } if best.0 == 0 { continue }
        for p in best.1..=best.1 + length - GRAM { left[gram(src, p)] = 0 } segments.push(best);
    }
    segments.sort_by_key(|x| x.0); segments.iter().flat_map(|x| &src[x.1..x.1 + length]).copied().collect()
}
// How small every `step`th sample gets with the dictionary.
fn attempt(e: &mut Encoder, d: Dictionary, samples: &[&[u8]], step: usize) -> usize {
    let o = Options { entropy: Entropy::Full, dictionary: Some(Arc::new(d)), ..Options::default() }; let mut out = Vec::new(); samples.iter().step_by(step).map(|x| { out.clear(); e.compress(x, &mut out, &o).unwrap(); out.len() }).sum()
}
/// Makes a dictionary of up to `room` bytes for data like the samples, or none if it could not. Around 100 KB serve best, from a hundred times as
/// much in samples.
pub fn train(samples: &[&[u8]], room: usize) -> Option<Vec<u8>> {
    let src = samples.concat(); if room < TABLES + 256 || src.len() < 1024 { return None } let room = room - TABLES; let mut e = Encoder::new();
    // A string that only one sample has is no use to others.
    let (mut seen, mut last) = (vec![0; GRAMS], vec![usize::MAX; GRAMS]); for (i, x) in samples.iter().enumerate() { for k in 0..(x.len() + 1).saturating_sub(GRAM) { let g = gram(x, k); if last[g] != i { seen[g] += u32::from(last[g] != usize::MAX); last[g] = i } } }
    let (_, best) = (5..12).filter_map(|b| { let c = choose(&src, room, &seen, 1 << b); if c.is_empty() { return None } Some((attempt(&mut e, Dictionary::new(&c[..]).ok()?, samples, 1 + samples.len() / 1000), c)) }).min_by_key(|x| x.0)?;
    e.tally = Some(Box::new(std::array::from_fn(|_| Part::new(&[], 0.)))); attempt(&mut e, Dictionary::new(&best[..]).ok()?, samples, 1 + samples.len() / 10000); let mut out = TRAINED.to_vec();
    for p in e.tally.unwrap().iter() { let c = Code::plan(&p.count); if c.used < 2 { out.push(255) } else { out.extend(nibbles(&c.lengths).chunks(2).map(|x| x[0] | x.get(1).unwrap_or(&0) << 4)) } } out.extend(best); Some(out)
}
