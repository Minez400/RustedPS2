//! Zero-allocation `#![no_std]` cryptographic signature verification for TLS 1.3 `CertificateVerify`:
//! - **Ed25519** (`0x0807`, RFC 8032) reusing `GF(2^255 - 19)` radix-2^16 arithmetic from `x25519.rs`
//! - **ECDSA P-256 / SHA-256** (`0x0403`, FIPS 186-4 / SEC 1) using 32-bit CIOS Montgomery arithmetic
//!   (zero `u128` software multiplies on PlayStation 2 MIPS R5900).

use crate::sha256::{ct_eq, Sha256};
use crate::x25519::{
    car25519, fe_add, fe_inv, fe_mul, fe_sq, fe_sq_n, fe_sub, pack25519, unpack25519, Fe,
};

// ============================================================================
// FIPS 180-4 SHA-512 (required by RFC 8032 Ed25519)
// ============================================================================

const SHA512_K: [u64; 80] = [
    0x428a2f98d728ae22, 0x7137449123ef65cd, 0xb5c0fbcfec4d3b2f, 0xe9b5dba58189dbbc,
    0x3956c25bf348b538, 0x59f111f1b605d019, 0x923f82a4af194f9b, 0xab1c5ed5da6d8118,
    0xd807aa98a3030242, 0x12835b0145706fbe, 0x243185be4ee4b28c, 0x550c7dc3d5ffb4e2,
    0x72be5d74f27b896f, 0x80deb1fe3b1696b1, 0x9bdc06a725c71235, 0xc19bf174cf692694,
    0xe49b69c19ef14ad2, 0xefbe4786384f25e3, 0x0fc19dc68b8cd5b5, 0x240ca1cc77ac9c65,
    0x2de92c6f592b0275, 0x4a7484aa6ea6e483, 0x5cb0a9dcbd41fbd4, 0x76f988da831153b5,
    0x983e5152ee66dfab, 0xa831c66d2db43210, 0xb00327c898fb213f, 0xbf597fc7beef0ee4,
    0xc6e00bf33da88fc2, 0xd5a79147930aa725, 0x06ca6351e003826f, 0x142929670a0e6e70,
    0x27b70a8546d22ffc, 0x2e1b21385c26c926, 0x4d2c6dfc5ac42aed, 0x53380d139d95b3df,
    0x650a73548baf63de, 0x766a0abb3c77b2a8, 0x81c2c92e47edaee6, 0x92722c851482353b,
    0xa2bfe8a14cf10364, 0xa81a664bbc423001, 0xc24b8b70d0f89791, 0xc76c51a30654be30,
    0xd192e819d6ef5218, 0xd69906245565a910, 0xf40e35855771202a, 0x106aa07032bbd1b8,
    0x19a4c116b8d2d0c8, 0x1e376c085141ab53, 0x2748774cdf8eeb99, 0x34b0bcb5e19b48a8,
    0x391c0cb3c5c95a63, 0x4ed8aa4ae3418acb, 0x5b9cca4f7763e373, 0x682e6ff3d6b2b8a3,
    0x748f82ee5defb2fc, 0x78a5636f43172f60, 0x84c87814a1f0ab72, 0x8cc702081a6439ec,
    0x90befffa23631e28, 0xa4506cebde82bde9, 0xbef9a3f7b2c67915, 0xc67178f2e372532b,
    0xca273eceea26619c, 0xd186b8c721c0c207, 0xeada7dd6cde0eb1e, 0xf57d4f7fee6ed178,
    0x06f067aa72176fba, 0x0a637dc5a2c898a6, 0x113f9804bef90dae, 0x1b710b35131c471b,
    0x28db77f523047d84, 0x32caab7b40c72493, 0x3c9ebe0a15c9bebc, 0x431d67c49c100d4c,
    0x4cc5d4becb3e42b6, 0x597f299cfc657e2a, 0x5fcb6fab3ad6faec, 0x6c44198c4a475817,
];

const SHA512_IV: [u64; 8] = [
    0x6a09e667f3bcc908, 0xbb67ae8584caa73b, 0x3c6ef372fe94f82b, 0xa54ff53a5f1d36f1,
    0x510e527fade682d1, 0x9b05688c2b3e6c1f, 0x1f83d9abfb41bd6b, 0x5be0cd19137e2179,
];

struct Sha512 {
    state: [u64; 8],
    buf: [u8; 128],
    buf_len: usize,
    total_len: u64,
}

impl Sha512 {
    const fn new() -> Self {
        Self {
            state: SHA512_IV,
            buf: [0; 128],
            buf_len: 0,
            total_len: 0,
        }
    }

