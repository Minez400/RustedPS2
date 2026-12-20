//! Pure `#![no_std]` zero-allocation RFC 1951 DEFLATE & RFC 1952 GZIP decompressor.
//! Supports stored blocks, fixed Huffman blocks, and dynamic Huffman blocks for ZIP & HTTP gzip.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeflateError {
    TruncatedInput,
    InvalidHeader,
    InvalidBlockType,
    InvalidHuffmanTree,
    InvalidDistance,
    OutputTooSmall,
    ChecksumMismatch,
}

/// Compile-time 256-entry IEEE 802.3 CRC-32 lookup table (1 KB `.rodata`, ~8x faster than bit-by-bit).
const CRC32_TABLE: [u32; 256] = {
    let mut table = [0u32; 256];
    let mut i = 0usize;
    while i < 256 {
        let mut crc = i as u32;
        let mut b = 0;
        while b < 8 {
            if (crc & 1) != 0 {
                crc = (crc >> 1) ^ 0xEDB8_8320;
            } else {
                crc >>= 1;
            }
            b += 1;
        }
        table[i] = crc;
        i += 1;
    }
    table
};

/// Canonical 32-bit equality safe against 64-bit MIPS R5900 unaligned `lwl`/`lwr` upper-half
/// artifacts. `black_box` wraps the difference so LLVM cannot fold `subu + bnez` back into `bne`.
#[inline]
fn u32_eq_r5900(a: u32, b: u32) -> bool {
    core::hint::black_box(a.wrapping_sub(b)) == 0
}

/// Computes standard IEEE 802.3 CRC-32 (used by GZIP, PNG, and ZIP) with zero heap allocation.
pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc = CRC32_TABLE[((crc as u8) ^ b) as usize] ^ (crc >> 8);
    }
    !crc
}

/// Computes RFC 1950 Adler-32 checksum with deferred modulo (`NMAX = 5552`, ~20x faster on MIPS).
pub fn adler32(data: &[u8]) -> u32 {
    const MOD_ADLER: u32 = 65_521;
    // Largest `n` such that `255*n*(n+1)/2 + (n+1)*(65521-1) <= u32::MAX` (zlib `NMAX`).
    const NMAX: usize = 5552;
    let mut a = 1u32;
    let mut b = 0u32;
    for chunk in data.chunks(NMAX) {
        for &byte in chunk {
            a += u32::from(byte);
            b += a;
        }
        a %= MOD_ADLER;
        b %= MOD_ADLER;
    }
    (b << 16) | a
}

struct BitReader<'a> {
    data: &'a [u8],
    pos: usize,
    bit_buf: u32,
    bit_cnt: u8,
}

impl<'a> BitReader<'a> {
    const fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            pos: 0,
            bit_buf: 0,
            bit_cnt: 0,
        }
    }

    #[inline]
    fn refill(&mut self) {
        while self.bit_cnt <= 24 && self.pos < self.data.len() {
            self.bit_buf |= u32::from(self.data[self.pos]) << self.bit_cnt;
            self.pos += 1;
            self.bit_cnt += 8;
        }
    }

    #[inline]
    fn ensure(&mut self, n: u8) -> Result<(), DeflateError> {
        while self.bit_cnt < n {
            if self.pos >= self.data.len() {
                return Err(DeflateError::TruncatedInput);
            }
            self.bit_buf |= u32::from(self.data[self.pos]) << self.bit_cnt;
            self.pos += 1;
            self.bit_cnt += 8;
        }
        Ok(())
    }

    #[inline]
    fn read_bits(&mut self, n: u8) -> Result<u32, DeflateError> {
        if n == 0 {
            return Ok(0);
        }
        self.ensure(n)?;
        let val = self.bit_buf & ((1u32 << n) - 1);
        self.bit_buf >>= n;
        self.bit_cnt -= n;
        Ok(val)
    }

    #[inline]
    fn align_byte(&mut self) {
        let drop = self.bit_cnt & 7;
        self.bit_buf >>= drop;
        self.bit_cnt -= drop;
    }

    fn read_u16_le(&mut self) -> Result<u16, DeflateError> {
        self.align_byte();
        let lo = self.read_bits(8)? as u8;
        let hi = self.read_bits(8)? as u8;
        Ok(u16::from_le_bytes([lo, hi]))
    }

    fn read_bytes(&mut self, out: &mut [u8]) -> Result<(), DeflateError> {
        self.align_byte();
        for slot in out.iter_mut() {
            *slot = self.read_bits(8)? as u8;
        }
        Ok(())
    }
}

