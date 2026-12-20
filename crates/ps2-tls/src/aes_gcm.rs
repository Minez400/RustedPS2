//! Zero-allocation `#![no_std]` FIPS 197 AES-128 + NIST SP 800-38D GCM AEAD
//! (`TLS_AES_128_GCM_SHA256`, `0x1301`).

use crate::sha256::ct_eq;

const SBOX: [u8; 256] = [
    0x63, 0x7c, 0x77, 0x7b, 0xf2, 0x6b, 0x6f, 0xc5, 0x30, 0x01, 0x67, 0x2b, 0xfe, 0xd7, 0xab, 0x76,
    0xca, 0x82, 0xc9, 0x7d, 0xfa, 0x59, 0x47, 0xf0, 0xad, 0xd4, 0xa2, 0xaf, 0x9c, 0xa4, 0x72, 0xc0,
    0xb7, 0xfd, 0x93, 0x26, 0x36, 0x3f, 0xf7, 0xcc, 0x34, 0xa5, 0xe5, 0xf1, 0x71, 0xd8, 0x31, 0x15,
    0x04, 0xc7, 0x23, 0xc3, 0x18, 0x96, 0x05, 0x9a, 0x07, 0x12, 0x80, 0xe2, 0xeb, 0x27, 0xb2, 0x75,
    0x09, 0x83, 0x2c, 0x1a, 0x1b, 0x6e, 0x5a, 0xa0, 0x52, 0x3b, 0xd6, 0xb3, 0x29, 0xe3, 0x2f, 0x84,
    0x53, 0xd1, 0x00, 0xed, 0x20, 0xfc, 0xb1, 0x5b, 0x6a, 0xcb, 0xbe, 0x39, 0x4a, 0x4c, 0x58, 0xcf,
    0xd0, 0xef, 0xaa, 0xfb, 0x43, 0x4d, 0x33, 0x85, 0x45, 0xf9, 0x02, 0x7f, 0x50, 0x3c, 0x9f, 0xa8,
    0x51, 0xa3, 0x40, 0x8f, 0x92, 0x9d, 0x38, 0xf5, 0xbc, 0xb6, 0xda, 0x21, 0x10, 0xff, 0xf3, 0xd2,
    0xcd, 0x0c, 0x13, 0xec, 0x5f, 0x97, 0x44, 0x17, 0xc4, 0xa7, 0x7e, 0x3d, 0x64, 0x5d, 0x19, 0x73,
    0x60, 0x81, 0x4f, 0xdc, 0x22, 0x2a, 0x90, 0x88, 0x46, 0xee, 0xb8, 0x14, 0xde, 0x5e, 0x0b, 0xdb,
    0xe0, 0x32, 0x3a, 0x0a, 0x49, 0x06, 0x24, 0x5c, 0xc2, 0xd3, 0xac, 0x62, 0x91, 0x95, 0xe4, 0x79,
    0xe7, 0xc8, 0x37, 0x6d, 0x8d, 0xd5, 0x4e, 0xa9, 0x6c, 0x56, 0xf4, 0xea, 0x65, 0x7a, 0xae, 0x08,
    0xba, 0x78, 0x25, 0x2e, 0x1c, 0xa6, 0xb4, 0xc6, 0xe8, 0xdd, 0x74, 0x1f, 0x4b, 0xbd, 0x8b, 0x8a,
    0x70, 0x3e, 0xb5, 0x66, 0x48, 0x03, 0xf6, 0x0e, 0x61, 0x35, 0x57, 0xb9, 0x86, 0xc1, 0x1d, 0x9e,
    0xe1, 0xf8, 0x98, 0x11, 0x69, 0xd9, 0x8e, 0x94, 0x9b, 0x1e, 0x87, 0xe9, 0xce, 0x55, 0x28, 0xdf,
    0x8c, 0xa1, 0x89, 0x0d, 0xbf, 0xe6, 0x42, 0x68, 0x41, 0x99, 0x2d, 0x0f, 0xb0, 0x54, 0xbb, 0x16,
];

const RCON: [u8; 10] = [0x01, 0x02, 0x04, 0x08, 0x10, 0x20, 0x40, 0x80, 0x1B, 0x36];

#[inline]
fn xtime(x: u8) -> u8 {
    let hi = x & 0x80;
    let s = x << 1;
    if hi != 0 { s ^ 0x1B } else { s }
}

#[derive(Clone)]
struct Aes128 {
    rk: [[u8; 16]; 11],
}

impl Aes128 {
    fn new(key: &[u8; 16]) -> Self {
        let mut rk = [[0u8; 16]; 11];
        rk[0] = *key;
        for round in 1..=10 {
            let prev = rk[round - 1];
            let mut cur = [0u8; 16];
            cur[0] = prev[0] ^ SBOX[usize::from(prev[13])] ^ RCON[round - 1];
            cur[1] = prev[1] ^ SBOX[usize::from(prev[14])];
            cur[2] = prev[2] ^ SBOX[usize::from(prev[15])];
            cur[3] = prev[3] ^ SBOX[usize::from(prev[12])];
            for i in 4..16 {
                cur[i] = prev[i] ^ cur[i - 4];
            }
            rk[round] = cur;
        }
        Self { rk }
    }

