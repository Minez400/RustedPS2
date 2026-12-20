//! Constant-time zero-allocation `#![no_std]` RFC 7748 X25519 elliptic curve Diffie-Hellman.
//!
//! Uses 16-bit signed limbs (`[i64; 16]`) over `GF(2^255 - 19)` (TweetNaCl radix-2^16 arithmetic),
//! avoiding slow software `u128` multiplies on PlayStation 2 MIPS R5900 while staying branchless.

pub(crate) type Fe = [i64; 16];

/// RFC 7748 §4.1 Curve25519 basepoint (`u = 9`).
pub const X25519_BASEPOINT: [u8; 32] = {
    let mut b = [0u8; 32];
    b[0] = 9;
    b
};

/// Dedicated O(16) multiply by `(A - 2) / 4 = 121665` using 32x32->64 hardware multiplies.
#[inline]
fn fe_mul_121665(a: &Fe) -> Fe {
    let mut o = [0i64; 16];
    for i in 0..16 {
        o[i] = i64::from(a[i] as i32) * 121_665i64;
    }
    car25519(&mut o);
    car25519(&mut o);
    o
}

#[inline]
pub(crate) fn car25519(o: &mut Fe) {
    for i in 0..16 {
        o[i] += 1 << 16;
        let c = o[i] >> 16;
        if i < 15 {
            o[i + 1] += c - 1;
        } else {
            o[0] += (c - 1) * 38;
        }
        o[i] -= c << 16;
    }
}

#[inline]
fn sel25519(p: &mut Fe, q: &mut Fe, b: i64) {
    let c = !b.wrapping_sub(1);
    for i in 0..16 {
        let t = c & (p[i] ^ q[i]);
        p[i] ^= t;
        q[i] ^= t;
    }
}

pub(crate) fn unpack25519(n: &[u8; 32]) -> Fe {
    let mut o = [0i64; 16];
    for i in 0..16 {
        o[i] = i64::from(n[2 * i]) + (i64::from(n[2 * i + 1]) << 8);
    }
    o[15] &= 0x7FFF; // RFC 7748 §5: mask bit 255
    o
}

pub(crate) fn pack25519(n: &Fe) -> [u8; 32] {
    let mut t = *n;
    car25519(&mut t);
    car25519(&mut t);
    car25519(&mut t);

    let mut m = [0i64; 16];
    for _ in 0..2 {
        m[0] = t[0] - 0xFFED;
        for i in 1..15 {
            m[i] = t[i] - 0xFFFF - ((m[i - 1] >> 16) & 1);
            m[i - 1] &= 0xFFFF;
        }
        m[15] = t[15] - 0x7FFF - ((m[14] >> 16) & 1);
        let b = (m[15] >> 16) & 1;
        m[14] &= 0xFFFF;
        sel25519(&mut t, &mut m, 1 - b);
    }

    let mut out = [0u8; 32];
    for i in 0..16 {
        out[2 * i] = (t[i] & 0xFF) as u8;
        out[2 * i + 1] = ((t[i] >> 8) & 0xFF) as u8;
    }
    out
}

#[inline]
pub(crate) fn fe_add(a: &Fe, b: &Fe) -> Fe {
    let mut o = [0i64; 16];
    for i in 0..16 {
        o[i] = a[i] + b[i];
    }
    o
}

#[inline]
pub(crate) fn fe_sub(a: &Fe, b: &Fe) -> Fe {
    let mut o = [0i64; 16];
    for i in 0..16 {
        o[i] = a[i] - b[i];
    }
    o
}

pub(crate) fn fe_mul(a: &Fe, b: &Fe) -> Fe {
    // Limbs after `car25519` + add/sub stay well inside `i32` (`|x| < 2^19`), so narrowing before
    // widening lets MIPS32 / R5900 emit a single 32x32->64 `mult` instead of software `__muldi3`.
    let mut a32 = [0i32; 16];
    let mut b32 = [0i32; 16];
    for i in 0..16 {
        a32[i] = a[i] as i32;
        b32[i] = b[i] as i32;
    }
    let mut t = [0i64; 31];
    for i in 0..16 {
        let ai = i64::from(a32[i]);
        for j in 0..16 {
            t[i + j] += ai * i64::from(b32[j]);
        }
    }
    for i in 0..15 {
        t[i] += 38 * t[i + 16];
    }
    let mut o = [0i64; 16];
    o.copy_from_slice(&t[..16]);
    car25519(&mut o);
    car25519(&mut o);
    o
}

