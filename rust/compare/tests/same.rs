//! Both encoders write the same bytes, both decoders make the same of them and of what is left once they are damaged.
use compare::{Decoder, Encoder, Known};
use izc::{Ending, Entropy, Error, Options};
use std::{fmt::Write, time::{Duration, Instant}};

struct Random(u64);
impl Random {
    fn new(salt: u64) -> Self { Random((setting("SEED", 1) * 1000 + salt).wrapping_mul(0x9e3779b97f4a7c15) | 1) }
    fn below(&mut self, n: usize) -> usize { self.0 ^= self.0 << 13; self.0 ^= self.0 >> 7; self.0 ^= self.0 << 17; (self.0.wrapping_mul(0x2545f4914f6cdd1d) >> 24) as usize % n.max(1) }
    fn one_in(&mut self, n: usize) -> bool { self.below(n) == 0 }
    // Sizes of all magnitudes up to 2^bits.
    fn size(&mut self, bits: usize) -> usize { let b = self.below(bits + 1); self.below(1 << b) }
}
fn setting(name: &str, usual: u64) -> u64 { std::env::var(name).map_or(usual, |x| x.parse().unwrap()) }
fn during(mut f: impl FnMut()) { let (start, most) = (Instant::now(), Duration::from_secs(setting("SECONDS", 3))); while start.elapsed() < most { f() } }

