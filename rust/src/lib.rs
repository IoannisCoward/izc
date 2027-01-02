//! IZC (IZ compression), built for decompression.
#![cfg_attr(not(feature = "fast"), forbid(unsafe_code))]
#![deny(unsafe_code)]
#![cfg_attr(kani, feature(stmt_expr_attributes, proc_macro_hygiene))]

mod decode;
mod dictionary;
mod encode;
mod find;
mod hash;
mod huffman;
mod kernel;
mod known;
mod optimal;
mod pack;
mod tables;
mod train;
mod wide;

pub use decode::{Decoder, decompress};
pub use dictionary::Dictionary;
pub use train::train;
pub use encode::{Encoder, Ending, Entropy, Options, compress};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error { Corrupt, Truncated, Capacity, Memory, Misuse, Checksum, Dictionary, Newer }
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(match self {
            Error::Corrupt => "corrupt input", Error::Truncated => "input ends too early", Error::Capacity => "output does not fit", Error::Memory => "out of memory", Error::Misuse => "invalid arguments, or no reset after an error",
            Error::Checksum => "checksum does not match", Error::Dictionary => "needs another dictionary", Error::Newer => "needs a newer version of IZC",
        })
    }
}
impl std::error::Error for Error {}

/// What a call for a part of a stream did. Output is valid until the next one.
#[derive(Clone, Copy, Debug)]
pub struct Step<'a> { pub read: usize, pub output: &'a [u8], pub done: bool }

pub(crate) const BLOCK: usize = 1 << 20;
pub(crate) const CODES: u32 = 0xffffff;
// Classes of commands, modes of blocks, and layouts: where a command's literal count is, in a short or a long token, or unpacked from an entropy
// block's, whose literals may be differences.
pub(crate) const REP1: u8 = 1;
pub(crate) const NEAR: u8 = 2;
pub(crate) const RAW: u32 = 0;
pub(crate) const REPEAT: u32 = 1;
pub(crate) const LZ: u32 = 2;
pub(crate) const SHORT: u32 = 0;
pub(crate) const LONG: u32 = 1;
pub(crate) const UNPACKED: u32 = 2;
pub(crate) const SUBTRACTED: u32 = 3;

// Small frames have windows of up to 64 KiB and no dictionary. There offsets take a byte less and start at 1, not 32. Offsets are stored as the
// bias minus the offset.
pub(crate) const fn least(small: bool) -> u32 { if small { 1 } else { 32 } }
pub(crate) const fn bias(small: bool) -> u32 { CODES + least(small) }
pub(crate) const fn near_bytes(small: bool) -> usize { if small { 1 } else { 2 } }

/// What the header of a frame says. Skippable frames decode to nothing and hold `skip` bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Info { pub size: Option<u64>, pub window: u32, pub dictionary: u32, pub skip: u32, pub checksum: bool }

#[derive(Clone, Copy, Default)]
pub(crate) struct Block { pub mode: u32, pub bytes: usize, pub payload: usize, pub commands: usize, pub distance: usize, pub layout: u32 }
pub(crate) enum Next { Block, Restart, End }

#[derive(Clone, Copy)]
pub(crate) struct Input<'a>(pub &'a [u8]);
impl<'a> Input<'a> {
    #[inline(always)]
    pub fn take(&mut self, n: usize) -> Result<&'a [u8], Error> { let (a, b) = self.0.split_at_checked(n).ok_or(Error::Truncated)?; self.0 = b; Ok(a) }
    pub fn byte(&mut self) -> Result<u8, Error> { Ok(self.take(1)?[0]) }
    pub fn word(&mut self) -> Result<u32, Error> { Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap())) }
    #[inline]
    pub fn varint(&mut self) -> Result<u64, Error> {
        let mut x = 0;
        for shift in (0..63).step_by(7) {
            let b = self.byte()?; x |= u64::from(b & 127) << shift;
            if b < 128 { return if b != 0 || shift == 0 { Ok(x) } else { Err(Error::Corrupt) } }
        }
        Err(Error::Corrupt)
    }
    pub fn frame(&mut self) -> Result<Info, Error> {
        let magic = self.word()?; if magic & !15 == 0x184d2a50 { return Ok(Info { size: Some(0), skip: self.word()?, ..Info::default() }) }
        if magic & CODES != 0x435a49 || magic >> 24 == 0 { return Err(Error::Corrupt) }
        if magic >> 24 > 1 { return Err(Error::Newer) }
        let h = self.byte()?; let window = u32::from(h & 31) + 10; if window > 31 { return Err(Error::Newer) }
        let size = if h & 32 != 0 { Some(self.varint()?) } else { None }; let dictionary = if h & 128 != 0 { self.word()? } else { 0 };
        if h & 128 != 0 && dictionary == 0 { return Err(Error::Corrupt) }
        Ok(Info { size, window, dictionary, skip: 0, checksum: h & 64 != 0 })
    }
    /// `left` is what the frame still needs, if it says.
    #[inline(always)]  // The caller would wait for the parts of its result.
    // Not by value: an error would share its bytes with a field, which was then written in parts, and read only once all stores before it are done.
    pub fn block(&mut self, left: Option<u64>, window: u32, b: &mut Block) -> Result<Next, Error> {
        let x = self.varint()?; if x == 0 && left.is_none() { return Ok(Next::End) }
        if x == 1 { return Ok(Next::Restart) }
        if x == 2 || x == 3 { return Err(Error::Newer) }
        let bytes = x >> 2; if bytes == 0 || bytes > left.unwrap_or(u64::MAX) || bytes > largest(window) as u64 { return Err(Error::Corrupt) }
        *b = Block { mode: x as u32 & 3, bytes: bytes as usize, payload: 0, commands: 0, distance: 0, layout: 0 };
        match b.mode {
            RAW => b.payload = b.bytes,
            REPEAT => { let d = self.varint()?; if d == 0 || d > 1 << window { return Err(Error::Corrupt) } b.distance = d as usize }
            _ => {
                let (y, z) = (self.varint()?, self.varint()?); if y > 2 * BLOCK as u64 || z / 2 > bytes { return Err(Error::Corrupt) }
                b.payload = y as usize; b.commands = z as usize / 2; b.layout = 2 * (b.mode - LZ) + (z as u32 & 1);
            }
        }
        Ok(Next::Block)
    }
}
// No block is larger than the history or, where that is short, 2^17 bytes.
pub(crate) fn largest(window: u32) -> usize { 1 << window.clamp(17, 20) }

pub fn inspect(src: &[u8]) -> Result<Info, Error> { Input(src).frame() }

#[inline(always)] pub(crate) fn load32(s: &[u8], at: usize) -> u32 { u32::from_le_bytes(*wide::piece(s, at).unwrap()) }
#[inline(always)] pub(crate) fn load64(s: &[u8], at: usize) -> u64 { u64::from_le_bytes(*wide::piece(s, at).unwrap()) }
impl Input<'_> {
    // Where in `all`, which this is a part of, it starts.
    pub fn offset(&self, all: &[u8]) -> usize { self.0.as_ptr().addr() - all.as_ptr().addr() }
}
