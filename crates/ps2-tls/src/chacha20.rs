//! Zero-allocation `#![no_std]` RFC 8439 ChaCha20-Poly1305 AEAD (`TLS_CHACHA20_POLY1305_SHA256`, `0x1303`).
//!
//! Uses 5x26-bit Poly1305 arithmetic (`u64` intermediates, zero `u128`) and ARX ChaCha20 quarter-rounds
//! for high throughput on PlayStation 2 MIPS R5900 CPUs without hardware AES acceleration.

use crate::sha256::ct_eq;

#[inline]
fn quarter_round(s: &mut [u32; 16], a: usize, b: usize, c: usize, d: usize) {
    s[a] = s[a].wrapping_add(s[b]);
    s[d] ^= s[a];
    s[d] = s[d].rotate_left(16);

    s[c] = s[c].wrapping_add(s[d]);
    s[b] ^= s[c];
    s[b] = s[b].rotate_left(12);

    s[a] = s[a].wrapping_add(s[b]);
    s[d] ^= s[a];
    s[d] = s[d].rotate_left(8);

    s[c] = s[c].wrapping_add(s[d]);
    s[b] ^= s[c];
    s[b] = s[b].rotate_left(7);
}

#[inline]
fn read_u32_le(b: &[u8]) -> u32 {
    u32::from_le_bytes([b[0], b[1], b[2], b[3]])
}

fn chacha20_block(key: &[u8; 32], counter: u32, nonce: &[u8; 12]) -> [u8; 64] {
    let init = [
        0x6170_7865,
        0x3320_646e,
        0x7962_2d32,
        0x6b20_6574,
        read_u32_le(&key[0..4]),
        read_u32_le(&key[4..8]),
        read_u32_le(&key[8..12]),
        read_u32_le(&key[12..16]),
        read_u32_le(&key[16..20]),
        read_u32_le(&key[20..24]),
        read_u32_le(&key[24..28]),
        read_u32_le(&key[28..32]),
        counter,
        read_u32_le(&nonce[0..4]),
        read_u32_le(&nonce[4..8]),
        read_u32_le(&nonce[8..12]),
    ];
    let mut s = init;
    for _ in 0..10 {
        quarter_round(&mut s, 0, 4, 8, 12);
        quarter_round(&mut s, 1, 5, 9, 13);
        quarter_round(&mut s, 2, 6, 10, 14);
        quarter_round(&mut s, 3, 7, 11, 15);
        quarter_round(&mut s, 0, 5, 10, 15);
        quarter_round(&mut s, 1, 6, 11, 12);
        quarter_round(&mut s, 2, 7, 8, 13);
        quarter_round(&mut s, 3, 4, 9, 14);
    }
    let mut out = [0u8; 64];
    for i in 0..16 {
        let w = s[i].wrapping_add(init[i]);
        out[i * 4..i * 4 + 4].copy_from_slice(&w.to_le_bytes());
    }
    out
}

fn chacha20_xor(key: &[u8; 32], mut counter: u32, nonce: &[u8; 12], data: &mut [u8]) {
    let mut pos = 0usize;
    while pos < data.len() {
        let ks = chacha20_block(key, counter, nonce);
        counter = counter.wrapping_add(1);
        let take = (data.len() - pos).min(64);
        for i in 0..take {
            data[pos + i] ^= ks[i];
        }
        pos += take;
    }
}

struct Poly1305 {
    r: [u32; 5],
    s: [u32; 4],
    h: [u32; 5],
    buf: [u8; 16],
    buf_len: usize,
}

impl Poly1305 {
    fn new(key: &[u8; 32]) -> Self {
        let r0 = read_u32_le(&key[0..4]) & 0x03FF_FFFF;
        let r1 = (read_u32_le(&key[3..7]) >> 2) & 0x03FF_FF03;
        let r2 = (read_u32_le(&key[6..10]) >> 4) & 0x03FF_C0FF;
        let r3 = (read_u32_le(&key[9..13]) >> 6) & 0x03F0_3FFF;
        let r4 = (read_u32_le(&key[12..16]) >> 8) & 0x000F_FFFF;
        Self {
            r: [r0, r1, r2, r3, r4],
            s: [
                read_u32_le(&key[16..20]),
                read_u32_le(&key[20..24]),
                read_u32_le(&key[24..28]),
                read_u32_le(&key[28..32]),
            ],
            h: [0; 5],
            buf: [0; 16],
            buf_len: 0,
        }
    }

