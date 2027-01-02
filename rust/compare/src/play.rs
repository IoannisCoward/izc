//! What both are fed: data, settings, damage, and calls in any order. Every choice is random, or a fuzzer's, which then sees the branches of both.
use crate::{Decoder, Encoder, HEADER, Known, same};
use izc::{Ending, Entropy, Options};
use std::fmt::Write;

/// Choices: those of an input as long as it lasts, then random ones.
pub struct Random { state: u64, given: std::vec::IntoIter<u8> }
impl Random {
    pub fn new(seed: u64) -> Self { Random { state: seed.wrapping_mul(0x9e3779b97f4a7c15) | 1, given: Vec::new().into_iter() } }
    pub fn given(p: &[u8]) -> Self { Random { given: p.to_vec().into_iter(), ..Random::new(1) } }
    pub fn more(&self) -> bool { self.given.len() > 0 }
    pub fn below(&mut self, n: usize) -> usize {
        if self.more() { return self.given.by_ref().take(n.max(2).next_power_of_two().ilog2().div_ceil(8) as usize).fold(0, |x, b| x << 8 | b as usize) % n.max(1) }
        self.state ^= self.state << 13; self.state ^= self.state >> 7; self.state ^= self.state << 17; (self.state.wrapping_mul(0x2545f4914f6cdd1d) >> 24) as usize % n.max(1)
    }
    pub fn one_in(&mut self, n: usize) -> bool { self.below(n) == 0 }
    // Sizes of all magnitudes up to 2^bits.
    pub fn size(&mut self, bits: usize) -> usize { let b = self.below(bits + 1); self.below(1 << b) }
}

// Pieces of a header and of something like machine code, runs, noise, and copies from any distance.
pub struct Source { pub text: Vec<u8>, code: Vec<u8> }
impl Source {
    pub fn new() -> Self {
        let mut r = Random::new(0); let code = (0..1u32 << 18).flat_map(|i| { let (op, far) = ([0x48, 0x8b, 0x4c, 0x0f, 0xe8, 0x89][r.below(6)], r.one_in(9)); let x = if far { i * 5 } else { 8 * r.size(5) as u32 }; [op, r.size(8) as u8, x as u8, (x >> 8) as u8, (x >> 16) as u8, 0] }).collect();
        Source { text: HEADER.as_bytes().to_vec(), code }
    }
    pub fn make(&self, r: &mut Random, n: usize) -> Vec<u8> {
        let mut d = Vec::with_capacity(n);
        while d.len() < n {
            let l = (1 + r.size(18)).min(n - d.len());
            match r.below(8) {
                0 => { let b = r.below(256) as u8; d.resize(d.len() + l, b) }
                1 => for _ in 0..l.min(300) { d.push(r.below(256) as u8) },
                2 if d.len() > 99 && r.one_in(2) => { let w = 2 + r.below(3); for i in 0..l { let x = if i % w == 0 { r.below(256) as u8 } else if i % (24 * w) < w { r.below(256) as u8 } else { d[d.len() - w] }; d.push(x) } }  // Samples take the most commands.
                2 | 3 if !d.is_empty() => { let back = 1 + r.size(27) % d.len(); for _ in 0..l { d.push(d[d.len() - back]) } }
                k => { let s = if k < 6 { &self.text } else { &self.code }; let at = r.below(s.len()); d.extend_from_slice(&s[at..s.len().min(at + l)]) }
            }
        }
        d
    }
}
pub fn options(r: &mut Random) -> Options {
    Options { level: r.below(16) as i32 - 3, entropy: [Entropy::None, Entropy::Light, Entropy::Full][r.below(3)], window: if r.one_in(2) { 0 } else { 10 + r.below(17) as u32 }, block: if r.one_in(3) { (256 + r.size(20) as u32).min(1 << 20) } else { 0 }, checksum: r.one_in(2), dictionary: None, threads: 0 }
}
pub fn name(o: &Options, n: usize) -> String { let mut s = String::new(); write!(s, "{n} bytes, level {} {:?} window {} block {} checksum {} dictionary {} threads {}", o.level, o.entropy, o.window, o.block, o.checksum, o.dictionary.is_some(), o.threads).unwrap(); s }
#[track_caller]
pub fn equal(c: &[u8], rust: &[u8], what: &str) { if c != rust { panic!("{what}: C has {} bytes, Rust {}, the first difference is at {:?}", c.len(), rust.len(), c.iter().zip(rust).position(|(x, y)| x != y)) } }

// Several dictionaries, and encoders and decoders that see them in turns.
pub fn dictionaries(r: &mut Random, s: &Source) -> Vec<Known> {
    let samples: Vec<Vec<u8>> = (0..400).map(|_| { let n = 20 + r.below(1500); let at = r.below(s.text.len() - n); s.text[at..at + n].to_vec() }).collect(); let samples: Vec<&[u8]> = samples.iter().map(|x| &x[..]).collect();
    let (c, rust) = (crate::train(&samples, 40_000), izc::train(&samples, 40_000)); equal(&c, rust.as_deref().unwrap_or(&[]), "training"); assert!(!c.is_empty());
    let mut all = vec![Known::new(&c)]; for n in [0, 5, 100, 3000, 100_000, 5 << 20] { all.push(Known::new(&s.make(r, n))) } all
}
pub fn damage(r: &mut Random, q: &mut Vec<u8>) {
    for _ in 0..1 + r.size(3) {
        if q.is_empty() { return } let n = q.len(); let most = if r.one_in(2) { n.min(64) } else { n }; let at = r.below(most); let l = r.below(n - at).min(1 + r.below(64));
        match r.below(8) { 0 => q.truncate(at), 1 => q[at] = [0, 255, 1, 128][r.below(4)], 2 => { let from = r.below(n - l + 1); q.copy_within(from..from + l, at) } 3 => { q.drain(at..at + l); } 4 => q.insert(at, r.below(256) as u8), _ => q[at] ^= 1 << r.below(8) }
    }
}