    fn encrypt_block(&self, input: &[u8; 16]) -> [u8; 16] {
        let mut s = *input;
        for (dst, &rk) in s.iter_mut().zip(&self.rk[0]) {
            *dst ^= rk;
        }
        for (round, round_key) in self.rk[1..=10].iter().enumerate() {
            let round = round + 1;
            for b in &mut s {
                *b = SBOX[usize::from(*b)];
            }
            // ShiftRows (column-major layout: col c, row r -> index c*4 + r)
            let t1 = s[1];
            s[1] = s[5];
            s[5] = s[9];
            s[9] = s[13];
            s[13] = t1;

            s.swap(2, 10);
            s.swap(6, 14);

            let t3 = s[15];
            s[15] = s[11];
            s[11] = s[7];
            s[7] = s[3];
            s[3] = t3;

            if round < 10 {
                for c in 0..4 {
                    let i = c * 4;
                    let (a0, a1, a2, a3) = (s[i], s[i + 1], s[i + 2], s[i + 3]);
                    let t = a0 ^ a1 ^ a2 ^ a3;
                    s[i] ^= t ^ xtime(a0 ^ a1);
                    s[i + 1] ^= t ^ xtime(a1 ^ a2);
                    s[i + 2] ^= t ^ xtime(a2 ^ a3);
                    s[i + 3] ^= t ^ xtime(a3 ^ a0);
                }
            }
            for (dst, &rk) in s.iter_mut().zip(round_key) {
                *dst ^= rk;
            }
        }
        s
    }
}

impl Drop for Aes128 {
    fn drop(&mut self) {
        for r in &mut self.rk {
            crate::zeroize_bytes(r);
        }
    }
}

/// 4-bit GHASH polynomial reduction table for `x^128 + x^7 + x^2 + x + 1` (Shoup method).
const GHASH_REDUCE_4: [u16; 16] = [
    0x0000, 0x1C20, 0x3840, 0x2460, 0x7080, 0x6CA0, 0x48C0, 0x54E0,
    0xE100, 0xFD20, 0xD940, 0xC560, 0x9180, 0x8DA0, 0xA9C0, 0xB5E0,
];

#[inline]
fn gf128_mul_x(v: (u64, u64)) -> (u64, u64) {
    let lsb = v.1 & 1;
    let red_mask = 0u64.wrapping_sub(lsb);
    let lo = (v.1 >> 1) | (v.0 << 63);
    let hi = (v.0 >> 1) ^ (0xE100_0000_0000_0000u64 & red_mask);
    (hi, lo)
}

#[inline]
fn bytes_to_gf(b: &[u8; 16]) -> (u64, u64) {
    let hi = u64::from_be_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]);
    let lo = u64::from_be_bytes([b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]]);
    (hi, lo)
}

/// Precomputed 4-bit Shoup table (`16 * 16 = 256` bytes) for ~4x faster GHASH over `GF(2^128)`.
#[derive(Clone)]
struct GhashTable {
    m: [(u64, u64); 16],
}

impl GhashTable {
    fn new(h_bytes: &[u8; 16]) -> Self {
        let mut m = [(0u64, 0u64); 16];
        let h1 = bytes_to_gf(h_bytes);
        let h2 = gf128_mul_x(h1);
        let h4 = gf128_mul_x(h2);
        let h8 = gf128_mul_x(h4);
        m[8] = h1;
        m[4] = h2;
        m[2] = h4;
        m[1] = h8;
        let mut i = 1usize;
        while i < 16 {
            if !i.is_power_of_two() {
                let low = 1usize << i.trailing_zeros();
                let rest = i ^ low;
                m[i] = (m[low].0 ^ m[rest].0, m[low].1 ^ m[rest].1);
            }
            i += 1;
        }
        Self { m }
    }

    #[inline]
    fn mul(&self, x: (u64, u64)) -> (u64, u64) {
        let mut z_hi = 0u64;
        let mut z_lo = 0u64;
        let mut word = x.1;
        for _ in 0..16 {
            let nib = (word & 0xF) as usize;
            word >>= 4;
            let rem = (z_lo & 0xF) as usize;
            z_lo = (z_lo >> 4) | (z_hi << 60);
            z_hi = (z_hi >> 4) ^ (u64::from(GHASH_REDUCE_4[rem]) << 48);
            let entry = self.m[nib];
            z_hi ^= entry.0;
            z_lo ^= entry.1;
        }
        let mut word = x.0;
        for _ in 0..16 {
            let nib = (word & 0xF) as usize;
            word >>= 4;
            let rem = (z_lo & 0xF) as usize;
            z_lo = (z_lo >> 4) | (z_hi << 60);
            z_hi = (z_hi >> 4) ^ (u64::from(GHASH_REDUCE_4[rem]) << 48);
            let entry = self.m[nib];
            z_hi ^= entry.0;
            z_lo ^= entry.1;
        }
        (z_hi, z_lo)
    }
}