    fn update(&mut self, mut data: &[u8]) {
        self.total_len = self.total_len.wrapping_add(data.len() as u64);
        if self.buf_len > 0 {
            let take = data.len().min(128 - self.buf_len);
            self.buf[self.buf_len..self.buf_len + take].copy_from_slice(&data[..take]);
            self.buf_len += take;
            data = &data[take..];
            if self.buf_len == 128 {
                let blk = self.buf;
                sha512_compress(&mut self.state, &blk);
                self.buf_len = 0;
            }
        }
        let (chunks, rem) = data.as_chunks::<128>();
        for blk in chunks {
            sha512_compress(&mut self.state, blk);
        }
        if !rem.is_empty() {
            self.buf[..rem.len()].copy_from_slice(rem);
            self.buf_len = rem.len();
        }
    }

    fn finalize(mut self) -> [u8; 64] {
        let bit_len = u128::from(self.total_len) * 8;
        self.buf[self.buf_len] = 0x80;
        self.buf_len += 1;
        if self.buf_len > 112 {
            self.buf[self.buf_len..128].fill(0);
            let blk = self.buf;
            sha512_compress(&mut self.state, &blk);
            self.buf_len = 0;
        }
        self.buf[self.buf_len..112].fill(0);
        self.buf[112..128].copy_from_slice(&bit_len.to_be_bytes());
        let blk = self.buf;
        sha512_compress(&mut self.state, &blk);
        let mut out = [0u8; 64];
        for (i, &w) in self.state.iter().enumerate() {
            out[i * 8..i * 8 + 8].copy_from_slice(&w.to_be_bytes());
        }
        out
    }
}

fn sha512_compress(state: &mut [u64; 8], block: &[u8; 128]) {
    let mut w = [0u64; 80];
    for (i, slot) in w.iter_mut().enumerate().take(16) {
        let o = i * 8;
        *slot = u64::from_be_bytes([
            block[o],
            block[o + 1],
            block[o + 2],
            block[o + 3],
            block[o + 4],
            block[o + 5],
            block[o + 6],
            block[o + 7],
        ]);
    }
    for i in 16..80 {
        let s0 = w[i - 15].rotate_right(1) ^ w[i - 15].rotate_right(8) ^ (w[i - 15] >> 7);
        let s1 = w[i - 2].rotate_right(19) ^ w[i - 2].rotate_right(61) ^ (w[i - 2] >> 6);
        w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
    }
    let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = *state;
    for i in 0..80 {
        let s1 = e.rotate_right(14) ^ e.rotate_right(18) ^ e.rotate_right(41);
        let ch = (e & f) ^ ((!e) & g);
        let t1 = h
            .wrapping_add(s1)
            .wrapping_add(ch)
            .wrapping_add(SHA512_K[i])
            .wrapping_add(w[i]);
        let s0 = a.rotate_right(28) ^ a.rotate_right(34) ^ a.rotate_right(39);
        let maj = (a & b) ^ (a & c) ^ (b & c);
        let t2 = s0.wrapping_add(maj);
        h = g;
        g = f;
        f = e;
        e = d.wrapping_add(t1);
        d = c;
        c = b;
        b = a;
        a = t1.wrapping_add(t2);
    }
    state[0] = state[0].wrapping_add(a);
    state[1] = state[1].wrapping_add(b);
    state[2] = state[2].wrapping_add(c);
    state[3] = state[3].wrapping_add(d);
    state[4] = state[4].wrapping_add(e);
    state[5] = state[5].wrapping_add(f);
    state[6] = state[6].wrapping_add(g);
    state[7] = state[7].wrapping_add(h);
}

// ============================================================================
// RFC 8032 Ed25519 signature verification (0x0807)
// ============================================================================

const ED_D_BYTES: [u8; 32] = [
    0xa3, 0x78, 0x59, 0x13, 0xca, 0x4d, 0xeb, 0x75, 0xab, 0xd8, 0x41, 0x41, 0x4d, 0x0a, 0x70, 0x00,
    0x98, 0xe8, 0x79, 0x77, 0x79, 0x40, 0xc7, 0x8c, 0x73, 0xfe, 0x6f, 0x2b, 0xee, 0x6c, 0x03, 0x52,
];

const ED_SQRT_M1_BYTES: [u8; 32] = [
    0xb0, 0xa0, 0x0e, 0x4a, 0x27, 0x1b, 0xee, 0xc4, 0x78, 0xe4, 0x2f, 0xad, 0x06, 0x18, 0x43, 0x2f,
    0xa7, 0xd7, 0xfb, 0x3d, 0x99, 0x00, 0x4d, 0x2b, 0x0b, 0xdf, 0xc1, 0x4f, 0x80, 0x24, 0x83, 0x2b,
];

const ED_BX_BYTES: [u8; 32] = [
    0x1a, 0xd5, 0x25, 0x8f, 0x60, 0x2d, 0x56, 0xc9, 0xb2, 0xa7, 0x25, 0x95, 0x60, 0xc7, 0x2c, 0x69,
    0x5c, 0xdc, 0xd6, 0xfd, 0x31, 0xe2, 0xa4, 0xc0, 0xfe, 0x53, 0x6e, 0xcd, 0xd3, 0x36, 0x69, 0x21,
];