const MAX_BITS: usize = 15;
const FAST_BITS: usize = 9;
const FAST_SIZE: usize = 1 << FAST_BITS;
const FAST_MASK: u32 = (FAST_SIZE as u32) - 1;

#[inline]
const fn reverse_low_bits(mut code: u32, bits: usize) -> usize {
    let mut rev = 0usize;
    let mut i = 0;
    while i < bits {
        rev = (rev << 1) | ((code & 1) as usize);
        code >>= 1;
        i += 1;
    }
    rev
}

struct HuffTree<const N: usize> {
    counts: [u16; MAX_BITS + 1],
    symbols: [u16; N],
    /// 9-bit root lookup table packing `(len << 12) | sym` (`0` = longer than 9 bits or invalid).
    fast: [u16; FAST_SIZE],
}

impl<const N: usize> HuffTree<N> {
    const fn build_const(lengths: &[u8]) -> Option<Self> {
        let mut counts = [0u16; MAX_BITS + 1];
        let mut idx_l = 0usize;
        while idx_l < lengths.len() {
            let l = lengths[idx_l] as usize;
            if l > MAX_BITS {
                return None;
            }
            counts[l] += 1;
            idx_l += 1;
        }
        counts[0] = 0;

        let mut left = 1i32;
        let mut offsets = [0u16; MAX_BITS + 1];
        let mut first_codes = [0u32; MAX_BITS + 1];
        let mut total = 0u16;
        let mut code_acc = 0u32;
        let mut bits = 1usize;
        while bits <= MAX_BITS {
            left = (left << 1) - (counts[bits] as i32);
            if left < 0 {
                return None;
            }
            offsets[bits] = total;
            first_codes[bits] = code_acc;
            code_acc = (code_acc + (counts[bits] as u32)) << 1;
            let Some(next_total) = total.checked_add(counts[bits]) else {
                return None;
            };
            total = next_total;
            bits += 1;
        }
        if (total as usize) > N {
            return None;
        }

        let mut symbols = [0u16; N];
        let mut fast = [0u16; FAST_SIZE];
        let mut sym = 0usize;
        while sym < lengths.len() {
            let l = lengths[sym] as usize;
            if l != 0 {
                let idx = offsets[l] as usize;
                symbols[idx] = sym as u16;
                offsets[l] += 1;
                if l <= FAST_BITS {
                    let canonical = first_codes[l];
                    first_codes[l] += 1;
                    let rev = reverse_low_bits(canonical, l);
                    let entry = ((l as u16) << 12) | (sym as u16);
                    let step = 1usize << l;
                    let mut slot = rev;
                    while slot < FAST_SIZE {
                        fast[slot] = entry;
                        slot += step;
                    }
                }
            }
            sym += 1;
        }
        Some(Self {
            counts,
            symbols,
            fast,
        })
    }

    fn build(lengths: &[u8]) -> Result<Self, DeflateError> {
        Self::build_const(lengths).ok_or(DeflateError::InvalidHuffmanTree)
    }

    #[inline]
    fn decode(&self, br: &mut BitReader<'_>) -> Result<u16, DeflateError> {
        br.refill();
        if br.bit_cnt > 0 {
            let entry = self.fast[(br.bit_buf & FAST_MASK) as usize];
            if entry != 0 {
                let len = (entry >> 12) as u8;
                if br.bit_cnt >= len {
                    br.bit_buf >>= len;
                    br.bit_cnt -= len;
                    return Ok(entry & 0x0FFF);
                }
            }
        }
        let mut code = 0i32;
        let mut first = 0i32;
        let mut index = 0usize;
        for bits in 1..=MAX_BITS {
            code |= br.read_bits(1)? as i32;
            let count = i32::from(self.counts[bits]);
            if code - count < first {
                return Ok(self.symbols[index + (code - first) as usize]);
            }
            index += count as usize;
            first = (first + count) << 1;
            code <<= 1;
        }
        Err(DeflateError::InvalidHuffmanTree)
    }
}