/// Encoders and decoders, a frame, and how much of it was pushed.
pub struct Both { ce: Encoder, re: izc::Encoder, cd: Decoder, rd: izc::Decoder, frame: Vec<u8>, at: usize }
impl Default for Both { fn default() -> Self { Both { ce: Encoder::new(), re: izc::Encoder::new(), cd: Decoder::new(), rd: izc::Decoder::new(), frame: Vec::new(), at: 0 } } }
impl Both {
    /// Any call, with any arguments: whole frames in the middle of a stream, pieces after its end, no reset after an error.
    pub fn turn(&mut self, r: &mut Random, s: &Source, known: &[Known]) {
        let Both { ce, re, cd, rd, frame, at } = self; let most = if r.one_in(8) { 21 } else { 17 }; let n = r.size(most); let input = s.make(r, n); let (mut o, d) = (options(r), known.get(r.below(2 * known.len()))); o.dictionary = d.map(|d| d.rust.clone());
        match r.below(20) { 0 => o.level = r.below(40) as i32 - 20, 1 => o.window = r.below(40) as u32, 2 => o.block = r.size(22) as u32, _ => {} } if o.window > 26 { o.window += 4 }  // Those in between take too much memory.
        let what = name(&o, n); let size = match r.below(6) { 0 => None, 1 => Some(r.size(63) as u64), 2 => Some(1 << 63), _ => Some(n as u64) };
        match r.below(12) {
            0 => { same(&ce.begin(size, &o, d), &re.begin_stream(size, &o), &what); frame.clear(); *at = 0 }
            1 => {
                let mut mine = Vec::new(); let (a, b) = (ce.compress(&input, &o, d), re.compress(&input, &mut mine, &o)); same(&a, &b, &what);
                if let Ok(a) = a { equal(&a, &mine, &what); equal(&crate::compress(&input, &o, d).unwrap(), &izc::compress(&input, &o).unwrap(), &what); if r.one_in(2) { (*frame, *at) = (a, 0) } }
            }
            2..5 => { let ending = [Ending::More, Ending::More, Ending::Flush, Ending::End][r.below(4)]; let (a, b) = (ce.push(&input, ending), re.push(&input, ending)); same(&a, &b, &what); if let (Ok(a), Ok(b)) = (a, b) { equal(&a.1, b.output, &what); assert_eq!((a.0, a.2), (b.read, b.done)); frame.extend(a.1) } }
            5 => { if r.one_in(2) { cd.reset(); rd.reset(); *at = 0 } if r.one_in(3) { cd.set_dictionary(d); rd.set_dictionary(o.dictionary.clone()) } if r.one_in(9) { let w = 10 + r.below(22) as u32; cd.allow(w); rd.allow(w) } }
            6 => {
                // In boxes of their size, so that sanitizers see what is read or written past them.
                let p = frame.clone().into_boxed_slice(); let says = izc::inspect(&p).ok().and_then(|i| i.size).map_or(n, |x| x.min(1 << 24) as usize); let room = if r.one_in(2) { says } else { n }; let (mut x, mut y) = (vec![0; room].into_boxed_slice(), vec![0; room].into_boxed_slice());
                let (a, b) = (cd.decompress(&p, &mut x), rd.decompress(&p, &mut y)); same(&a, &b, &what); if let (Ok(a), Ok(b)) = (a, b) { assert_eq!(a, b); equal(&x[..a.1], &y[..a.1], &what) }
                let (a, b) = (crate::inspect(&p), izc::inspect(&p)); same(&a, &b, &what); assert!(a.ok() == b.ok()); if says >= 1 << 24 { return } if let Ok(y) = izc::decompress(&p) { let mut x = vec![0; y.len()]; assert!(crate::decompress(&p, &mut x).is_ok()); equal(&x, &y, &what) }
            }
            7 => damage(r, frame),
            8 => { (*frame, *at) = (input, 0); if r.one_in(2) { let head = [0x184d2a50 + r.below(16) as u32, (n + r.below(3)) as u32]; frame.splice(..0, head.map(u32::to_le_bytes).concat()); } else { frame.splice(..0, *b"IZC\x01"); } }
            _ => { let rest = &frame[(*at).min(frame.len())..]; let rest = &rest[..r.size(18).min(rest.len())].to_vec().into_boxed_slice(); let (a, b) = (cd.push(rest), rd.push(rest)); same(&a, &b, &what); if let (Ok(a), Ok(b)) = (a, b) { equal(&a.1, b.output, &what); assert_eq!((a.0, a.2), (b.read, b.done)); *at += a.0 } }
        }
    }
}
