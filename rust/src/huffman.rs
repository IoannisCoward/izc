//! Huffman codes of up to eleven bits, in twelve lanes.
use crate::{Error, Input, wide::{piece, tiers}};

pub(crate) const LANES: usize = 12;
pub(crate) const BITS: u32 = 11;
pub(crate) const SLACK: usize = 72;

pub(crate) fn reverse(x: u32, n: u32) -> u32 { x.reverse_bits() >> (32 - n) }

// A stream's code. An entry of its table, which has 512 if no code is longer than nine bits, holds a symbol above its code length.
#[derive(Clone)]
pub(crate) struct Book { pub lengths: [u8; 256], pub longest: usize, table: [u16; 1 << BITS] }
impl Default for Book { fn default() -> Self { Book { lengths: [0; 256], longest: 0, table: [0; 1 << BITS] } } }
impl Book {
    // Code lengths are nibbles; 12 and 13 run absent symbols (3-18, 19-274), 14 repeats the previous length (4-19).
    pub fn read(&mut self, from: &mut Input) -> Result<(), Error> {
        let mut held = None; let mut nibble = || -> Result<usize, Error> { if let Some(x) = held.take() { return Ok(x) } let b = from.byte()? as usize; held = Some(b >> 4); Ok(b & 15) };
        let (mut s, mut count) = (0, [0; 16]);
        while s < 256 {
            let (mut x, mut run) = (nibble()?, 1);
            match x { 12 => { run = 3 + nibble()?; x = 0 } 13 => { run = 19 + nibble()?; run += nibble()? << 4; x = 0 } 14 if s > 0 => { run = 4 + nibble()?; x = self.lengths[s - 1] as usize } _ => {} }
            if x > BITS as usize || run > 256 - s { return Err(Error::Corrupt) }
            count[x] += run; self.lengths[s..s + run].fill(x as u8); s += run;
        }
        if (1..=BITS).map(|l| count[l as usize] << (BITS - l)).sum::<usize>() != 1 << BITS { return Err(Error::Corrupt) }
        // Symbols in the order of their codes. What is filled repeats for each next bit, so each is written once.
        let mut at = [0; 16]; for l in 1..16 { at[l] = at[l - 1] + count[l - 1] }
        let mut symbols = [0; 256]; for (s, &l) in self.lengths.iter().enumerate() { if l == 0 { continue } let at = &mut at[l as usize & 15]; symbols[*at & 255] = s as u8; *at += 1 }
        let (mut code, mut rest) = (0, &symbols[count[0]..]); self.table[0] = 0; self.longest = count.iter().rposition(|&n| n > 0).unwrap();
        for l in 1..=if self.longest <= 9 { 9 } else { BITS } {
            let (now, next) = rest.split_at(count[l as usize]); rest = next; let (low, high) = self.table[..1 << l].split_at_mut(1 << (l - 1)); high.copy_from_slice(low); code <<= 1;
            for &s in now { self.table[reverse(code, l) as usize] = l as u16 | u16::from(s) << 8; code += 1 }
        }
        Ok(())
    }
}