/// Compile-time RFC 1951 §3.2.6 Fixed Huffman literal/length tree (zero runtime rebuild cost).
static FIXED_LIT_TREE: HuffTree<288> = {
    let mut lens = [0u8; 288];
    let mut i = 0;
    while i < 144 {
        lens[i] = 8;
        i += 1;
    }
    while i < 256 {
        lens[i] = 9;
        i += 1;
    }
    while i < 280 {
        lens[i] = 7;
        i += 1;
    }
    while i < 288 {
        lens[i] = 8;
        i += 1;
    }
    match HuffTree::<288>::build_const(&lens) {
        Some(t) => t,
        None => panic!("invalid fixed literal tree"),
    }
};

/// Compile-time RFC 1951 §3.2.6 Fixed Huffman distance tree.
static FIXED_DIST_TREE: HuffTree<32> = {
    let lens = [5u8; 32];
    match HuffTree::<32>::build_const(&lens) {
        Some(t) => t,
        None => panic!("invalid fixed distance tree"),
    }
};

const LEN_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LEN_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DIST_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DIST_EXTRA: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];
const CL_ORDER: [usize; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];

fn inflate_huffman_block(
    br: &mut BitReader<'_>,
    lit_tree: &HuffTree<288>,
    dist_tree: &HuffTree<32>,
    dst: &mut [u8],
    out_pos: &mut usize,
    allow_truncate: bool,
) -> Result<bool, DeflateError> {
    loop {
        let sym = lit_tree.decode(br)?;
        if sym < 256 {
            if *out_pos >= dst.len() {
                if allow_truncate {
                    return Ok(true);
                }
                return Err(DeflateError::OutputTooSmall);
            }
            dst[*out_pos] = sym as u8;
            *out_pos += 1;
        } else if sym == 256 {
            return Ok(false);
        } else {
            let len_idx = (sym - 257) as usize;
            if len_idx >= LEN_BASE.len() {
                return Err(DeflateError::InvalidHuffmanTree);
            }
            let length = LEN_BASE[len_idx] as usize + br.read_bits(LEN_EXTRA[len_idx])? as usize;
            let dist_sym = dist_tree.decode(br)? as usize;
            if dist_sym >= DIST_BASE.len() {
                return Err(DeflateError::InvalidDistance);
            }
            let dist = DIST_BASE[dist_sym] as usize + br.read_bits(DIST_EXTRA[dist_sym])? as usize;
            if dist == 0 || dist > *out_pos {
                return Err(DeflateError::InvalidDistance);
            }
            if *out_pos + length > dst.len() {
                if !allow_truncate {
                    return Err(DeflateError::OutputTooSmall);
                }
                let take = dst.len() - *out_pos;
                for _ in 0..take {
                    let b = dst[*out_pos - dist];
                    dst[*out_pos] = b;
                    *out_pos += 1;
                }
                return Ok(true);
            }
            if dist >= length {
                let src_start = *out_pos - dist;
                dst.copy_within(src_start..src_start + length, *out_pos);
                *out_pos += length;
            } else {
                for _ in 0..length {
                    let b = dst[*out_pos - dist];
                    dst[*out_pos] = b;
                    *out_pos += 1;
                }
            }
        }
    }
}

/// Decompresses a raw RFC 1951 DEFLATE stream into `dst`, returning bytes written.
pub fn inflate_raw(src: &[u8], dst: &mut [u8]) -> Result<usize, DeflateError> {
    let (n, _) = inflate_raw_inner(src, dst, false)?;
    Ok(n)
}