const ED_BY_BYTES: [u8; 32] = [
    0x58, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66,
    0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66,
];

/// Subgroup order L = 2^252 + 27742317777372353535851937790883648493 (little-endian bytes).
const ED_L: [u8; 32] = [
    0xed, 0xd3, 0xf5, 0x5c, 0x1a, 0x63, 0x12, 0x58, 0xd6, 0x9c, 0xf7, 0xa2, 0xde, 0xf9, 0xde, 0x14,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10,
];

const ED_P_BYTES: [u8; 32] = [
    0xed, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
    0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x7f,
];

#[derive(Clone, Copy)]
struct EdPoint {
    x: Fe,
    y: Fe,
    z: Fe,
    t: Fe,
}

fn fe_zero() -> Fe {
    [0; 16]
}

fn fe_one() -> Fe {
    let mut o = [0i64; 16];
    o[0] = 1;
    o
}

fn fe_neg(a: &Fe) -> Fe {
    let z = fe_zero();
    let mut r = fe_sub(&z, a);
    car25519(&mut r);
    r
}

fn fe_pow2523(z: &Fe) -> Fe {
    let z2 = fe_sq(z);
    let z8 = fe_sq(&fe_sq(&z2));
    let z9 = fe_mul(&z8, z);
    let z11 = fe_mul(&z9, &z2);
    let z_5_0 = fe_mul(&fe_sq(&z11), &z9);
    let z_10_0 = fe_mul(&fe_sq_n(&z_5_0, 5), &z_5_0);
    let z_20_0 = fe_mul(&fe_sq_n(&z_10_0, 10), &z_10_0);
    let z_40_0 = fe_mul(&fe_sq_n(&z_20_0, 20), &z_20_0);
    let z_50_0 = fe_mul(&fe_sq_n(&z_40_0, 10), &z_10_0);
    let z_100_0 = fe_mul(&fe_sq_n(&z_50_0, 50), &z_50_0);
    let z_200_0 = fe_mul(&fe_sq_n(&z_100_0, 100), &z_100_0);
    let z_250_0 = fe_mul(&fe_sq_n(&z_200_0, 50), &z_50_0);
    fe_mul(&fe_sq_n(&z_250_0, 2), z)
}

fn bytes_lt_le(a: &[u8; 32], b: &[u8; 32]) -> bool {
    let mut i = 31usize;
    loop {
        if a[i] != b[i] {
            return a[i] < b[i];
        }
        if i == 0 {
            return false;
        }
        i -= 1;
    }
}

impl EdPoint {
    fn identity() -> Self {
        Self {
            x: fe_zero(),
            y: fe_one(),
            z: fe_one(),
            t: fe_zero(),
        }
    }

    fn basepoint() -> Self {
        let x = unpack25519(&ED_BX_BYTES);
        let y = unpack25519(&ED_BY_BYTES);
        let t = fe_mul(&x, &y);
        Self {
            x,
            y,
            z: fe_one(),
            t,
        }
    }

    fn decompress(bytes: &[u8; 32]) -> Option<Self> {
        let sign = bytes[31] >> 7;
        let mut y_bytes = *bytes;
        y_bytes[31] &= 0x7F;
        // Strict canonical check: y < p = 2^255 - 19
        if !bytes_lt_le(&y_bytes, &ED_P_BYTES) {
            return None;
        }
        let y = unpack25519(&y_bytes);
        let y2 = fe_sq(&y);
        let one = fe_one();
        let d = unpack25519(&ED_D_BYTES);

        let mut u = fe_sub(&y2, &one);
        car25519(&mut u);
        let mut v = fe_add(&fe_mul(&d, &y2), &one);
        car25519(&mut v);

        // RFC 8032 §5.1.3: x = u * v^3 * (u * v^7)^((p-5)/8)
        let v2 = fe_sq(&v);
        let v3 = fe_mul(&v2, &v);
        let v6 = fe_sq(&v3);
        let v7 = fe_mul(&v6, &v);
        let uv3 = fe_mul(&u, &v3);
        let uv7 = fe_mul(&u, &v7);
        let mut x = fe_mul(&uv3, &fe_pow2523(&uv7));

        let vx2 = fe_mul(&v, &fe_sq(&x));
        let u_pack = pack25519(&u);
        let vx2_pack = pack25519(&vx2);
        if vx2_pack != u_pack {
            let neg_u_pack = pack25519(&fe_neg(&u));
            if vx2_pack != neg_u_pack {
                return None;
            }
            let sqrt_m1 = unpack25519(&ED_SQRT_M1_BYTES);
            x = fe_mul(&x, &sqrt_m1);
            let check = pack25519(&fe_mul(&v, &fe_sq(&x)));
            if check != u_pack {
                return None;
            }
        }

        let x_pack = pack25519(&x);
        let is_zero = x_pack == [0u8; 32];
        if is_zero && sign == 1 {
            return None;
        }
        if (x_pack[0] & 1) != sign {
            x = fe_neg(&x);
        }
        let t = fe_mul(&x, &y);
        Some(Self {
            x,
            y,
            z: fe_one(),
            t,
        })
    }

