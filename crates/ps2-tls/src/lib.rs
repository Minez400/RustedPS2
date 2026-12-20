#![no_std]
//! Pure-Rust, zero-allocation `#![no_std]` RFC 8446 TLS 1.3 client for PlayStation 2.
//!
//! Supports `TLS_CHACHA20_POLY1305_SHA256` (`0x1303`) and `TLS_AES_128_GCM_SHA256` (`0x1301`)
//! with `X25519` (`0x001d`) key exchange, SNI, ALPN, `HelloRetryRequest`, fragmented certificate
//! reassembly, and zero-alloc X.509 CN/SAN hostname inspection.

pub mod aes_gcm;
pub mod chacha20;
pub mod handshake;
pub mod handshake_msg;
pub mod key_schedule;
pub mod record;
pub mod rng;
pub mod sha256;
pub mod sig_verify;
pub mod x25519;
pub mod x509;

pub use handshake::{TlsBuffers, TlsConfig, TlsStream};
pub use record::NetStream;
pub use rng::TlsRng;
pub use x509::TlsVerifyMode;

/// Volatile zeroization helper preventing the compiler from eliding secret scrubbing on `Drop`.
#[inline(never)]
pub(crate) fn zeroize_bytes(buf: &mut [u8]) {
    for b in buf.iter_mut() {
        // Safety: `b` is a valid aligned mutable reference to a single byte inside `buf`.
        unsafe { core::ptr::write_volatile(b, 0) };
    }
    core::sync::atomic::compiler_fence(core::sync::atomic::Ordering::SeqCst);
}

#[inline(never)]
pub(crate) fn zeroize_u32(buf: &mut [u32]) {
    for w in buf.iter_mut() {
        unsafe { core::ptr::write_volatile(w, 0) };
    }
    core::sync::atomic::compiler_fence(core::sync::atomic::Ordering::SeqCst);
}

#[inline(never)]
pub(crate) fn zeroize_u64_pairs(buf: &mut [(u64, u64)]) {
    for pair in buf.iter_mut() {
        unsafe {
            core::ptr::write_volatile(&mut pair.0, 0);
            core::ptr::write_volatile(&mut pair.1, 0);
        }
    }
    core::sync::atomic::compiler_fence(core::sync::atomic::Ordering::SeqCst);
}

/// Supported TLS 1.3 AEAD cipher suites (RFC 8446 Appendix B.4).
#[repr(u16)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CipherSuite {
    /// `0x1301` — AES-128-GCM + SHA-256.
    Aes128GcmSha256 = 0x1301,
    /// `0x1303` — ChaCha20-Poly1305 + SHA-256 (preferred on R5900 MIPS without AES-NI).
    ChaCha20Poly1305Sha256 = 0x1303,
}

impl CipherSuite {
    #[inline]
    pub const fn from_u16(raw: u16) -> Option<Self> {
        match raw {
            0x1301 => Some(Self::Aes128GcmSha256),
            0x1303 => Some(Self::ChaCha20Poly1305Sha256),
            _ => None,
        }
    }

    #[inline]
    pub const fn key_len(self) -> usize {
        match self {
            Self::Aes128GcmSha256 => 16,
            Self::ChaCha20Poly1305Sha256 => 32,
        }
    }
}

/// Errors produced by the TLS 1.3 record layer, handshake state machine, or underlying transport.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TlsError {
    Io,
    Timeout,
    UnexpectedEof,
    BufferTooSmall,
    InvalidRecord,
    UnsupportedVersion,
    UnsupportedCipherSuite,
    UnsupportedKeyExchange,
    BadHandshake,
    BadCertificate,
    HostnameMismatch,
    DecryptFailed,
    BadFinishedMac,
    Alert(u8),
}