impl Drop for GhashTable {
    fn drop(&mut self) {
        crate::zeroize_u64_pairs(&mut self.m);
    }
}

struct Ghash<'a> {
    table: &'a GhashTable,
    y: (u64, u64),
}

impl<'a> Ghash<'a> {
    fn new(table: &'a GhashTable) -> Self {
        Self { table, y: (0, 0) }
    }

    fn update_block(&mut self, block: &[u8; 16]) {
        let (bh, bl) = bytes_to_gf(block);
        self.y = self.table.mul((self.y.0 ^ bh, self.y.1 ^ bl));
    }

    fn update_padded(&mut self, data: &[u8]) {
        let (chunks, rem) = data.as_chunks::<16>();
        for blk in chunks {
            self.update_block(blk);
        }
        if !rem.is_empty() {
            let mut blk = [0u8; 16];
            blk[..rem.len()].copy_from_slice(rem);
            self.update_block(&blk);
        }
    }

    fn finish_with_lens(mut self, aad_len: usize, ct_len: usize) -> [u8; 16] {
        let mut lens = [0u8; 16];
        lens[0..8].copy_from_slice(&((aad_len as u64) * 8).to_be_bytes());
        lens[8..16].copy_from_slice(&((ct_len as u64) * 8).to_be_bytes());
        self.update_block(&lens);
        let mut out = [0u8; 16];
        out[0..8].copy_from_slice(&self.y.0.to_be_bytes());
        out[8..16].copy_from_slice(&self.y.1.to_be_bytes());
        out
    }
}

/// Pre-expanded AES-128-GCM key + 4-bit Shoup GHASH table cached across TLS records.
#[derive(Clone)]
pub struct Aes128GcmKey {
    aes: Aes128,
    ghash: GhashTable,
}

impl Aes128GcmKey {
    pub fn new(key: &[u8; 16]) -> Self {
        let aes = Aes128::new(key);
        let h = aes.encrypt_block(&[0u8; 16]);
        let ghash = GhashTable::new(&h);
        Self { aes, ghash }
    }

    fn compute_tag(&self, iv: &[u8; 12], aad: &[u8], ct: &[u8]) -> [u8; 16] {
        let mut ghash = Ghash::new(&self.ghash);
        ghash.update_padded(aad);
        ghash.update_padded(ct);
        let s = ghash.finish_with_lens(aad.len(), ct.len());

        let mut j0 = [0u8; 16];
        j0[..12].copy_from_slice(iv);
        j0[15] = 1;
        let mask = self.aes.encrypt_block(&j0);
        let mut tag = [0u8; 16];
        for i in 0..16 {
            tag[i] = s[i] ^ mask[i];
        }
        tag
    }

    pub fn seal(&self, iv: &[u8; 12], aad: &[u8], buf: &mut [u8]) -> [u8; 16] {
        gctr(&self.aes, iv, buf);
        self.compute_tag(iv, aad, buf)
    }

    pub fn open(&self, iv: &[u8; 12], aad: &[u8], buf: &mut [u8], tag: &[u8; 16]) -> bool {
        let expected = self.compute_tag(iv, aad, buf);
        if !ct_eq(&expected, tag) {
            return false;
        }
        gctr(&self.aes, iv, buf);
        true
    }
}

fn gctr(aes: &Aes128, iv: &[u8; 12], data: &mut [u8]) {
    let mut counter = 2u32;
    let mut cb = [0u8; 16];
    cb[..12].copy_from_slice(iv);
    let mut pos = 0usize;
    while pos < data.len() {
        cb[12..16].copy_from_slice(&counter.to_be_bytes());
        counter = counter.wrapping_add(1);
        let ks = aes.encrypt_block(&cb);
        let take = (data.len() - pos).min(16);
        for i in 0..take {
            data[pos + i] ^= ks[i];
        }
        pos += take;
    }
}

/// Encrypts `buf` in place using AES-128-GCM and returns the 16-byte authentication tag.
pub fn aes128_gcm_seal(key: &[u8; 16], iv: &[u8; 12], aad: &[u8], buf: &mut [u8]) -> [u8; 16] {
    Aes128GcmKey::new(key).seal(iv, aad, buf)
}

/// Verifies `tag` in constant time and decrypts `buf` in place only when authentic.
pub fn aes128_gcm_open(
    key: &[u8; 16],
    iv: &[u8; 12],
    aad: &[u8],
    buf: &mut [u8],
    tag: &[u8; 16],
) -> bool {
    Aes128GcmKey::new(key).open(iv, aad, buf, tag)
}
