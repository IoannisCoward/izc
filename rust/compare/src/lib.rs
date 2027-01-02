//! The C library, as far as tests need it.
use std::{ffi::{CStr, c_char, c_void}, ptr::null, sync::Arc};
pub mod play;

pub const HEADER: &str = include_str!("../../../include/izc.h");
/// What the types below are made after.
pub const DECLARED: [&str; 7] = ["typedef enum { IZC_OK, IZC_CORRUPT, IZC_TRUNCATED, IZC_CAPACITY, IZC_MEMORY, IZC_MISUSE, IZC_CHECKSUM, IZC_DICTIONARY, IZC_NEWER } izc_error;", "typedef enum { IZC_NONE, IZC_LIGHT, IZC_FULL } izc_entropy;", "typedef enum { IZC_MORE, IZC_FLUSH, IZC_END } izc_ending;",
    "typedef struct { size_t read, written; izc_error error; } izc_result;", "typedef struct { int level; izc_entropy entropy; uint32_t window, block; bool checksum; const izc_dictionary* dictionary; uint32_t threads; } izc_options;",
    "typedef struct { size_t read, size; const uint8_t* output; bool done; izc_error error; } izc_step;", "typedef struct { uint64_t size; uint32_t window, dictionary, skip; bool checksum; } izc_info;"];

#[repr(C)] pub struct Outcome { read: usize, written: usize, error: i32 }
#[repr(C)] pub struct CStep { read: usize, size: usize, output: *const u8, done: bool, error: i32 }
#[repr(C)] #[derive(Clone, Copy)] struct COptions { level: i32, entropy: i32, window: u32, block: u32, checksum: bool, dictionary: *const c_void, threads: u32 }
#[repr(C)] #[derive(Default)] struct CInfo { size: u64, window: u32, dictionary: u32, skip: u32, checksum: bool }
unsafe extern "C" {
    fn izc_bound(n: usize) -> usize; fn izc_error_text(e: i32) -> *const c_char; fn izc_dictionary_id(d: *const c_void) -> u32;
    fn izc_compress(to: *mut u8, room: usize, p: *const u8, n: usize, o: COptions) -> Outcome; fn izc_decompress(to: *mut u8, room: usize, p: *const u8, n: usize) -> Outcome;
    fn izc_dictionary_new(p: *const u8, n: usize) -> *mut c_void; fn izc_dictionary_free(d: *mut c_void);
    fn izc_train(to: *mut u8, room: usize, samples: *const u8, sizes: *const usize, n: usize) -> usize;
    fn izc_inspect(p: *const u8, n: usize, to: *mut CInfo) -> i32;
    fn izc_encoder_new() -> *mut c_void; fn izc_encoder_free(e: *mut c_void); fn izc_encoder_run(e: *mut c_void, to: *mut u8, room: usize, p: *const u8, n: usize, o: COptions) -> Outcome;
    fn izc_encoder_begin(e: *mut c_void, size: u64, o: COptions) -> i32; fn izc_encoder_push(e: *mut c_void, p: *const u8, n: usize, ending: i32) -> CStep;
    fn izc_decoder_new() -> *mut c_void; fn izc_decoder_free(d: *mut c_void); fn izc_decoder_use(d: *mut c_void, x: *const c_void); fn izc_decoder_run(d: *mut c_void, to: *mut u8, room: usize, p: *const u8, n: usize) -> Outcome;
    fn izc_decoder_reset(d: *mut c_void); fn izc_decoder_allow(d: *mut c_void, window: u32); fn izc_decoder_push(d: *mut c_void, p: *const u8, n: usize) -> CStep;
}
/// A dictionary, for both.
pub struct Known { c: *mut c_void, pub rust: Arc<izc::Dictionary> }
impl Known { pub fn new(p: &[u8]) -> Self { let x = Known { c: unsafe { izc_dictionary_new(p.as_ptr(), p.len()) }, rust: Arc::new(izc::Dictionary::new(p).unwrap()) }; assert_eq!(unsafe { izc_dictionary_id(x.c) }, x.rust.id()); x } }
impl Drop for Known { fn drop(&mut self) { unsafe { izc_dictionary_free(self.c) } } }
fn options(o: &izc::Options, d: Option<&Known>) -> COptions { COptions { level: o.level, entropy: o.entropy as i32, window: o.window, block: o.block, checksum: o.checksum, dictionary: d.map_or(null(), |d| d.c), threads: o.threads } }
unsafe fn part(s: &CStep) -> Vec<u8> { if s.size == 0 { Vec::new() } else { unsafe { std::slice::from_raw_parts(s.output, s.size) }.to_vec() } }
impl Outcome { fn ok(self) -> Result<(usize, usize), i32> { if self.error == 0 { Ok((self.read, self.written)) } else { Err(self.error) } } }
fn written(p: &[u8], f: impl FnOnce(&mut [u8]) -> Outcome) -> Result<Vec<u8>, i32> { let mut v = vec![0; unsafe { izc_bound(p.len()) }]; let n = f(&mut v).ok()?.1; v.truncate(n); Ok(v) }
/// Both succeed, or fail with the same error.
#[track_caller]
pub fn same<A, B>(c: &Result<A, i32>, rust: &Result<B, izc::Error>, what: &str) {
    use izc::Error::*; let number = |e: &izc::Error| match e { Corrupt => 1, Truncated => 2, Capacity => 3, Memory => 4, Misuse => 5, Checksum => 6, Dictionary => 7, Newer => 8 };
    let (c, rust) = (c.as_ref().err(), rust.as_ref().err()); assert!(c.copied() == rust.map(number), "{what}: C says {c:?}, Rust {rust:?}"); if let (Some(c), Some(rust)) = (c, rust) { assert_eq!(unsafe { CStr::from_ptr(izc_error_text(*c)) }.to_str().unwrap(), rust.to_string()) }
}