    fn process_block(&mut self, block: &[u8; 16], hibit: u32) {
        let r0 = u64::from(self.r[0]);
        let r1 = u64::from(self.r[1]);
        let r2 = u64::from(self.r[2]);
        let r3 = u64::from(self.r[3]);
        let r4 = u64::from(self.r[4]);

        let s1 = r1 * 5;
        let s2 = r2 * 5;
        let s3 = r3 * 5;
        let s4 = r4 * 5;

        let mut h0 = u64::from(self.h[0]);
        let mut h1 = u64::from(self.h[1]);
        let mut h2 = u64::from(self.h[2]);
        let mut h3 = u64::from(self.h[3]);
        let mut h4 = u64::from(self.h[4]);

        h0 += u64::from(read_u32_le(&block[0..4]) & 0x03FF_FFFF);
        h1 += u64::from((read_u32_le(&block[3..7]) >> 2) & 0x03FF_FFFF);
        h2 += u64::from((read_u32_le(&block[6..10]) >> 4) & 0x03FF_FFFF);
        h3 += u64::from((read_u32_le(&block[9..13]) >> 6) & 0x03FF_FFFF);
        h4 += u64::from((read_u32_le(&block[12..16]) >> 8) | hibit);

        let d0 = h0 * r0 + h1 * s4 + h2 * s3 + h3 * s2 + h4 * s1;
        let mut d1 = h0 * r1 + h1 * r0 + h2 * s4 + h3 * s3 + h4 * s2;
        let mut d2 = h0 * r2 + h1 * r1 + h2 * r0 + h3 * s4 + h4 * s3;
        let mut d3 = h0 * r3 + h1 * r2 + h2 * r1 + h3 * r0 + h4 * s4;
        let mut d4 = h0 * r4 + h1 * r3 + h2 * r2 + h3 * r1 + h4 * r0;

        let mut c = d0 >> 26;
        let mut h0_new = (d0 & 0x03FF_FFFF) as u32;
        d1 += c;
        c = d1 >> 26;
        let mut h1_new = (d1 & 0x03FF_FFFF) as u32;
        d2 += c;
        c = d2 >> 26;
        let h2_new = (d2 & 0x03FF_FFFF) as u32;
        d3 += c;
        c = d3 >> 26;
        let h3_new = (d3 & 0x03FF_FFFF) as u32;
        d4 += c;
        c = d4 >> 26;
        let h4_new = (d4 & 0x03FF_FFFF) as u32;

        h0_new += (c as u32) * 5;
        let c0 = h0_new >> 26;
        h0_new &= 0x03FF_FFFF;
        h1_new += c0;

        self.h = [h0_new, h1_new, h2_new, h3_new, h4_new];
    }

    fn update(&mut self, mut data: &[u8]) {
        if self.buf_len > 0 {
            let need = 16 - self.buf_len;
            let take = data.len().min(need);
            self.buf[self.buf_len..self.buf_len + take].copy_from_slice(&data[..take]);
            self.buf_len += take;
            data = &data[take..];
            if self.buf_len == 16 {
                let blk = self.buf;
                self.process_block(&blk, 1 << 24);
                self.buf_len = 0;
            }
        }
        let (chunks, rem) = data.as_chunks::<16>();
        for blk in chunks {
            self.process_block(blk, 1 << 24);
        }
        if !rem.is_empty() {
            self.buf[..rem.len()].copy_from_slice(rem);
            self.buf_len = rem.len();
        }
    }

    fn pad16(&mut self) {
        if self.buf_len > 0 {
            let rem = 16 - self.buf_len;
            let zeros = [0u8; 16];
            self.update(&zeros[..rem]);
        }
    }