    fn compress(&self) -> [u8; 32] {
        let zi = fe_inv(&self.z);
        let x = fe_mul(&self.x, &zi);
        let y = fe_mul(&self.y, &zi);
        let mut out = pack25519(&y);
        let x_bytes = pack25519(&x);
        out[31] ^= (x_bytes[0] & 1) << 7;
        out
    }

    /// Complete unified twisted Edwards point addition (valid for both P + Q and P + P).
    fn add(&self, other: &Self) -> Self {
        let d = unpack25519(&ED_D_BYTES);
        let mut d2 = fe_add(&d, &d);
        car25519(&mut d2);

        let a = fe_mul(&fe_sub(&self.y, &self.x), &fe_sub(&other.y, &other.x));
        let b = fe_mul(&fe_add(&self.y, &self.x), &fe_add(&other.y, &other.x));
        let c = fe_mul(&fe_mul(&self.t, &d2), &other.t);
        let zz = fe_mul(&self.z, &other.z);
        let d_term = fe_add(&zz, &zz);
        let e = fe_sub(&b, &a);
        let f = fe_sub(&d_term, &c);
        let g = fe_add(&d_term, &c);
        let h = fe_add(&b, &a);

        Self {
            x: fe_mul(&e, &f),
            y: fe_mul(&g, &h),
            z: fe_mul(&f, &g),
            t: fe_mul(&e, &h),
        }
    }

    fn scalar_mul(&self, scalar: &[u8; 32]) -> Self {
        let mut acc = Self::identity();
        let mut base = *self;
        for &byte in scalar {
            for bit in 0..8 {
                if ((byte >> bit) & 1) != 0 {
                    acc = acc.add(&base);
                }
                base = base.add(&base);
            }
        }
        acc
    }
}

/// Reduces a 64-byte little-endian integer modulo `L` (TweetNaCl `modL`).
fn ed_mod_l(input: &[u8; 64]) -> [u8; 32] {
    let mut x = [0i64; 64];
    for (i, &b) in input.iter().enumerate() {
        x[i] = i64::from(b);
    }
    for i in (32..64).rev() {
        let mut carry = 0i64;
        for j in (i - 32)..(i - 12) {
            x[j] += carry - 16 * x[i] * i64::from(ED_L[j - (i - 32)]);
            carry = (x[j] + 128) >> 8;
            x[j] -= carry << 8;
        }
        x[i - 12] += carry;
        x[i] = 0;
    }
    let mut carry = 0i64;
    for j in 0..32 {
        x[j] += carry - (x[31] >> 4) * i64::from(ED_L[j]);
        carry = x[j] >> 8;
        x[j] &= 255;
    }
    for j in 0..32 {
        x[j] -= carry * i64::from(ED_L[j]);
    }
    let mut out = [0u8; 32];
    for i in 0..32 {
        x[i + 1] += x[i] >> 8;
        out[i] = (x[i] & 255) as u8;
    }
    out
}

/// Verifies an RFC 8032 Ed25519 signature (`64` bytes) over `msg` under 32-byte public key `pk`.
pub fn verify_ed25519(pk: &[u8; 32], msg: &[u8], sig: &[u8]) -> bool {
    if sig.len() != 64 {
        return false;
    }
    let mut r_bytes = [0u8; 32];
    let mut s_bytes = [0u8; 32];
    r_bytes.copy_from_slice(&sig[..32]);
    s_bytes.copy_from_slice(&sig[32..64]);
    // RFC 8032 §5.1.7: S must be strictly less than L.
    if !bytes_lt_le(&s_bytes, &ED_L) {
        return false;
    }
    let Some(a_pt) = EdPoint::decompress(pk) else {
        return false;
    };
    let Some(r_pt) = EdPoint::decompress(&r_bytes) else {
        return false;
    };

    let mut h = Sha512::new();
    h.update(&r_bytes);
    h.update(pk);
    h.update(msg);
    let k = ed_mod_l(&h.finalize());

    let lhs = EdPoint::basepoint().scalar_mul(&s_bytes);
    let rhs = r_pt.add(&a_pt.scalar_mul(&k));
    ct_eq(&lhs.compress(), &rhs.compress())
}