// Pieces of a header and of something like machine code, runs, noise, and copies from any distance.
struct Source { text: Vec<u8>, code: Vec<u8> }
impl Source {
    fn new() -> Self {
        let mut r = Random::new(0); let code = (0..1u32 << 18).flat_map(|i| { let (op, far) = ([0x48, 0x8b, 0x4c, 0x0f, 0xe8, 0x89][r.below(6)], r.one_in(9)); let x = if far { i * 5 } else { 8 * r.size(5) as u32 }; [op, r.size(8) as u8, x as u8, (x >> 8) as u8, (x >> 16) as u8, 0] }).collect();
        Source { text: include_bytes!("../../../include/izc.h").to_vec(), code }
    }
    fn make(&self, r: &mut Random, n: usize) -> Vec<u8> {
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
fn options(r: &mut Random) -> Options {
    Options { level: r.below(16) as i32 - 3, entropy: [Entropy::None, Entropy::Light, Entropy::Full][r.below(3)], window: if r.one_in(2) { 0 } else { 10 + r.below(17) as u32 }, block: if r.one_in(3) { (256 + r.size(20) as u32).min(1 << 20) } else { 0 }, checksum: r.one_in(2), ..Options::default() }
}
fn name(o: &Options, n: usize) -> String { let mut s = String::new(); write!(s, "{n} bytes, level {} {:?} window {} block {} checksum {} dictionary {} threads {}", o.level, o.entropy, o.window, o.block, o.checksum, o.dictionary.is_some(), o.threads).unwrap(); s }
#[track_caller]
fn equal(c: &[u8], rust: &[u8], what: &str) { if c != rust { panic!("{what}: C has {} bytes, Rust {}, the first difference is at {:?}", c.len(), rust.len(), c.iter().zip(rust).position(|(x, y)| x != y)) } }

// Several dictionaries, and encoders and decoders that see them in turns.
fn dictionaries(r: &mut Random, s: &Source) -> Vec<Known> {
    let samples: Vec<Vec<u8>> = (0..400).map(|_| { let n = 20 + r.below(1500); let at = r.below(s.text.len() - n); s.text[at..at + n].to_vec() }).collect(); let samples: Vec<&[u8]> = samples.iter().map(|x| &x[..]).collect();
    let (c, rust) = (compare::train(&samples, 40_000), izc::train(&samples, 40_000)); equal(&c, rust.as_deref().unwrap_or(&[]), "training"); assert!(!c.is_empty());
    let mut all = vec![Known::new(&c)]; for n in [0, 5, 100, 3000, 100_000, 5 << 20] { all.push(Known::new(&s.make(r, n))) } all
}
fn encode(salt: u64, most: usize, dictionary: bool, threads: bool) {
    let (mut r, s) = (Random::new(salt), Source::new()); let known = if dictionary { dictionaries(&mut r, &s) } else { Vec::new() }; let (mut ce, mut re, mut cd, mut rd) = (Encoder::new(), izc::Encoder::new(), Decoder::new(), izc::Decoder::new()); cd.allow(30); rd.allow(30);
    let mut held = (Options::default(), None);
    during(|| {
        let n = r.size(most); let input = s.make(&mut r, n);
        if !dictionary || r.one_in(8) { held.0 = options(&mut r); if threads { held.0.threads = 2 + r.below(3) as u32; held.0.level = held.0.level.min(10) } held.1 = known.get(r.below(known.len())); held.0.dictionary = held.1.map(|d| d.rust.clone()) } let (o, d) = &held;
        let what = name(o, n); let frame = ce.compress(&input, o, *d).unwrap(); let mut mine = Vec::new(); re.compress(&input, &mut mine, o).unwrap(); equal(&frame, &mine, &what);
        cd.set_dictionary(*d); rd.set_dictionary(o.dictionary.clone()); let mut out = vec![1; n]; assert_eq!(rd.decompress(&frame, &mut out), Ok((frame.len(), n)), "{what}"); equal(&input, &out, &what); assert_eq!(cd.decompress(&frame, &mut out), Ok((frame.len(), n)));
    });
}
#[test] fn frames() { encode(1, 20, false, false) }
#[test] fn long_frames() { encode(2, 25, false, false) }
#[test] fn threads() { encode(3, 25, false, true) }
#[test] fn with_dictionaries() { encode(4, 15, true, false) }
#[test] fn longer_with_dictionaries() { encode(5, 23, true, false) }
#[test] fn threads_with_dictionaries() { encode(6, 25, true, true) }

fn stream(salt: u64, most: usize, pieces: usize) {
    let (mut r, s) = (Random::new(salt), Source::new()); let known = dictionaries(&mut r, &s); let (mut ce, mut re, mut cd, mut rd) = (Encoder::new(), izc::Encoder::new(), Decoder::new(), izc::Decoder::new()); cd.allow(30); rd.allow(30);
    during(|| {
        let n = r.size(most); let input = s.make(&mut r, n); let mut o = options(&mut r); let d = if r.one_in(2) { known.get(r.below(known.len())) } else { None }; o.dictionary = d.map(|d| d.rust.clone()); if r.one_in(4) { o.threads = 2; o.level = o.level.min(10) }
        let size = if r.one_in(2) { Some(n as u64) } else { None }; let what = format!("{} sized {}", name(&o, n), size.is_some()); ce.begin(size, &o, d).unwrap(); re.begin_stream(size, &o).unwrap(); let (mut frame, mut rest) = (Vec::new(), &input[..]);
        loop {
            let k = r.size(pieces).min(rest.len()); let ending = if k == rest.len() { Ending::End } else if r.one_in(10) { Ending::Flush } else { Ending::More }; let (mut now, later) = rest.split_at(k); rest = later;
            loop { let (read, out, done) = ce.push(now, ending).unwrap(); let mine = re.push(now, ending).unwrap(); equal(&out, mine.output, &what); assert_eq!((read, done), (mine.read, mine.done), "{what}"); frame.extend(out); now = &now[read..]; if done { break } }
            if ending == Ending::End { break }
        }
        // Then the decoders, at first with the frame as it is.
        cd.set_dictionary(d); rd.set_dictionary(o.dictionary.clone());
        for i in 0..6 {
            let mut p = frame.clone(); if i > 0 { damage(&mut r, &mut p) } let p = p.into_boxed_slice(); let (mut rest, mut out) = (&p[..], Vec::new()); cd.reset(); rd.reset();
            loop {
                let k = r.size(pieces).min(rest.len()); let (a, b) = (cd.push(&rest[..k]), rd.push(&rest[..k])); let (a, b) = match (a, b) { (Ok(a), Ok(b)) => (a, b), (a, b) => { assert!(i > 0 && same(a.as_ref().err(), b.as_ref().err()), "{what}: {:?} {:?}", a.err(), b.err()); break } };
                equal(&a.1, b.output, &what); assert_eq!((a.0, a.2), (b.read, b.done), "{what}"); out.extend_from_slice(b.output); rest = &rest[a.0..]; if a.2 { break } if rest.is_empty() && k == 0 { assert!(i > 0, "{what}"); break }
            }
            if i == 0 { equal(&input, &out, &what) }
        }
    });
}
#[test] fn streams() { stream(7, 19, 14) }
#[test] fn long_streams() { stream(8, 25, 23) }

// Errors in the order of the C library's, after success.
fn same(c: Option<&i32>, rust: Option<&Error>) -> bool { let all = [Error::Corrupt, Error::Truncated, Error::Capacity, Error::Memory, Error::Misuse, Error::Checksum, Error::Dictionary, Error::Newer]; match (c, rust) { (Some(c), Some(r)) => all[*c as usize - 1] == *r, (None, None) => true, _ => false } }
fn damage(r: &mut Random, q: &mut Vec<u8>) {
    for _ in 0..1 + r.size(3) {
        if q.is_empty() { return } let n = q.len(); let most = if r.one_in(2) { n.min(64) } else { n }; let at = r.below(most); let l = r.below(n - at).min(1 + r.below(64));
        match r.below(8) { 0 => q.truncate(at), 1 => q[at] = [0, 255, 1, 128][r.below(4)], 2 => { let from = r.below(n - l + 1); q.copy_within(from..from + l, at) } 3 => { q.drain(at..at + l); } 4 => q.insert(at, r.below(256) as u8), _ => q[at] ^= 1 << r.below(8) }
    }
}
#[test]
fn damaged() {
    let (mut r, s) = (Random::new(9), Source::new()); let known = dictionaries(&mut r, &s); let (mut e, mut cd, mut rd) = (Encoder::new(), Decoder::new(), izc::Decoder::new());
    during(|| {
        let n = r.size(17); let input = s.make(&mut r, n); let mut o = options(&mut r); let d = if r.one_in(5) { known.get(r.below(known.len())) } else { None }; o.dictionary = d.map(|d| d.rust.clone()); let frame = e.compress(&input, &o, d).unwrap(); cd.set_dictionary(d); rd.set_dictionary(o.dictionary.clone());
        for _ in 0..24 {
            // In boxes of their size, so that sanitizers see what is read or written past them.
            let mut p = frame.clone(); damage(&mut r, &mut p); let p = p.into_boxed_slice(); let room = if r.one_in(6) { r.below(2 * n + 2) } else { n }; let (mut x, mut y) = (vec![0; room].into_boxed_slice(), vec![0; room].into_boxed_slice());
            match (cd.decompress(&p, &mut x), rd.decompress(&p, &mut y)) { (Ok(a), Ok(b)) => { assert_eq!(a, b); equal(&x[..a.1], &y[..a.1], &name(&o, n)) } (a, b) => assert!(same(a.as_ref().err(), b.as_ref().err()), "{}: {a:?} {b:?}", name(&o, n)) }
            let (a, b) = (compare::inspect(&p), izc::inspect(&p)); assert!(a.as_ref().ok() == b.as_ref().ok() && same(a.as_ref().err(), b.as_ref().err()), "{a:?} {b:?}");
        }
    });
}
// Calls in any order, with any arguments: whole frames in the middle of a stream, pieces after its end, no reset after an error.
#[test]
fn misused() {
    let (mut r, s) = (Random::new(13), Source::new()); let known = dictionaries(&mut r, &s); let (mut ce, mut re, mut cd, mut rd) = (Encoder::new(), izc::Encoder::new(), Decoder::new(), izc::Decoder::new()); let (mut frame, mut at) = (Vec::new(), 0);
    during(|| {
        let n = r.size(18); let input = s.make(&mut r, n); let (mut o, d) = (options(&mut r), known.get(r.below(2 * known.len()))); o.dictionary = d.map(|d| d.rust.clone());
        match r.below(20) { 0 => o.level = r.below(40) as i32 - 20, 1 => o.window = r.below(40) as u32, 2 => o.block = r.size(22) as u32, _ => {} } if o.window > 26 { o.window += 4 }  // Those in between take too much memory.
        let what = name(&o, n); let size = match r.below(6) { 0 => None, 1 => Some(r.size(63) as u64), 2 => Some(1 << 63), _ => Some(n as u64) };
        match r.below(9) {
            0 => { let a = ce.begin(size, &o, d); assert!(same(a.as_ref().err(), re.begin_stream(size, &o).as_ref().err()), "{what}: {a:?}"); frame.clear(); at = 0 }
            1 => { let mut mine = Vec::new(); let (a, b) = (ce.compress(&input, &o, d), re.compress(&input, &mut mine, &o)); assert!(same(a.as_ref().err(), b.as_ref().err()), "{what}: {a:?} {b:?}"); if let Ok(a) = a { equal(&a, &mine, &what); if r.one_in(2) { (frame, at) = (a, 0) } } }
            2..5 => { let ending = [Ending::More, Ending::More, Ending::Flush, Ending::End][r.below(4)]; let (a, b) = (ce.push(&input, ending), re.push(&input, ending)); assert!(same(a.as_ref().err(), b.as_ref().err()), "{what}: {:?} {:?}", a.err(), b.err()); if let (Ok(a), Ok(b)) = (a, b) { equal(&a.1, b.output, &what); assert_eq!((a.0, a.2), (b.read, b.done)); frame.extend(a.1) } }
            5 => { if r.one_in(2) { cd.reset(); rd.reset(); at = 0 } if r.one_in(3) { cd.set_dictionary(d); rd.set_dictionary(o.dictionary.clone()) } if r.one_in(9) { let w = 10 + r.below(22) as u32; cd.allow(w); rd.allow(w) } }
            6 => { let (mut x, mut y) = (vec![0; n], vec![0; n]); let (a, b) = (cd.decompress(&frame, &mut x), rd.decompress(&frame, &mut y)); assert!(same(a.as_ref().err(), b.as_ref().err()), "{a:?} {b:?}"); if let (Ok(a), Ok(b)) = (a, b) { assert_eq!(a, b); equal(&x[..a.1], &y[..a.1], &what) } }
            _ => { let rest = &frame[at.min(frame.len())..]; let rest = &rest[..r.size(18).min(rest.len())]; let (a, b) = (cd.push(rest), rd.push(rest)); assert!(same(a.as_ref().err(), b.as_ref().err()), "{:?} {:?}", a.err(), b.err()); if let (Ok(a), Ok(b)) = (a, b) { equal(&a.1, b.output, &what); assert_eq!((a.0, a.2), (b.read, b.done)); at += a.0 } }
        }
    });
}
// Past 2 GiB, where positions start over. Takes 7 GB.
#[test] #[ignore]
fn huge() {
    let (mut r, s) = (Random::new(10), Source::new()); let n = (1 << 31) + (9 << 20) + 65; let mut input = s.make(&mut r, 3 << 20); input.resize(n, 7); let more = s.make(&mut r, 12 << 20); input[n - more.len()..].copy_from_slice(&more);
    let (mut ce, mut re, mut rd) = (Encoder::new(), izc::Encoder::new(), izc::Decoder::new());
    for (level, entropy, window, threads) in [(0, Entropy::None, 0, 1), (3, Entropy::None, 0, 4), (6, Entropy::Full, 0, 4), (4, Entropy::None, 28, 1), (7, Entropy::None, 30, 3), (10, Entropy::None, 0, 1), (11, Entropy::None, 0, 1)] {
        let o = Options { level, entropy, window, threads, ..Options::default() }; let what = name(&o, n); let frame = ce.compress(&input, &o, None).unwrap(); let mut mine = Vec::new(); re.compress(&input, &mut mine, &o).unwrap(); equal(&frame, &mine, &what);
        let mut out = vec![0; n]; assert_eq!(rd.decompress(&frame, &mut out), Ok((frame.len(), n))); assert!(input == out, "{what}"); println!("{what}: {}", frame.len());
    }
}
// Streams past 2 GiB, whose history moves all the while. What comes in the end has copies from far back. The last two take 5 GB each, without decoders.
fn huge_stream(level: i32, window: u32, dictionary: bool) {
    let (mut r, s) = (Random::new(12), Source::new()); let known = Known::new(&s.make(&mut r, 5 << 20)); let d = dictionary.then_some(&known); let noise: Vec<u8> = (0..12 << 20).map(|_| r.below(256) as u8).collect(); let mut end = noise.clone();
    for _ in 0..20_000 { let (at, l) = (r.below(noise.len() - 2000), 150 + r.below(900)); end.extend_from_slice(&noise[at..at + l]); end.resize(end.len() + r.below(40), 0) }
    let o = Options { level, window, checksum: true, dictionary: d.map(|d| d.rust.clone()), ..Options::default() }; let (mut ce, mut re, mut cd, mut rd) = (Encoder::new(), izc::Encoder::new(), Decoder::new(), izc::Decoder::new());
    cd.allow(30); rd.allow(30); cd.set_dictionary(d); rd.set_dictionary(o.dictionary.clone()); ce.begin(None, &o, d).unwrap(); re.begin_stream(None, &o).unwrap(); let same = vec![7; 64 << 20];
    for i in 0..36 {
        let (input, ending) = if i < 33 { (&same, Ending::More) } else { (&end, if i < 35 { Ending::Flush } else { Ending::End }) }; let (mut now, mut out, what, decode) = (&input[..], Vec::new(), format!("{} part {i}", name(&o, 0)), window < 30);
        loop {
            let (read, part, done) = ce.push(now, ending).unwrap(); let mine = re.push(now, ending).unwrap(); equal(&part, mine.output, &what); assert_eq!((read, done), (mine.read, mine.done), "{what}"); now = &now[read..]; let mut rest = if decode { &part[..] } else { &[] };
            while !rest.is_empty() { let (a, b) = (cd.push(rest).unwrap(), rd.push(rest).unwrap()); equal(&a.1, b.output, &what); assert_eq!((a.0, a.2), (b.read, b.done), "{what}"); if i > 33 { out.extend_from_slice(b.output) } rest = &rest[a.0..] }
            if done { break }
        }
        assert!(i < 34 || !decode || out == *input, "{what}");
    }
}
#[test] fn huge_stream_far() { huge_stream(-3, 26, true) }
#[test] fn huge_stream_near() { huge_stream(0, 0, true) }
#[test] #[ignore] fn huge_stream_furthest() { huge_stream(-3, 30, false) }
#[test] #[ignore] fn huge_stream_furthest_rows() { huge_stream(5, 30, true) }
// What no file is made of, where some loop may take far longer than usual: MB/s of C, and how much faster Rust is. To be read, as no limit tells
// a slow machine from a slow loop.
#[test] #[ignore]
fn speed() {
    let mut r = Random::new(11); let n = 2 << 20; let block: Vec<u8> = (0..300).map(|_| r.below(256) as u8).collect(); let (mut ce, mut re) = (Encoder::new(), izc::Encoder::new());
    let mut samples = |w: usize| { let mut d: Vec<u8> = Vec::with_capacity(n); for i in 0..n { let x = if i % w == 0 || i % (24 * w) < w { r.below(256) as u8 } else { d[i - w] }; d.push(x) } d }; let (two, three, four) = (samples(2), samples(3), samples(4));
    let mut each = |f: &mut dyn FnMut(usize, &mut Random) -> u8| (0..n).map(|i| f(i, &mut r)).collect::<Vec<u8>>();
    let all = [("one byte", vec![7; n]), ("two bytes", each(&mut |i, _| i as u8 & 1)), ("300 bytes", each(&mut |i, _| block[i % 300])), ("noise", each(&mut |_, r| r.below(256) as u8)), ("bits", each(&mut |_, r| r.below(2) as u8)), ("rare", each(&mut |_, r| if r.one_in(50) { r.below(256) as u8 } else { 0 })),
        ("counter", each(&mut |i, _| (i as u32 / 4).to_le_bytes()[i % 4])), ("samples of 2", two), ("samples of 3", three), ("samples of 4", four), ("izc.h", Source::new().text.into_iter().cycle().take(n).collect())];
    for entropy in [Entropy::None, Entropy::Full] {
        let levels = [-3, 0, 3, 5, 7, 9, 10, 11, 12]; println!("{:<14}{}", format!("{entropy:?}"), levels.map(|l| format!("{l:>13}")).concat());
        for (kind, input) in &all {
            print!("{kind:<14}"); for level in levels {
                let o = Options { level, entropy, ..Options::default() }; let (mut c, mut rust) = (f64::MAX, f64::MAX); let (mut frame, mut mine) = (Vec::new(), Vec::new()); let start = Instant::now();
                while start.elapsed().as_millis() < 60 { let t = Instant::now(); frame = ce.compress(input, &o, None).unwrap(); c = c.min(t.elapsed().as_secs_f64()); mine = Vec::new(); let t = Instant::now(); re.compress(input, &mut mine, &o).unwrap(); rust = rust.min(t.elapsed().as_secs_f64()) }
                equal(&frame, &mine, kind); print!("{:>7.0}{:>+5.0}%", n as f64 / c / 1e6, 100. * (c / rust - 1.))
            }
            println!()
        }
    }
}