/// An entropy block's units share twelve lanes. Of each, where its last load was, and what is left of that below a sentinel bit.
pub(crate) struct Lanes<'a> { data: &'a [u8], at: [usize; LANES], bits: [u64; LANES], ends: [usize; LANES] }
impl<'a> Lanes<'a> {
    // Sizes come as the least and what each has more, in as many bits as the largest needs. `all` goes on behind the block's payload.
    pub fn open(from: &mut Input<'a>, all: &'a [u8], padded: &'a mut Vec<u8>) -> Result<Self, Error> {
        let head = from.varint()?; let (bits, least) = (head as usize & 31, head >> 5); if bits > 24 || least > from.0.len() as u64 { return Err(Error::Corrupt) }
        let p = from.take((LANES * bits).div_ceil(8))?; let mut total = 0;
        let ends = std::array::from_fn(|k| { total += least as usize + (0..bits).map(|i| (p[(k * bits + i) / 8] as usize >> ((k * bits + i) % 8) & 1) << i).sum::<usize>(); total });
        let start = from.offset(all); let lanes = from.take(total)?; let mut data = &all[start..];
        if data.len() < total + 64 { padded.clear(); padded.extend_from_slice(lanes); padded.resize(total + 64, 0); data = padded }
        Ok(Lanes { data, at: std::array::from_fn(|k| if k > 0 { ends[k - 1] } else { 0 }), bits: [1 << 63; LANES], ends })
    }
    pub fn used_up(&self) -> bool { self.at.iter().zip(&self.bits).zip(&self.ends).all(|((at, bits), end)| at + (bits.leading_zeros() as usize).div_ceil(8) == *end) }
    /// Decodes one unit into the first n bytes of `dst`, and up to SLACK bytes of nonsense behind them.
    pub fn decode(&mut self, book: &Book, dst: &mut [u8], n: usize) -> Result<(), Error> {
        if book.longest <= 9 { self.groups::<512, 72>(book, dst, n) } else { self.groups::<2048, 60>(book, dst, n) }
    }
    // Groups of as many symbols as every load is sure to hold: five of 11 bits or six of 9. One moves a lane by seven bytes; no table could make it move by more than eight.
    fn groups<const N: usize, const GROUP: usize>(&mut self, book: &Book, dst: &mut [u8], n: usize) -> Result<(), Error> {
        let table = book.table.first_chunk::<N>().unwrap(); let (mut out, _) = dst[..n.next_multiple_of(GROUP)].as_chunks_mut::<GROUP>();
        // Lanes may run into each other, but no load past the limit: however corrupt they are, a group that could is refused.
        while !out.is_empty() {
            let run = (self.data.len() - 8).saturating_sub(*self.at.iter().max().unwrap()) / 8; if run == 0 { return Err(Error::Corrupt) }
            let (now, rest) = out.split_at_mut(run.min(out.len())); #[cfg(all(any(target_arch = "x86_64", all(target_arch = "aarch64", target_feature = "neon")), feature = "fast"))]
            if crate::wide::tier() > 1 && !cfg!(miri) { twelve(&mut self.at, &mut self.bits, self.data, now, table); out = rest; continue }
            kernel::<N, GROUP>(&mut self.at, &mut self.bits, self.data, now, table); out = rest;
        }
        // The last group went past the unit: the lanes go back to where it ends.
        let mut back = [0; LANES]; for (i, &s) in dst[..n.next_multiple_of(GROUP)].iter().enumerate().skip(n) { back[i % LANES] += u32::from(book.lengths[s as usize]) }
        for (k, back) in back.iter().enumerate() { let used = 8 * self.at[k] + (self.bits[k].leading_zeros() - back) as usize; self.at[k] = used / 8; self.bits[k] = 1 << (63 - used % 8) }
        Ok(())
    }
}
tiers!(fn kernel[const N: usize, const GROUP: usize](at: &mut [usize; LANES], bits: &mut [u64; LANES], data: &[u8], out: &mut [[u8; GROUP]], table: &[u16; N]) {
    // Six at a time, whose bits and addresses fit registers.
    for first in [0, 6] {
        let mut a: [usize; 6] = at[first..first + 6].try_into().unwrap(); let mut b: [u64; 6] = bits[first..first + 6].try_into().unwrap();
        for group in out.iter_mut() {
            for k in 0..6 { let used = b[k].leading_zeros(); a[k] += used as usize / 8; b[k] = (u64::from_le_bytes(*piece(data, a[k]).unwrap()) | 1 << 63) >> (used % 8) }
            for row in group.as_chunks_mut::<LANES>().0 { for k in 0..6 { let e = table[b[k] as usize & (N - 1)]; b[k] >>= e & 63; row[first + k] = (e >> 8) as u8 } }
        }
        at[first..first + 6].copy_from_slice(&a); bits[first..first + 6].copy_from_slice(&b);
    }
});