    fn finalize(mut self) -> [u8; 16] {
        if self.buf_len > 0 {
            let mut blk = [0u8; 16];
            blk[..self.buf_len].copy_from_slice(&self.buf[..self.buf_len]);
            blk[self.buf_len] = 1;
            self.process_block(&blk, 0);
        }

        let mut h0 = self.h[0];
        let mut h1 = self.h[1];
        let mut h2 = self.h[2];
        let mut h3 = self.h[3];
        let mut h4 = self.h[4];

        let mut c = h1 >> 26;
        h1 &= 0x03FF_FFFF;
        h2 += c;
        c = h2 >> 26;
        h2 &= 0x03FF_FFFF;
        h3 += c;
        c = h3 >> 26;
        h3 &= 0x03FF_FFFF;
        h4 += c;
        c = h4 >> 26;
        h4 &= 0x03FF_FFFF;
        h0 += c * 5;
        c = h0 >> 26;
        h0 &= 0x03FF_FFFF;
        h1 += c;

        let mut g0 = h0.wrapping_add(5);
        c = g0 >> 26;
        g0 &= 0x03FF_FFFF;
        let mut g1 = h1.wrapping_add(c);
        c = g1 >> 26;
        g1 &= 0x03FF_FFFF;
        let mut g2 = h2.wrapping_add(c);
        c = g2 >> 26;
        g2 &= 0x03FF_FFFF;
        let mut g3 = h3.wrapping_add(c);
        c = g3 >> 26;
        g3 &= 0x03FF_FFFF;
        let g4 = h4.wrapping_add(c).wrapping_sub(1 << 26);

        let mask = (g4 >> 31).wrapping_sub(1);
        g0 &= mask;
        g1 &= mask;
        g2 &= mask;
        g3 &= mask;
        let g4m = g4 & mask;
        let nmask = !mask;
        h0 = (h0 & nmask) | g0;
        h1 = (h1 & nmask) | g1;
        h2 = (h2 & nmask) | g2;
        h3 = (h3 & nmask) | g3;
        h4 = (h4 & nmask) | g4m;

        let f0 = u64::from(h0 | (h1 << 26)) + u64::from(self.s[0]);
        let mut f1 = u64::from((h1 >> 6) | (h2 << 20)) + u64::from(self.s[1]);
        let mut f2 = u64::from((h2 >> 12) | (h3 << 14)) + u64::from(self.s[2]);
        let mut f3 = u64::from((h3 >> 18) | (h4 << 8)) + u64::from(self.s[3]);

        f1 += f0 >> 32;
        f2 += f1 >> 32;
        f3 += f2 >> 32;

        let mut tag = [0u8; 16];
        tag[0..4].copy_from_slice(&(f0 as u32).to_le_bytes());
        tag[4..8].copy_from_slice(&(f1 as u32).to_le_bytes());
        tag[8..12].copy_from_slice(&(f2 as u32).to_le_bytes());
        tag[12..16].copy_from_slice(&(f3 as u32).to_le_bytes());
        tag
    }
}

impl Drop for Poly1305 {
    fn drop(&mut self) {
        crate::zeroize_u32(&mut self.r);
        crate::zeroize_u32(&mut self.s);
        crate::zeroize_u32(&mut self.h);
        crate::zeroize_bytes(&mut self.buf);
    }
}

fn compute_aead_tag(key: &[u8; 32], nonce: &[u8; 12], aad: &[u8], ct: &[u8]) -> [u8; 16] {
    let mut ot_block = chacha20_block(key, 0, nonce);
    let mut ot_key = [0u8; 32];
    ot_key.copy_from_slice(&ot_block[..32]);

    let mut poly = Poly1305::new(&ot_key);
    poly.update(aad);
    poly.pad16();
    poly.update(ct);
    poly.pad16();
    poly.update(&(aad.len() as u64).to_le_bytes());
    poly.update(&(ct.len() as u64).to_le_bytes());
    let tag = poly.finalize();
    crate::zeroize_bytes(&mut ot_key);
    crate::zeroize_bytes(&mut ot_block);
    tag
}

/// Encrypts `buf` in place using RFC 8439 ChaCha20-Poly1305 and returns the 16-byte authentication tag.
pub fn chacha20_poly1305_seal(
    key: &[u8; 32],
    nonce: &[u8; 12],
    aad: &[u8],
    buf: &mut [u8],
) -> [u8; 16] {
    chacha20_xor(key, 1, nonce, buf);
    compute_aead_tag(key, nonce, aad, buf)
}

/// Verifies `tag` in constant time and decrypts `buf` in place only when authentic.
pub fn chacha20_poly1305_open(
    key: &[u8; 32],
    nonce: &[u8; 12],
    aad: &[u8],
    buf: &mut [u8],
    tag: &[u8; 16],
) -> bool {
    let expected = compute_aead_tag(key, nonce, aad, buf);
    if !ct_eq(&expected, tag) {
        return false;
    }
    chacha20_xor(key, 1, nonce, buf);
    true
}