/// Signs `msg` with a 32-byte Ed25519 seed, returning `(public_key, signature)` (RFC 8032 §5.1.6).
#[doc(hidden)]
pub fn ed25519_sign_seed(seed: &[u8; 32], msg: &[u8]) -> ([u8; 32], [u8; 64]) {
    let mut h = Sha512::new();
    h.update(seed);
    let az = h.finalize();
    let mut a_scalar = [0u8; 32];
    a_scalar.copy_from_slice(&az[..32]);
    a_scalar[0] &= 248;
    a_scalar[31] &= 63;
    a_scalar[31] |= 64;
    let pk = EdPoint::basepoint().scalar_mul(&a_scalar).compress();

    let mut rh = Sha512::new();
    rh.update(&az[32..64]);
    rh.update(msg);
    let r = ed_mod_l(&rh.finalize());
    let r_bytes = EdPoint::basepoint().scalar_mul(&r).compress();

    let mut kh = Sha512::new();
    kh.update(&r_bytes);
    kh.update(&pk);
    kh.update(msg);
    let k = ed_mod_l(&kh.finalize());

    // s = (r + k * a) mod L
    let mut prod = [0u64; 64];
    for i in 0..32 {
        prod[i] = u64::from(r[i]);
    }
    for i in 0..32 {
        let ki = u64::from(k[i]);
        for j in 0..32 {
            prod[i + j] += ki * u64::from(a_scalar[j]);
        }
    }
    let mut carry = 0u64;
    let mut wide = [0u8; 64];
    for i in 0..64 {
        let v = prod[i] + carry;
        wide[i] = (v & 0xFF) as u8;
        carry = v >> 8;
    }
    let s_bytes = ed_mod_l(&wide);
    let mut sig = [0u8; 64];
    sig[..32].copy_from_slice(&r_bytes);
    sig[32..64].copy_from_slice(&s_bytes);
    (pk, sig)
}

// ============================================================================
// FIPS 186-4 / SEC 1 ECDSA P-256 (secp256r1) with SHA-256 (0x0403)
// ============================================================================

/// 256-bit unsigned integer in little-endian 32-bit limbs (`a[0]` = LSW .. `a[7]` = MSW).
type U256 = [u32; 8];

const P256_P: U256 = [
    0xFFFF_FFFF, 0xFFFF_FFFF, 0xFFFF_FFFF, 0x0000_0000,
    0x0000_0000, 0x0000_0000, 0x0000_0001, 0xFFFF_FFFF,
];

const P256_N: U256 = [
    0xFC63_2551, 0xF3B9_CAC2, 0xA717_9E84, 0xBCE6_FAAD,
    0xFFFF_FFFF, 0xFFFF_FFFF, 0x0000_0000, 0xFFFF_FFFF,
];

const P256_B: U256 = [
    0x27D2_604B, 0x3BCE_3C3E, 0xCC53_B0F6, 0x651D_06B0,
    0x7698_86BC, 0xB3EB_BD55, 0xAA3A_93E7, 0x5AC6_35D8,
];

const P256_GX: U256 = [
    0xD898_C296, 0xF4A1_3945, 0x2DEB_33A0, 0x7703_7D81,
    0x63A4_40F2, 0xF8BC_E6E5, 0xE12C_4247, 0x6B17_D1F2,
];

const P256_GY: U256 = [
    0x37BF_51F5, 0xCBB6_4068, 0x6B31_5ECE, 0x2BCE_3357,
    0x7C0F_9E16, 0x8EE7_EB4A, 0xFE1A_7F9B, 0x4FE3_42E2,
];

/// Computes `-m0^-1 mod 2^32` for any odd `m0` via 5 Newton-Raphson iterations.
const fn mont_n0_inv(m0: u32) -> u32 {
    let mut inv = 1u32;
    let mut i = 0;
    while i < 5 {
        inv = inv.wrapping_mul(2u32.wrapping_sub(m0.wrapping_mul(inv)));
        i += 1;
    }
    0u32.wrapping_sub(inv)
}

const P256_P_N0: u32 = mont_n0_inv(P256_P[0]); // == 1
const P256_N_N0: u32 = mont_n0_inv(P256_N[0]);

const fn u256_is_zero(a: &U256) -> bool {
    (a[0] | a[1] | a[2] | a[3] | a[4] | a[5] | a[6] | a[7]) == 0
}

const fn u256_gte(a: &U256, b: &U256) -> bool {
    let mut i = 7usize;
    loop {
        if a[i] != b[i] {
            return a[i] > b[i];
        }
        if i == 0 {
            return true;
        }
        i -= 1;
    }
}

fn u256_from_be_bytes(bytes: &[u8; 32]) -> U256 {
    let mut out = [0u32; 8];
    for (i, slot) in out.iter_mut().enumerate() {
        let o = (7 - i) * 4;
        *slot = u32::from_be_bytes([bytes[o], bytes[o + 1], bytes[o + 2], bytes[o + 3]]);
    }
    out
}

fn u256_add_raw(a: &U256, b: &U256) -> (U256, u32) {
    let mut out = [0u32; 8];
    let mut carry = 0u64;
    for i in 0..8 {
        let s = u64::from(a[i]) + u64::from(b[i]) + carry;
        out[i] = s as u32;
        carry = s >> 32;
    }
    (out, carry as u32)
}

