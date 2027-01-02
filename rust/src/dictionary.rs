//! What both sides know beforehand.
use std::sync::LazyLock;
use crate::{Error, Input, hash, huffman::Book, pack};

pub(crate) const TRAINED: [u8; 4] = *b"IZC]";

/// Any bytes, such as an older version or typical content, or what `train` makes of samples.
#[derive(Clone)]
pub struct Dictionary { data: Vec<u8>, content: usize, id: u32, pub(crate) books: Box<[Book; 12]>, pub(crate) codes: Box<[[u32; 256]; 12]> }
impl Dictionary {
    pub fn new(data: impl Into<Vec<u8>>) -> Result<Self, Error> {
        let data = data.into(); let (mut books, mut content) = (Box::<[Book; 12]>::default(), 0);
        // One that was trained has code tables before its content; a stream without one has 255 there.
        if data.len() > 4 && data.starts_with(&TRAINED) {
            let mut from = Input(&data[4..]); for b in books.iter_mut() { if from.0.first() == Some(&255) { from.byte()?; } else { b.read(&mut from)? } } content = data.len() - from.0.len();
        }
        let id = ((hash::hash(&data) >> 32) as u32).max(1); let codes = Box::new(std::array::from_fn(|k| pack::codes(&books[k].lengths))); Ok(Dictionary { data, content, id, books, codes })
    }
    pub fn id(&self) -> u32 { self.id }
    pub(crate) fn content(&self) -> &[u8] { &self.data[self.content..] }
}

// What every small frame starts with, as a trained dictionary without content: tables for classes, for tokens of all classes but one, and for
// the high bytes of far codes. Too few of these come to pay for tables of their own.
pub(crate) static COMMON: LazyLock<Dictionary> = LazyLock::new(|| Dictionary::new([&TRAINED, &TABLES[..]].concat()).unwrap());
const TABLES: [u8; 349] = [
    132, 102, 185, 170, 166, 119, 150, 119, 185, 186, 14, 185, 186, 186, 187, 166, 118, 187, 186, 183, 135, 183, 120, 166, 103, 186, 187, 183, 120,
    183, 103, 185, 185, 14, 186, 126, 186, 94, 185, 186, 14, 186, 185, 14, 186, 94, 186, 187, 106, 122, 168, 171, 107, 107, 119, 139, 183, 62, 186,
    186, 14, 167, 134, 187, 186, 167, 118, 184, 119, 184, 119, 187, 171, 184, 103, 183, 103, 166, 119, 187, 171, 183, 119, 182, 103, 186, 110, 186,
    170, 184, 120, 187, 187, 184, 119, 183, 103, 183, 103, 187, 171, 183, 103, 166, 70, 178, 62, 185, 254, 43, 187, 103, 102, 119, 136, 136, 153, 153,
    170, 154, 170, 171, 171, 235, 115, 137, 136, 170, 170, 235, 191, 187, 169, 153, 186, 254, 235, 146, 171, 186, 254, 235, 163, 171, 186, 254, 235,
    163, 171, 171, 235, 191, 14, 178, 186, 170, 235, 191, 30, 255, 155, 153, 69, 85, 85, 102, 118, 14, 232, 112, 136, 152, 14, 187, 186, 85, 86, 118,
    119, 136, 136, 233, 161, 169, 169, 186, 62, 102, 117, 119, 136, 233, 161, 30, 171, 235, 101, 118, 119, 136, 152, 153, 154, 234, 176, 158, 103,
    119, 136, 152, 153, 169, 46, 235, 121, 118, 135, 152, 153, 169, 30, 235, 123, 118, 136, 152, 153, 170, 186, 186, 222, 119, 136, 153, 153, 170,
    186, 171, 235, 9, 155, 153, 73, 68, 85, 102, 102, 231, 128, 62, 233, 176, 14, 85, 102, 119, 135, 136, 152, 30, 154, 234, 176, 62, 85, 118, 135,
    136, 153, 153, 234, 178, 142, 101, 119, 136, 152, 169, 169, 30, 235, 106, 119, 136, 152, 153, 170, 186, 170, 186, 190, 118, 135, 152, 153, 170,
    186, 171, 171, 235, 107, 135, 152, 153, 170, 186, 254, 187, 118, 136, 153, 170, 186, 222, 255, 255, 235, 191, 254, 235, 191, 254, 235, 191, 254,
    235, 191, 254, 235, 191, 254, 235, 162, 62, 233, 133, 46, 231, 99, 30, 85, 85, 68, 52, 178, 255, 255, 255, 255];