fn inflate_raw_inner(
    src: &[u8],
    dst: &mut [u8],
    allow_truncate: bool,
) -> Result<(usize, bool), DeflateError> {
    let mut br = BitReader::new(src);
    let mut out_pos = 0usize;

    loop {
        let bfinal = br.read_bits(1)?;
        let btype = br.read_bits(2)?;
        match btype {
            0 => {
                let len = br.read_u16_le()? as usize;
                let nlen = br.read_u16_le()?;
                if (len as u16) != !nlen {
                    return Err(DeflateError::InvalidHeader);
                }
                if out_pos + len > dst.len() {
                    if !allow_truncate {
                        return Err(DeflateError::OutputTooSmall);
                    }
                    let take = dst.len() - out_pos;
                    br.read_bytes(&mut dst[out_pos..out_pos + take])?;
                    out_pos += take;
                    return Ok((out_pos, true));
                }
                br.read_bytes(&mut dst[out_pos..out_pos + len])?;
                out_pos += len;
            }
            1 => {
                if inflate_huffman_block(
                    &mut br,
                    &FIXED_LIT_TREE,
                    &FIXED_DIST_TREE,
                    dst,
                    &mut out_pos,
                    allow_truncate,
                )? {
                    return Ok((out_pos, true));
                }
            }
            2 => {
                let hlit = br.read_bits(5)? as usize + 257;
                let hdist = br.read_bits(5)? as usize + 1;
                let hclen = br.read_bits(4)? as usize + 4;
                if hlit > 286 || hdist > 32 {
                    return Err(DeflateError::InvalidHuffmanTree);
                }
                let mut cl_lens = [0u8; 19];
                for i in 0..hclen {
                    cl_lens[CL_ORDER[i]] = br.read_bits(3)? as u8;
                }
                let cl_tree = HuffTree::<19>::build(&cl_lens)?;
                let mut lengths = [0u8; 286 + 32];
                let total = hlit + hdist;
                let mut idx = 0usize;
                while idx < total {
                    let sym = cl_tree.decode(&mut br)?;
                    match sym {
                        0..=15 => {
                            lengths[idx] = sym as u8;
                            idx += 1;
                        }
                        16 => {
                            if idx == 0 {
                                return Err(DeflateError::InvalidHuffmanTree);
                            }
                            let rep = br.read_bits(2)? as usize + 3;
                            let prev = lengths[idx - 1];
                            if idx + rep > total {
                                return Err(DeflateError::InvalidHuffmanTree);
                            }
                            lengths[idx..idx + rep].fill(prev);
                            idx += rep;
                        }
                        17 => {
                            let rep = br.read_bits(3)? as usize + 3;
                            if idx + rep > total {
                                return Err(DeflateError::InvalidHuffmanTree);
                            }
                            lengths[idx..idx + rep].fill(0);
                            idx += rep;
                        }
                        18 => {
                            let rep = br.read_bits(7)? as usize + 11;
                            if idx + rep > total {
                                return Err(DeflateError::InvalidHuffmanTree);
                            }
                            lengths[idx..idx + rep].fill(0);
                            idx += rep;
                        }
                        _ => return Err(DeflateError::InvalidHuffmanTree),
                    }
                }
                let lit_tree = HuffTree::<288>::build(&lengths[..hlit])?;
                let dist_tree = HuffTree::<32>::build(&lengths[hlit..hlit + hdist])?;
                if inflate_huffman_block(&mut br, &lit_tree, &dist_tree, dst, &mut out_pos, allow_truncate)? {
                    return Ok((out_pos, true));
                }
            }
            _ => return Err(DeflateError::InvalidBlockType),
        }
        if bfinal != 0 {
            break;
        }
    }

    Ok((out_pos, false))
}

/// Decompresses an RFC 1952 GZIP buffer (`0x1F 0x8B`) into `dst`, returning bytes written.
pub fn inflate_gzip(src: &[u8], dst: &mut [u8]) -> Result<usize, DeflateError> {
    let (n, _) = inflate_gzip_inner(src, dst, false)?;
    Ok(n)
}

/// Decompresses an RFC 1952 GZIP buffer into `dst`, gracefully truncating if the uncompressed
/// stream exceeds `dst.len()`. Returns `(bytes_written, was_truncated)`.
pub fn inflate_gzip_partial(src: &[u8], dst: &mut [u8]) -> Result<(usize, bool), DeflateError> {
    inflate_gzip_inner(src, dst, true)
}