fn u256_sub_raw(a: &U256, b: &U256) -> (U256, u32) {
    let mut out = [0u32; 8];
    let mut borrow = 0u64;
    for i in 0..8 {
        let ai = u64::from(a[i]);
        let bi = u64::from(b[i]) + borrow;
        if ai >= bi {
            out[i] = (ai - bi) as u32;
            borrow = 0;
        } else {
            out[i] = ((1u64 << 32) + ai - bi) as u32;
            borrow = 1;
        }
    }
    (out, borrow as u32)
}

fn add_mod(a: &U256, b: &U256, m: &U256) -> U256 {
    let (sum, carry) = u256_add_raw(a, b);
    if carry != 0 || u256_gte(&sum, m) {
        u256_sub_raw(&sum, m).0
    } else {
        sum
    }
}

fn sub_mod(a: &U256, b: &U256, m: &U256) -> U256 {
    let (diff, borrow) = u256_sub_raw(a, b);
    if borrow != 0 {
        u256_add_raw(&diff, m).0
    } else {
        diff
    }
}

/// CIOS Montgomery multiplication: computes `a * b * R^-1 mod m` (`R = 2^256`) using only 32x32->64 ops.
fn mont_mul(a: &U256, b: &U256, m: &U256, n0: u32) -> U256 {
    let mut t = [0u32; 10];
    for &ai_u32 in a {
        let ai = u64::from(ai_u32);
        let mut c = 0u64;
        for j in 0..8 {
            let v = u64::from(t[j]) + ai * u64::from(b[j]) + c;
            t[j] = v as u32;
            c = v >> 32;
        }
        let s1 = u64::from(t[8]) + c;
        t[8] = s1 as u32;
        t[9] = (s1 >> 32) as u32;

        let u = t[0].wrapping_mul(n0);
        let u64v = u64::from(u);
        let mut c2 = (u64::from(t[0]) + u64v * u64::from(m[0])) >> 32;
        for j in 1..8 {
            let v = u64::from(t[j]) + u64v * u64::from(m[j]) + c2;
            t[j - 1] = v as u32;
            c2 = v >> 32;
        }
        let s2 = u64::from(t[8]) + c2;
        t[7] = s2 as u32;
        t[8] = t[9].wrapping_add((s2 >> 32) as u32);
        t[9] = 0;
    }
    let mut res = [0u32; 8];
    res.copy_from_slice(&t[..8]);
    if t[8] != 0 || u256_gte(&res, m) {
        u256_sub_raw(&res, m).0
    } else {
        res
    }
}

/// Computes `R^2 mod m` (`2^512 mod m`) by 512 modular doublings of `1` (called once per modulus).
fn mont_r2(m: &U256) -> U256 {
    let mut r = [0u32; 8];
    r[0] = 1;
    for _ in 0..512 {
        r = add_mod(&r, &r, m);
    }
    r
}

fn mont_pow(base: &U256, exp: &U256, m: &U256, n0: u32, one_mont: &U256) -> U256 {
    let mut res = *one_mont;
    let mut cur = *base;
    for &limb in exp {
        for bit in 0..32 {
            if ((limb >> bit) & 1) != 0 {
                res = mont_mul(&res, &cur, m, n0);
            }
            cur = mont_mul(&cur, &cur, m, n0);
        }
    }
    res
}

struct P256Field {
    r2: U256,
    one: U256,
}

impl P256Field {
    fn new() -> Self {
        let r2 = mont_r2(&P256_P);
        let one_raw = [1, 0, 0, 0, 0, 0, 0, 0];
        let one = mont_mul(&one_raw, &r2, &P256_P, P256_P_N0);
        Self { r2, one }
    }

    #[inline]
    fn to_mont(&self, a: &U256) -> U256 {
        mont_mul(a, &self.r2, &P256_P, P256_P_N0)
    }

    #[inline]
    fn unmont(&self, a: &U256) -> U256 {
        let one_raw = [1, 0, 0, 0, 0, 0, 0, 0];
        mont_mul(a, &one_raw, &P256_P, P256_P_N0)
    }

    #[inline]
    fn add(&self, a: &U256, b: &U256) -> U256 {
        add_mod(a, b, &P256_P)
    }

    #[inline]
    fn sub(&self, a: &U256, b: &U256) -> U256 {
        sub_mod(a, b, &P256_P)
    }

    #[inline]
    fn mul(&self, a: &U256, b: &U256) -> U256 {
        mont_mul(a, b, &P256_P, P256_P_N0)
    }

    #[inline]
    fn sq(&self, a: &U256) -> U256 {
        mont_mul(a, a, &P256_P, P256_P_N0)
    }

    fn inv(&self, a: &U256) -> U256 {
        let two = [2, 0, 0, 0, 0, 0, 0, 0];
        let exp = u256_sub_raw(&P256_P, &two).0;
        mont_pow(a, &exp, &P256_P, P256_P_N0, &self.one)
    }
}

