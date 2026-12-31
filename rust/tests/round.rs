// Short and various, so that Miri can run it: cargo +nightly miri test
use izc::*;

fn random(state: &mut u64) -> usize { *state ^= *state << 13; *state ^= *state >> 7; *state ^= *state << 17; (state.wrapping_mul(0x2545f4914f6cdd1d) >> 33) as usize }
fn data(n: usize, r: &mut u64) -> Vec<u8> {
    let mut d = Vec::with_capacity(n + 300);
    while d.len() < n { let l = 1 + random(r) % 40; if d.is_empty() || random(r) % 3 == 0 { for _ in 0..l { d.push(b'a' + (random(r) % 20) as u8) } } else { let back = 1 + random(r) % if random(r) % 2 == 0 { d.len() } else { d.len().min(40) }; for _ in 0..l { d.push(d[d.len() - back]) } } }
    d.truncate(n); d
}

#[test]
fn round() {
    let r = &mut 88172645463325252; let (mut encoder, mut decoder) = (Encoder::new(), Decoder::new());
    for i in 0..if cfg!(miri) { 40 } else { 20_000 } {
        let d = data([0, 1, 40, 300, 1500, 6000][random(r) % 6], r); let o = Options { level: random(r) as i32 % 13, entropy: [Entropy::None, Entropy::Light, Entropy::Full][random(r) % 3], window: if random(r) % 2 == 0 { 0 } else { 17 }, checksum: random(r) % 2 == 0, ..Default::default() };
        let mut packed = vec![]; encoder.compress(&d, &mut packed, &o).unwrap(); let mut out = vec![0; d.len()]; assert_eq!(decoder.decompress(&packed, &mut out), Ok((packed.len(), d.len())), "{i}"); assert!(out == d);
        // Damaged, it is refused or decoded, and in pieces it is the same.
        let mut bad = packed.clone(); for _ in 0..1 + random(r) % 3 { let at = random(r) % bad.len(); bad[at] = random(r) as u8 }
        for frame in [&packed, &bad] {
            let whole = decoder.decompress(frame, &mut out).map(|(_, n)| out[..n].to_vec()); decoder.reset(); let (mut at, mut parts) = (0, vec![]);
            let pieces = loop { let end = frame.len().min(at + 1 + random(r) % 2000); match decoder.push(&frame[at..end]) { Err(e) => break Err(e), Ok(step) => { parts.extend_from_slice(step.output); at += step.read; if step.done { break Ok(parts) } if at == frame.len() && step.output.is_empty() { break Err(Error::Truncated) } } } };
            if let Ok(whole) = whole { assert!(pieces == Ok(whole) || pieces == Err(Error::Memory), "{i}") }  // Streams refuse the largest windows.
        }
    }
}

// A few bytes that claim to be 2^62 are refused, not believed.
#[test]
fn claims() { let mut frame = vec![b'I', b'Z', b'C', 1, 32 | 10]; frame.extend([0x80; 8]); frame.extend([0x40, 0]); assert_eq!(decompress(&frame), Err(Error::Truncated)); }

// Frames to skip, of which some are empty.
#[test]
fn skips() { for n in [0, 5] { let mut frame = vec![0x51, 0x2a, 0x4d, 0x18, n, 0, 0, 0]; frame.resize(9 + n as usize, 9); assert_eq!(Decoder::new().decompress(&frame, &mut []), Ok((8 + n as usize, 0))); } }