pub struct Encoder(*mut c_void);
impl Encoder {
    #[allow(clippy::new_without_default)] pub fn new() -> Self { Encoder(unsafe { izc_encoder_new() }) }
    pub fn compress(&mut self, p: &[u8], o: &izc::Options, d: Option<&Known>) -> Result<Vec<u8>, i32> { written(p, |v| unsafe { izc_encoder_run(self.0, v.as_mut_ptr(), v.len(), p.as_ptr(), p.len(), options(o, d)) }) }
    pub fn begin(&mut self, size: Option<u64>, o: &izc::Options, d: Option<&Known>) -> Result<(), i32> { match unsafe { izc_encoder_begin(self.0, size.unwrap_or(u64::MAX), options(o, d)) } { 0 => Ok(()), e => Err(e) } }
    pub fn push(&mut self, p: &[u8], ending: izc::Ending) -> Result<(usize, Vec<u8>, bool), i32> { let s = unsafe { izc_encoder_push(self.0, p.as_ptr(), p.len(), ending as i32) }; if s.error == 0 { Ok((s.read, unsafe { part(&s) }, s.done)) } else { Err(s.error) } }
}
impl Drop for Encoder { fn drop(&mut self) { unsafe { izc_encoder_free(self.0) } } }
pub struct Decoder(*mut c_void);
impl Decoder {
    #[allow(clippy::new_without_default)] pub fn new() -> Self { Decoder(unsafe { izc_decoder_new() }) }
    pub fn set_dictionary(&mut self, d: Option<&Known>) { unsafe { izc_decoder_use(self.0, d.map_or(null(), |d| d.c)) } }
    pub fn allow(&mut self, window: u32) { unsafe { izc_decoder_allow(self.0, window) } }
    pub fn reset(&mut self) { unsafe { izc_decoder_reset(self.0) } }
    pub fn decompress(&mut self, p: &[u8], to: &mut [u8]) -> Result<(usize, usize), i32> { unsafe { izc_decoder_run(self.0, to.as_mut_ptr(), to.len(), p.as_ptr(), p.len()) }.ok() }
    pub fn push(&mut self, p: &[u8]) -> Result<(usize, Vec<u8>, bool), i32> { let s = unsafe { izc_decoder_push(self.0, p.as_ptr(), p.len()) }; if s.error == 0 { Ok((s.read, unsafe { part(&s) }, s.done)) } else { Err(s.error) } }
}
impl Drop for Decoder { fn drop(&mut self) { unsafe { izc_decoder_free(self.0) } } }
pub fn compress(p: &[u8], o: &izc::Options, d: Option<&Known>) -> Result<Vec<u8>, i32> { written(p, |v| unsafe { izc_compress(v.as_mut_ptr(), v.len(), p.as_ptr(), p.len(), options(o, d)) }) }
pub fn decompress(p: &[u8], to: &mut [u8]) -> Result<(usize, usize), i32> { unsafe { izc_decompress(to.as_mut_ptr(), to.len(), p.as_ptr(), p.len()) }.ok() }
pub fn inspect(p: &[u8]) -> Result<izc::Info, i32> { let mut i = CInfo::default(); match unsafe { izc_inspect(p.as_ptr(), p.len(), &mut i) } { 0 => Ok(izc::Info { size: if i.size == u64::MAX { None } else { Some(i.size) }, window: i.window, dictionary: i.dictionary, skip: i.skip, checksum: i.checksum }), e => Err(e) } }
pub fn train(samples: &[&[u8]], room: usize) -> Vec<u8> { let (all, sizes) = (samples.concat(), samples.iter().map(|x| x.len()).collect::<Vec<_>>()); let mut v = vec![0; room]; let n = unsafe { izc_train(v.as_mut_ptr(), room, all.as_ptr(), sizes.as_ptr(), sizes.len()) }; v.truncate(n); v }