#[derive(Clone, Copy)]
struct P256Jac {
    x: U256,
    y: U256,
    z: U256,
    infinity: bool,
}

impl P256Jac {
    const INFINITY: Self = Self {
        x: [0; 8],
        y: [0; 8],
        z: [0; 8],
        infinity: true,
    };

    fn from_affine(f: &P256Field, x: &U256, y: &U256) -> Self {
        Self {
            x: f.to_mont(x),
            y: f.to_mont(y),
            z: f.one,
            infinity: false,
        }
    }

    /// Jacobian doubling for `a = -3` (dbl-2001-b formula).
    fn double(&self, f: &P256Field) -> Self {
        if self.infinity || u256_is_zero(&self.y) {
            return Self::INFINITY;
        }
        let delta = f.sq(&self.z);
        let gamma = f.sq(&self.y);
        let beta = f.mul(&self.x, &gamma);
        let xm_d = f.sub(&self.x, &delta);
        let xp_d = f.add(&self.x, &delta);
        let t = f.mul(&xm_d, &xp_d);
        let alpha = f.add(&f.add(&t, &t), &t); // 3 * (X - Z^2)(X + Z^2)

        let b2 = f.add(&beta, &beta);
        let b4 = f.add(&b2, &b2);
        let b8 = f.add(&b4, &b4);
        let x3 = f.sub(&f.sq(&alpha), &b8);

        let yz = f.add(&self.y, &self.z);
        let z3 = f.sub(&f.sub(&f.sq(&yz), &gamma), &delta);

        let g2 = f.sq(&gamma);
        let g4 = f.add(&g2, &g2);
        let g8 = f.add(&g4, &g4);
        let g8_2 = f.add(&g8, &g8);
        let y3 = f.sub(&f.mul(&alpha, &f.sub(&b4, &x3)), &g8_2);

        Self {
            x: x3,
            y: y3,
            z: z3,
            infinity: false,
        }
    }

    /// Complete Jacobian point addition (handles infinity, doubling, and inverse points).
    fn add(&self, other: &Self, f: &P256Field) -> Self {
        if self.infinity {
            return *other;
        }
        if other.infinity {
            return *self;
        }
        let z1z1 = f.sq(&self.z);
        let z2z2 = f.sq(&other.z);
        let u1 = f.mul(&self.x, &z2z2);
        let u2 = f.mul(&other.x, &z1z1);
        let s1 = f.mul(&self.y, &f.mul(&other.z, &z2z2));
        let s2 = f.mul(&other.y, &f.mul(&self.z, &z1z1));

        let h = f.sub(&u2, &u1);
        let r = f.sub(&s2, &s1);
        if u256_is_zero(&h) {
            if u256_is_zero(&r) {
                return self.double(f);
            }
            return Self::INFINITY;
        }

        let hh = f.sq(&h);
        let hhh = f.mul(&h, &hh);
        let v = f.mul(&u1, &hh);
        let x3 = f.sub(&f.sub(&f.sq(&r), &hhh), &f.add(&v, &v));
        let y3 = f.sub(&f.mul(&r, &f.sub(&v, &x3)), &f.mul(&s1, &hhh));
        let z3 = f.mul(&f.mul(&self.z, &other.z), &h);
        Self {
            x: x3,
            y: y3,
            z: z3,
            infinity: false,
        }
    }

    fn scalar_mul(&self, scalar: &U256, f: &P256Field) -> Self {
        let mut acc = Self::INFINITY;
        let mut base = *self;
        for &limb in scalar {
            for bit in 0..32 {
                if ((limb >> bit) & 1) != 0 {
                    acc = acc.add(&base, f);
                }
                base = base.double(f);
            }
        }
        acc
    }
}

/// Parses an ASN.1 DER `Ecdsa-Sig-Value ::= SEQUENCE { r INTEGER, s INTEGER }` strictly.
fn parse_der_ecdsa_sig(sig: &[u8]) -> Option<(U256, U256)> {
    fn read_der_tlv(data: &[u8]) -> Option<(u8, &[u8], &[u8])> {
        if data.len() < 2 {
            return None;
        }
        let tag = data[0];
        let b1 = data[1];
        let (len, hdr): (usize, usize) = if b1 < 0x80 {
            (usize::from(b1), 2)
        } else if b1 == 0x81 && data.len() >= 3 && data[2] >= 0x80 {
            (usize::from(data[2]), 3)
        } else {
            return None;
        };
        let end = hdr.checked_add(len)?;
        if end > data.len() {
            return None;
        }
        Some((tag, &data[hdr..end], &data[end..]))
    }

    fn parse_pos_int(val: &[u8]) -> Option<U256> {
        if val.is_empty() || (val[0] & 0x80) != 0 {
            return None;
        }
        // Reject non-minimal leading zero bytes (DER rule: leading 0x00 only if next byte has MSB set).
        if val.len() > 1 && val[0] == 0 && (val[1] & 0x80) == 0 {
            return None;
        }
        let stripped = if val[0] == 0 { &val[1..] } else { val };
        if stripped.is_empty() || stripped.len() > 32 {
            return None;
        }
        let mut be = [0u8; 32];
        be[32 - stripped.len()..].copy_from_slice(stripped);
        Some(u256_from_be_bytes(&be))
    }

    let (tag, body, rem) = read_der_tlv(sig)?;
    if tag != 0x30 || !rem.is_empty() {
        return None;
    }
    let (r_tag, r_val, rest) = read_der_tlv(body)?;
    let (s_tag, s_val, tail) = read_der_tlv(rest)?;
    if r_tag != 0x02 || s_tag != 0x02 || !tail.is_empty() {
        return None;
    }
    let r = parse_pos_int(r_val)?;
    let s = parse_pos_int(s_val)?;
    Some((r, s))
}

