#![no_main]
use izc::*;
use std::{cell::RefCell, sync::Arc};

thread_local! { static DECODERS: RefCell<(Decoder, Decoder)> = RefCell::new({
    let words = Arc::new(Dictionary::new((0..3000u32).map(|i| (i * i >> 7) as u8 & 63).collect::<Vec<_>>()).unwrap()); let mut both = (Decoder::new(), Decoder::new());
    both.0.set_dictionary(Some(words.clone())); both.1.set_dictionary(Some(words)); both
}) }

// Any input is decoded or refused, and in pieces as it is at once.
libfuzzer_sys::fuzz_target!(|src: &[u8]| DECODERS.with_borrow_mut(|(decoder, streaming)| {
    let Ok(info) = inspect(src) else { return }; if info.window > 27 || info.size.is_some_and(|n| n > 4 << 20) { return }
    let mut out = vec![0; info.size.unwrap_or(1 << 20) as usize]; let whole = decoder.decompress(src, &mut out); if whole == Err(Error::Capacity) { return }
    streaming.reset(); let (mut at, mut parts, piece) = (0, vec![], 1 + 64 * src[src.len() - 1] as usize); let end = whole.map_or(src.len(), |(read, _)| read);
    let done = loop {
        let Ok(step) = streaming.push(&src[at..end.min(at + piece)]) else { break false }; parts.extend_from_slice(step.output); at += step.read;
        if step.done { break true } if at == end && step.output.is_empty() { break false }
    };
    assert!(done == whole.is_ok() && whole.is_ok_and(|(_, n)| parts == out[..n]) == done);
}));