// What `kernel` does, with all lanes in registers, which compilers do not manage: a symbol waits for its lane's last one, and twelve keep a
// processor busy where six do not.
#[cfg(all(any(target_arch = "x86_64", all(target_arch = "aarch64", target_feature = "neon")), feature = "fast"))]
#[cfg_attr(feature = "fast", allow(unsafe_code))]
fn twelve<const N: usize, const GROUP: usize>(at: &mut [usize; LANES], bits: &mut [u64; LANES], data: &[u8], out: &mut [[u8; GROUP]], table: &[u16; N]) {
    // Leading zeros count the bits used, 64 at most: a group moves a lane by eight bytes at most, whatever lanes and table are.
    assert!(!out.is_empty() && at.iter().all(|a| a + 8 * out.len() + 8 <= data.len()) && matches!((N, GROUP), (512, 72) | (2048, 60)));
    let mut lanes = [at.map(|a| data[a..].as_ptr() as u64), *bits];
    // SAFETY: loads are of eight bytes in `data`, as asserted; an index has as many bits as the table's; rows are GROUP / 12 for each group. All other
    // memory is `lanes` and, on x86-64, the frame: 12 addresses, groups left, `lanes`, and a copy of the table from 128 on, as its pointer is the only
    // register left for it. It is touched halfway for the guard page.
    #[cfg(target_arch = "x86_64")]
    unsafe {
        macro_rules! each { ($x:literal) => { concat!(".set .Lizc_k, 0\n .irp lane, r10,r11,r12,r13,r14,r15,rax,rbx,rsi,rdx,rbp,r8\n", $x, "\n .set .Lizc_k, .Lizc_k + 1\n .endr") } }
        std::arch::asm!(
            "push rbx", "push rbp", "sub rsp, 128 + 4096", "or byte ptr [rsp + 2048], 0",
            "mov [rsp + 96], rax", "mov [rsp + 104], rdx", "mov rbx, rdi", "lea rdi, [rsp + 128]", "rep movsq", "mov rdi, rbx",
            "mov rcx, rdx", each!("mov r9, [rcx + 8 * .Lizc_k]\n mov [rsp + 8 * .Lizc_k], r9"), each!("mov \\lane, [rcx + 96 + 8 * .Lizc_k]"),
            ".p2align 6", "2:", "movabs r9, 1 << 63",
            each!("lzcnt \\lane, \\lane"),
            each!("mov rcx, \\lane\n shr rcx, 3\n add [rsp + 8 * .Lizc_k], rcx\n and \\lane, 7"),
            each!("mov rcx, [rsp + 8 * .Lizc_k]\n mov rcx, [rcx]\n or rcx, r9\n shrx \\lane, rcx, \\lane"),
            "mov r9, -{size}", ".rept {rows}",
            each!("andn rcx, r9, \\lane\n movzx ecx, word ptr [rsp + 2 * rcx + 128]\n shrx \\lane, \\lane, rcx\n mov [rdi + .Lizc_k], ch"), "add rdi, 12", ".endr",
            "dec qword ptr [rsp + 96]", "jnz 2b",
            "mov rcx, [rsp + 104]", each!("mov [rcx + 96 + 8 * .Lizc_k], \\lane"), each!("mov r9, [rsp + 8 * .Lizc_k]\n mov [rcx + 8 * .Lizc_k], r9"),
            "add rsp, 128 + 4096", "pop rbp", "pop rbx",
            size = const N, rows = const GROUP / LANES,
            inout("rax") out.len() => _, inout("rcx") N / 4 => _, inout("rdx") &raw mut lanes => _, inout("rsi") table.as_ptr() => _, inout("rdi") out.as_mut_ptr() => _,
            out("r8") _, out("r9") _, out("r10") _, out("r11") _, out("r12") _, out("r13") _, out("r14") _, out("r15") _,
        )
    }
    // Here everything is in registers, x19 and the address of `lanes` in vectors.
    #[cfg(target_arch = "aarch64")]
    unsafe {
        macro_rules! each { ($do:ident) => { concat!($do!("x0", "x10", "0"), $do!("x1", "x11", "8"), $do!("x2", "x12", "16"), $do!("x3", "x13", "24"), $do!("x4", "x14", "32"), $do!("x5", "x15", "40"), $do!("x6", "x16", "48"), $do!("x7", "x17", "56"), $do!("x20", "x24", "64"), $do!("x21", "x25", "72"), $do!("x22", "x26", "80"), $do!("x23", "x27", "88")) } }
        macro_rules! open { ($bits:literal, $at:literal, $k:literal) => { concat!("ldr ", $at, ", [x8, #", $k, "]\n ldr ", $bits, ", [x8, #96 + ", $k, "]\n") } }
        macro_rules! close { ($bits:literal, $at:literal, $k:literal) => { concat!("str ", $at, ", [x8, #", $k, "]\n str ", $bits, ", [x8, #96 + ", $k, "]\n") } }
        macro_rules! fill { ($bits:literal, $at:literal, $k:literal) => { concat!("clz x8, ", $bits, "\n add ", $at, ", ", $at, ", x8, lsr #3\n and x8, x8, #7\n ldr ", $bits, ", [", $at, "]\n orr ", $bits, ", ", $bits, ", #0x8000000000000000\n lsr ", $bits, ", ", $bits, ", x8\n") } }
        macro_rules! pair { ($a:literal, $b:literal, $k:literal) => { concat!("ubfiz x8, ", $a, ", #1, #{width}\n ubfiz x9, ", $b, ", #1, #{width}\n ldrh w8, [x19, x8]\n ldrh w9, [x19, x9]\n lsr ", $a, ", ", $a, ", x8\n lsr ", $b, ", ", $b, ", x9\n bfxil w9, w8, #8, #8\n strh w9, [x28, #.Lizc_at + ", $k, "]\n") } }
        std::arch::asm!(
            "fmov d0, x8", "fmov d1, x19", "mov x19, x9", each!(open), ".p2align 5", "2:", each!(fill), ".set .Lizc_at, 0", ".rept {rows}",
            pair!("x0", "x1", "0"), pair!("x2", "x3", "2"), pair!("x4", "x5", "4"), pair!("x6", "x7", "6"), pair!("x20", "x21", "8"), pair!("x22", "x23", "10"), ".set .Lizc_at, .Lizc_at + 12", ".endr",
            "add x28, x28, #{size}", "subs x30, x30, #1", "b.ne 2b", "fmov x8, d0", each!(close), "fmov x19, d1",
            size = const GROUP, rows = const GROUP / LANES, width = const N.ilog2(),
            inout("x8") &raw mut lanes => _, inout("x9") table.as_ptr() => _, inout("x28") out.as_mut_ptr() => _, inout("x30") out.len() => _, out("v0") _, out("v1") _,
            out("x0") _, out("x1") _, out("x2") _, out("x3") _, out("x4") _, out("x5") _, out("x6") _, out("x7") _, out("x20") _, out("x21") _, out("x22") _, out("x23") _,
            out("x10") _, out("x11") _, out("x12") _, out("x13") _, out("x14") _, out("x15") _, out("x16") _, out("x17") _, out("x24") _, out("x25") _, out("x26") _, out("x27") _, options(nostack),
        )
    }
    *at = lanes[0].map(|p| p as usize - data.as_ptr() as usize); *bits = lanes[1];
}