/// Symmetric squaring (`136` 32x32->64 multiplies vs `256` in general `fe_mul`).
pub(crate) fn fe_sq(a: &Fe) -> Fe {
    let mut a32 = [0i32; 16];
    for i in 0..16 {
        a32[i] = a[i] as i32;
    }
    let mut t = [0i64; 31];
    for i in 0..16 {
        let ai = i64::from(a32[i]);
        t[2 * i] += ai * ai;
        let ai2 = ai * 2;
        for j in (i + 1)..16 {
            t[i + j] += ai2 * i64::from(a32[j]);
        }
    }
    for i in 0..15 {
        t[i] += 38 * t[i + 16];
    }
    let mut o = [0i64; 16];
    o.copy_from_slice(&t[..16]);
    car25519(&mut o);
    car25519(&mut o);
    o
}

#[inline]
pub(crate) fn fe_sq_n(a: &Fe, n: usize) -> Fe {
    let mut r = *a;
    for _ in 0..n {
        r = fe_sq(&r);
    }
    r
}

/// Computes `z^(2^255 - 21)` via the standard Curve25519 addition chain (`254` sq + `11` mul
/// instead of `254` sq + `252` mul).
pub(crate) fn fe_inv(z: &Fe) -> Fe {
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
    fe_mul(&fe_sq_n(&z_250_0, 5), &z11)
}

/// Computes RFC 7748 `X25519(scalar, u_coord)` in constant time.
pub fn x25519(scalar: [u8; 32], u_coord: [u8; 32]) -> [u8; 32] {
    let mut z = scalar;
    z[0] &= 248;
    z[31] &= 127;
    z[31] |= 64;

    let x = unpack25519(&u_coord);
    let mut a: Fe = [0; 16];
    let mut b = x;
    let mut c: Fe = [0; 16];
    let mut d: Fe = [0; 16];
    a[0] = 1;
    d[0] = 1;

    for i in (0..=254).rev() {
        let bit = i64::from((z[i >> 3] >> (i & 7)) & 1);
        sel25519(&mut a, &mut b, bit);
        sel25519(&mut c, &mut d, bit);

        let e = fe_add(&a, &c);
        let a2 = fe_sub(&a, &c);
        let c2 = fe_add(&b, &d);
        let b2 = fe_sub(&b, &d);

        let d2 = fe_sq(&e);
        let f = fe_sq(&a2);
        let a3 = fe_mul(&c2, &a2);
        let c3 = fe_mul(&b2, &e);

        let e2 = fe_add(&a3, &c3);
        let a4 = fe_sub(&a3, &c3);
        let b3 = fe_sq(&a4);
        let c4 = fe_sub(&d2, &f);
        let a5 = fe_mul_121665(&c4);
        let a6 = fe_add(&a5, &d2);

        c = fe_mul(&c4, &a6);
        a = fe_mul(&d2, &f);
        d = fe_mul(&b3, &x);
        b = fe_sq(&e2);

        sel25519(&mut a, &mut b, bit);
        sel25519(&mut c, &mut d, bit);
    }

    let inv_c = fe_inv(&c);
    let res = fe_mul(&a, &inv_c);
    crate::zeroize_bytes(&mut z);
    pack25519(&res)
}

/// Derives the 32-byte X25519 public key from a 32-byte secret scalar.
#[inline]
pub fn x25519_public_key(secret: [u8; 32]) -> [u8; 32] {
    x25519(secret, X25519_BASEPOINT)
}

/// Computes the X25519 shared secret, returning `None` if the peer supplied a low-order point
/// (all-zero output per RFC 7748 §6.1).
pub fn x25519_shared_secret(secret: [u8; 32], peer_public: [u8; 32]) -> Option<[u8; 32]> {
    let shared = x25519(secret, peer_public);
    let mut acc = 0u8;
    for &b in &shared {
        acc |= b;
    }
    if acc == 0 {
        None
    } else {
        Some(shared)
    }
}