/// Verifies a DER-encoded ECDSA P-256 (`secp256r1`) SHA-256 signature (`0x0403`) against an
/// uncompressed 65-byte SEC1 public key (`0x04 || X || Y`).
pub fn verify_ecdsa_p256_sha256(pubkey_uncompressed: &[u8; 65], msg: &[u8], der_sig: &[u8]) -> bool {
    if pubkey_uncompressed[0] != 0x04 {
        return false;
    }
    let mut qx_be = [0u8; 32];
    let mut qy_be = [0u8; 32];
    qx_be.copy_from_slice(&pubkey_uncompressed[1..33]);
    qy_be.copy_from_slice(&pubkey_uncompressed[33..65]);
    let qx = u256_from_be_bytes(&qx_be);
    let qy = u256_from_be_bytes(&qy_be);
    if u256_gte(&qx, &P256_P) || u256_gte(&qy, &P256_P) {
        return false;
    }

    let f = P256Field::new();
    // Verify public key Q lies on secp256r1: y^2 == x^3 - 3x + b (mod p)
    let qx_m = f.to_mont(&qx);
    let qy_m = f.to_mont(&qy);
    let b_m = f.to_mont(&P256_B);
    let lhs = f.sq(&qy_m);
    let x3 = f.mul(&f.sq(&qx_m), &qx_m);
    let three_x = f.add(&f.add(&qx_m, &qx_m), &qx_m);
    let rhs = f.add(&f.sub(&x3, &three_x), &b_m);
    if lhs != rhs {
        return false;
    }

    let Some((r, s)) = parse_der_ecdsa_sig(der_sig) else {
        return false;
    };
    if u256_is_zero(&r) || u256_gte(&r, &P256_N) || u256_is_zero(&s) || u256_gte(&s, &P256_N) {
        return false;
    }

    let digest = Sha256::digest(msg);
    let mut z = u256_from_be_bytes(&digest);
    if u256_gte(&z, &P256_N) {
        z = u256_sub_raw(&z, &P256_N).0;
    }

    // Scalar arithmetic modulo P256_N using CIOS Montgomery
    let r2_n = mont_r2(&P256_N);
    let one_raw = [1, 0, 0, 0, 0, 0, 0, 0];
    let one_n = mont_mul(&one_raw, &r2_n, &P256_N, P256_N_N0);
    let s_m = mont_mul(&s, &r2_n, &P256_N, P256_N_N0);
    let n_minus_2 = u256_sub_raw(&P256_N, &[2, 0, 0, 0, 0, 0, 0, 0]).0;
    let w_m = mont_pow(&s_m, &n_minus_2, &P256_N, P256_N_N0, &one_n);

    let z_m = mont_mul(&z, &r2_n, &P256_N, P256_N_N0);
    let r_m = mont_mul(&r, &r2_n, &P256_N, P256_N_N0);
    let u1 = mont_mul(&mont_mul(&z_m, &w_m, &P256_N, P256_N_N0), &one_raw, &P256_N, P256_N_N0);
    let u2 = mont_mul(&mont_mul(&r_m, &w_m, &P256_N, P256_N_N0), &one_raw, &P256_N, P256_N_N0);

    let g_pt = P256Jac::from_affine(&f, &P256_GX, &P256_GY);
    let q_pt = P256Jac::from_affine(&f, &qx, &qy);
    let pt = g_pt.scalar_mul(&u1, &f).add(&q_pt.scalar_mul(&u2, &f), &f);
    if pt.infinity || u256_is_zero(&pt.z) {
        return false;
    }

    let z_inv = f.inv(&pt.z);
    let z_inv2 = f.sq(&z_inv);
    let mut x_aff = f.unmont(&f.mul(&pt.x, &z_inv2));
    if u256_gte(&x_aff, &P256_N) {
        x_aff = u256_sub_raw(&x_aff, &P256_N).0;
    }
    x_aff == r
}