fn inflate_gzip_inner(
    src: &[u8],
    dst: &mut [u8],
    allow_truncate: bool,
) -> Result<(usize, bool), DeflateError> {
    if src.len() < 18 || src[0] != 0x1F || src[1] != 0x8B || src[2] != 8 {
        return Err(DeflateError::InvalidHeader);
    }
    let flg = src[3];
    let mut pos = 10usize;
    if (flg & 0x04) != 0 {
        if pos + 2 > src.len() {
            return Err(DeflateError::TruncatedInput);
        }
        let xlen = u16::from_le_bytes([src[pos], src[pos + 1]]) as usize;
        pos += 2 + xlen;
    }
    if (flg & 0x08) != 0 {
        while pos < src.len() && src[pos] != 0 {
            pos += 1;
        }
        pos += 1;
    }
    if (flg & 0x10) != 0 {
        while pos < src.len() && src[pos] != 0 {
            pos += 1;
        }
        pos += 1;
    }
    if (flg & 0x02) != 0 {
        pos += 2;
    }
    if pos + 8 > src.len() {
        return Err(DeflateError::TruncatedInput);
    }
    let (written, truncated) = inflate_raw_inner(&src[pos..src.len() - 8], dst, allow_truncate)?;
    if !truncated {
        let trailer = &src[src.len() - 8..];
        let expected_crc = u32::from_le_bytes([trailer[0], trailer[1], trailer[2], trailer[3]]);
        let expected_size = u32::from_le_bytes([trailer[4], trailer[5], trailer[6], trailer[7]]);
        if !u32_eq_r5900(crc32(&dst[..written]), expected_crc)
            || !u32_eq_r5900(written as u32, expected_size)
        {
            return Err(DeflateError::ChecksumMismatch);
        }
    }
    Ok((written, truncated))
}

/// Decompresses an RFC 1950 ZLIB buffer into `dst`, returning bytes written.
pub fn inflate_zlib(src: &[u8], dst: &mut [u8]) -> Result<usize, DeflateError> {
    if src.len() < 6 || (src[0] & 0x0F) != 8 || (src[0] >> 4) > 7 {
        return Err(DeflateError::InvalidHeader);
    }
    let check = u16::from_be_bytes([src[0], src[1]]);
    if !check.is_multiple_of(31) {
        return Err(DeflateError::InvalidHeader);
    }
    // Preset dictionaries (FDICT) require an external dictionary and cannot be decoded standalone.
    if (src[1] & 0x20) != 0 {
        return Err(DeflateError::InvalidHeader);
    }
    let written = inflate_raw(&src[2..src.len() - 4], dst)?;
    let trailer = &src[src.len() - 4..];
    let expected_adler = u32::from_be_bytes([trailer[0], trailer[1], trailer[2], trailer[3]]);
    if !u32_eq_r5900(adler32(&dst[..written]), expected_adler) {
        return Err(DeflateError::ChecksumMismatch);
    }
    Ok(written)
}

struct ChunkBitReader<'a, F> {
    current: &'a [u8],
    pos: usize,
    next_chunk: F,
    bit_buf: u32,
    bit_cnt: u8,
}

impl<'a, F: FnMut() -> Option<&'a [u8]>> ChunkBitReader<'a, F> {
    fn new(next_chunk: F) -> Self {
        Self {
            current: &[],
            pos: 0,
            next_chunk,
            bit_buf: 0,
            bit_cnt: 0,
        }
    }

    #[inline]
    fn next_raw_byte(&mut self) -> Option<u8> {
        loop {
            if self.pos < self.current.len() {
                let b = self.current[self.pos];
                self.pos += 1;
                return Some(b);
            }
            self.current = (self.next_chunk)()?;
            self.pos = 0;
        }
    }

    #[inline]
    fn refill(&mut self) {
        while self.bit_cnt <= 24 {
            let Some(b) = self.next_raw_byte() else {
                break;
            };
            self.bit_buf |= u32::from(b) << self.bit_cnt;
            self.bit_cnt += 8;
        }
    }

    #[inline]
    fn read_bits(&mut self, n: u8) -> Result<u32, DeflateError> {
        if n == 0 {
            return Ok(0);
        }
        while self.bit_cnt < n {
            let b = self.next_raw_byte().ok_or(DeflateError::TruncatedInput)?;
            self.bit_buf |= u32::from(b) << self.bit_cnt;
            self.bit_cnt += 8;
        }
        let val = self.bit_buf & ((1u32 << n) - 1);
        self.bit_buf >>= n;
        self.bit_cnt -= n;
        Ok(val)
    }

    #[inline]
    fn align_byte(&mut self) {
        let drop = self.bit_cnt & 7;
        self.bit_buf >>= drop;
        self.bit_cnt -= drop;
    }

    #[inline]
    fn read_u8(&mut self) -> Result<u8, DeflateError> {
        Ok(self.read_bits(8)? as u8)
    }

    fn read_u16_le(&mut self) -> Result<u16, DeflateError> {
        self.align_byte();
        let lo = self.read_u8()?;
        let hi = self.read_u8()?;
        Ok(u16::from_le_bytes([lo, hi]))
    }

    #[inline]
    fn decode_huff<const N: usize>(&mut self, tree: &HuffTree<N>) -> Result<u16, DeflateError> {
        self.refill();
        if self.bit_cnt > 0 {
            let entry = tree.fast[(self.bit_buf & FAST_MASK) as usize];
            if entry != 0 {
                let len = (entry >> 12) as u8;
                if self.bit_cnt >= len {
                    self.bit_buf >>= len;
                    self.bit_cnt -= len;
                    return Ok(entry & 0x0FFF);
                }
            }
        }
        let mut code = 0i32;
        let mut first = 0i32;
        let mut index = 0usize;
        for bits in 1..=MAX_BITS {
            code |= self.read_bits(1)? as i32;
            let count = i32::from(tree.counts[bits]);
            if code - count < first {
                return Ok(tree.symbols[index + (code - first) as usize]);
            }
            index += count as usize;
            first = (first + count) << 1;
            code <<= 1;
        }
        Err(DeflateError::InvalidHuffmanTree)
    }
}

