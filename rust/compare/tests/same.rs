//! Both encoders write the same bytes, both decoders make the same of them and of what is left once they are damaged.
use compare::{Decoder, Encoder, HEADER, Known, play::*, same};
use izc::{Ending, Entropy, Options};
use std::time::{Duration, Instant};

fn setting(name: &str, usual: u64) -> u64 { std::env::var(name).map_or(usual, |x| x.parse().unwrap()) }
fn random(salt: u64) -> Random { Random::new(setting("SEED", 1) * 1000 + salt) }
fn during(mut f: impl FnMut()) { let (start, most) = (Instant::now(), Duration::from_secs(setting("SECONDS", 3))); while start.elapsed() < most { f() } }

fn encode(salt: u64, most: usize, dictionary: bool, threads: bool) {
    let (mut r, s) = (random(salt), Source::new()); let known = if dictionary { dictionaries(&mut r, &s) } else { Vec::new() }; let (mut ce, mut re, mut cd, mut rd) = (Encoder::new(), izc::Encoder::new(), Decoder::new(), izc::Decoder::new()); cd.allow(30); rd.allow(30);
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
    let (mut r, s) = (random(salt), Source::new()); let known = dictionaries(&mut r, &s); let (mut ce, mut re, mut cd, mut rd) = (Encoder::new(), izc::Encoder::new(), Decoder::new(), izc::Decoder::new()); cd.allow(30); rd.allow(30);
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
                let k = r.size(pieces).min(rest.len()); let (a, b) = (cd.push(&rest[..k]), rd.push(&rest[..k])); let (a, b) = match (a, b) { (Ok(a), Ok(b)) => (a, b), (a, b) => { same(&a, &b, &what); assert!(i > 0, "{what}"); break } };
                equal(&a.1, b.output, &what); assert_eq!((a.0, a.2), (b.read, b.done), "{what}"); out.extend_from_slice(b.output); rest = &rest[a.0..]; if a.2 { break } if rest.is_empty() && k == 0 { assert!(i > 0, "{what}"); break }
            }
            if i == 0 { equal(&input, &out, &what) }
        }
    });
}
#[test] fn streams() { stream(7, 19, 14) }
#[test] fn long_streams() { stream(8, 25, 23) }

#[test]
fn damaged() {
    let (mut r, s) = (random(9), Source::new()); let known = dictionaries(&mut r, &s); let (mut e, mut cd, mut rd) = (Encoder::new(), Decoder::new(), izc::Decoder::new());
    during(|| {
        let n = r.size(17); let input = s.make(&mut r, n); let mut o = options(&mut r); let d = if r.one_in(5) { known.get(r.below(known.len())) } else { None }; o.dictionary = d.map(|d| d.rust.clone()); let frame = e.compress(&input, &o, d).unwrap(); cd.set_dictionary(d); rd.set_dictionary(o.dictionary.clone());
        for _ in 0..24 {
            // In boxes of their size, so that sanitizers see what is read or written past them.
            let mut p = frame.clone(); damage(&mut r, &mut p); let p = p.into_boxed_slice(); let room = if r.one_in(6) { r.below(2 * n + 2) } else { n }; let (mut x, mut y) = (vec![0; room].into_boxed_slice(), vec![0; room].into_boxed_slice());
            match (cd.decompress(&p, &mut x), rd.decompress(&p, &mut y)) { (Ok(a), Ok(b)) => { assert_eq!(a, b); equal(&x[..a.1], &y[..a.1], &name(&o, n)) } (a, b) => same(&a, &b, &name(&o, n)) }
            let (a, b) = (compare::inspect(&p), izc::inspect(&p)); same(&a, &b, "inspect"); assert!(a.ok() == b.ok());
        }
    });
}
#[test] fn misused() { let (mut r, s) = (random(13), Source::new()); let (known, mut both) = (dictionaries(&mut r, &s), Both::default()); during(|| both.turn(&mut r, &s, &known)) }
// What C offers is all compared: a new function, option or field fails here until it is.
#[test]
fn complete() {
    let calls = include_str!("../src/lib.rs"); for line in HEADER.lines().filter(|l| l.starts_with("IZC_API") && l.ends_with(';') || l.starts_with("IZC_API") && l.contains(");  //")) { let f = line.split('(').next().unwrap().rsplit([' ', '*']).next().unwrap(); assert!(calls.contains(&format!("fn {f}(")), "{f}") }
    let plain = HEADER.lines().map(|l| l.split("//").next().unwrap().trim()).collect::<Vec<_>>().join(" ").split_whitespace().collect::<Vec<_>>().join(" ");
    for known in compare::DECLARED { assert!(plain.contains(known), "{known}") }
}
// Past 2 GiB, where positions start over. Takes 7 GB.
#[test] #[ignore]
fn huge() {
    let (mut r, s) = (random(10), Source::new()); let n = (1 << 31) + (9 << 20) + 65; let mut input = s.make(&mut r, 3 << 20); input.resize(n, 7); let more = s.make(&mut r, 12 << 20); input[n - more.len()..].copy_from_slice(&more);
    let (mut ce, mut re, mut rd) = (Encoder::new(), izc::Encoder::new(), izc::Decoder::new());
    for (level, entropy, window, threads) in [(0, Entropy::None, 0, 1), (3, Entropy::None, 0, 4), (6, Entropy::Full, 0, 4), (4, Entropy::None, 28, 1), (7, Entropy::None, 30, 3), (10, Entropy::None, 0, 1), (11, Entropy::None, 0, 1)] {
        let o = Options { level, entropy, window, threads, ..Options::default() }; let what = name(&o, n); let frame = ce.compress(&input, &o, None).unwrap(); let mut mine = Vec::new(); re.compress(&input, &mut mine, &o).unwrap(); equal(&frame, &mine, &what);
        let mut out = vec![0; n]; assert_eq!(rd.decompress(&frame, &mut out), Ok((frame.len(), n))); assert!(input == out, "{what}"); println!("{what}: {}", frame.len());
    }
}
// Streams past 2 GiB, whose history moves all the while. What comes in the end has copies from far back. The furthest take 5 GB each, without decoders.
fn huge_stream(level: i32, window: u32, dictionary: bool) {
    let (mut r, s) = (random(12), Source::new()); let known = Known::new(&s.make(&mut r, 5 << 20)); let d = dictionary.then_some(&known); let noise: Vec<u8> = (0..12 << 20).map(|_| r.below(256) as u8).collect(); let mut end = noise.clone();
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
#[test] #[ignore] fn huge_stream_trees() { huge_stream(11, 0, false) }
#[test] #[ignore] fn huge_stream_furthest() { huge_stream(-3, 30, false) }
#[test] #[ignore] fn huge_stream_furthest_rows() { huge_stream(5, 30, true) }
// What no file is made of, where some loop may take far longer than usual: MB/s of C, and how much faster Rust is. To be read, as no limit tells
// a slow machine from a slow loop.
#[test] #[ignore]
fn speed() {
    let mut r = random(11); let n = 2 << 20; let block: Vec<u8> = (0..300).map(|_| r.below(256) as u8).collect(); let (mut ce, mut re) = (Encoder::new(), izc::Encoder::new());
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