/// Streams a ZLIB (RFC 1950) payload split across arbitrary slice `chunks` (e.g., multi-IDAT PNGs)
/// using a caller-owned 32 KB LZ77 ring `window`, verifying Adler-32 and invoking `on_byte` for
/// every decompressed byte without requiring a contiguous output or IDAT scratch buffer.
pub fn inflate_zlib_chunks_stream(
    chunks: &[&[u8]],
    window: &mut [u8; 32_768],
    on_byte: impl FnMut(u8) -> Result<(), DeflateError>,
) -> Result<usize, DeflateError> {
    let mut iter = chunks.iter().copied();
    inflate_zlib_iter_stream(|| iter.next(), window, on_byte)
}

/// Streams a ZLIB (RFC 1950) payload produced lazily by `next_chunk` (supports an unlimited number
/// of chunks, e.g., multi-IDAT PNGs) using a caller-owned 32 KB LZ77 ring `window`.
pub fn inflate_zlib_iter_stream<'a>(
    next_chunk: impl FnMut() -> Option<&'a [u8]>,
    window: &mut [u8; 32_768],
    on_byte: impl FnMut(u8) -> Result<(), DeflateError>,
) -> Result<usize, DeflateError> {
    const MOD_ADLER: u32 = 65_521;
    const NMAX: usize = 5552;

    let mut br = ChunkBitReader::new(next_chunk);
    let cmf = br.read_u8()?;
    let flg = br.read_u8()?;
    if (cmf & 0x0F) != 8 || (cmf >> 4) > 7 {
        return Err(DeflateError::InvalidHeader);
    }
    if !u16::from_be_bytes([cmf, flg]).is_multiple_of(31) || (flg & 0x20) != 0 {
        return Err(DeflateError::InvalidHeader);
    }

    struct StreamSink<'w, F> {
        window: &'w mut [u8; 32_768],
        win_pos: usize,
        total_out: usize,
        adler_a: u32,
        adler_b: u32,
        adler_pending: usize,
        on_byte: F,
    }

    impl<F: FnMut(u8) -> Result<(), DeflateError>> StreamSink<'_, F> {
        #[inline]
        fn emit(&mut self, b: u8) -> Result<(), DeflateError> {
            self.window[self.win_pos] = b;
            self.win_pos = (self.win_pos + 1) & 0x7FFF;
            self.total_out += 1;
            self.adler_a += u32::from(b);
            self.adler_b += self.adler_a;
            self.adler_pending += 1;
            if self.adler_pending >= NMAX {
                self.adler_a %= MOD_ADLER;
                self.adler_b %= MOD_ADLER;
                self.adler_pending = 0;
            }
            (self.on_byte)(b)
        }
    }

    let mut sink = StreamSink {
        window,
        win_pos: 0,
        total_out: 0,
        adler_a: 1,
        adler_b: 0,
        adler_pending: 0,
        on_byte,
    };

    loop {
        let bfinal = br.read_bits(1)?;
        let btype = br.read_bits(2)?;
        match btype {
            0 => {
                let len = br.read_u16_le()? as usize;
                let nlen = br.read_u16_le()?;
                if (len as u16) != !nlen {
                    return Err(DeflateError::InvalidHeader);
                }
                for _ in 0..len {
                    let b = br.read_u8()?;
                    sink.emit(b)?;
                }
            }
            1 | 2 => {
                let dyn_trees = if btype == 2 {
                    let hlit = br.read_bits(5)? as usize + 257;
                    let hdist = br.read_bits(5)? as usize + 1;
                    let hclen = br.read_bits(4)? as usize + 4;
                    if hlit > 286 || hdist > 32 {
                        return Err(DeflateError::InvalidHuffmanTree);
                    }
                    let mut cl_lens = [0u8; 19];
                    for i in 0..hclen {
                        cl_lens[CL_ORDER[i]] = br.read_bits(3)? as u8;
                    }
                    let cl_tree = HuffTree::<19>::build(&cl_lens)?;
                    let mut lengths = [0u8; 286 + 32];
                    let total = hlit + hdist;
                    let mut idx = 0usize;
                    while idx < total {
                        let sym = br.decode_huff(&cl_tree)?;
                        match sym {
                            0..=15 => {
                                lengths[idx] = sym as u8;
                                idx += 1;
                            }
                            16 => {
                                if idx == 0 {
                                    return Err(DeflateError::InvalidHuffmanTree);
                                }
                                let rep = br.read_bits(2)? as usize + 3;
                                let prev = lengths[idx - 1];
                                if idx + rep > total {
                                    return Err(DeflateError::InvalidHuffmanTree);
                                }
                                lengths[idx..idx + rep].fill(prev);
                                idx += rep;
                            }
                            17 => {
                                let rep = br.read_bits(3)? as usize + 3;
                                if idx + rep > total {
                                    return Err(DeflateError::InvalidHuffmanTree);
                                }
                                lengths[idx..idx + rep].fill(0);
                                idx += rep;
                            }
                            18 => {
                                let rep = br.read_bits(7)? as usize + 11;
                                if idx + rep > total {
                                    return Err(DeflateError::InvalidHuffmanTree);
                                }
                                lengths[idx..idx + rep].fill(0);
                                idx += rep;
                            }
                            _ => return Err(DeflateError::InvalidHuffmanTree),
                        }
                    }
                    Some((
                        HuffTree::<288>::build(&lengths[..hlit])?,
                        HuffTree::<32>::build(&lengths[hlit..total])?,
                    ))
                } else {
                    None
                };
                let (lit_tree, dist_tree): (&HuffTree<288>, &HuffTree<32>) = match dyn_trees.as_ref() {
                    Some((l, d)) => (l, d),
                    None => (&FIXED_LIT_TREE, &FIXED_DIST_TREE),
                };

                loop {
                    let sym = br.decode_huff(lit_tree)?;
                    if sym < 256 {
                        sink.emit(sym as u8)?;
                    } else if sym == 256 {
                        break;
                    } else {
                        let len_idx = (sym - 257) as usize;
                        if len_idx >= LEN_BASE.len() {
                            return Err(DeflateError::InvalidHuffmanTree);
                        }
                        let length =
                            LEN_BASE[len_idx] as usize + br.read_bits(LEN_EXTRA[len_idx])? as usize;
                        let dist_sym = br.decode_huff(dist_tree)? as usize;
                        if dist_sym >= DIST_BASE.len() {
                            return Err(DeflateError::InvalidDistance);
                        }
                        let dist = DIST_BASE[dist_sym] as usize
                            + br.read_bits(DIST_EXTRA[dist_sym])? as usize;
                        if dist == 0 || dist > sink.total_out || dist > 32_768 {
                            return Err(DeflateError::InvalidDistance);
                        }
                        for _ in 0..length {
                            let src_idx = sink.win_pos.wrapping_sub(dist) & 0x7FFF;
                            let b = sink.window[src_idx];
                            sink.emit(b)?;
                        }
                    }
                }
            }
            _ => return Err(DeflateError::InvalidBlockType),
        }
        if bfinal == 1 {
            break;
        }
    }

    sink.adler_a %= MOD_ADLER;
    sink.adler_b %= MOD_ADLER;
    br.align_byte();
    let t0 = br.read_u8()?;
    let t1 = br.read_u8()?;
    let t2 = br.read_u8()?;
    let t3 = br.read_u8()?;
    let expected = u32::from_be_bytes([t0, t1, t2, t3]);
    if !u32_eq_r5900((sink.adler_b << 16) | sink.adler_a, expected) {
        return Err(DeflateError::ChecksumMismatch);
    }
    Ok(sink.total_out)
}
