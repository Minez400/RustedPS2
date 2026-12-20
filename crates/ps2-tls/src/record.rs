//! RFC 8446 §5 TLS 1.3 record framing, AEAD sequence-number nonce derivation, inner padding
//! stripping, and chunk-safe transport I/O (`ps2ips` 896-byte safe).

use crate::aes_gcm::Aes128GcmKey;
use crate::chacha20::{chacha20_poly1305_open, chacha20_poly1305_seal};
use crate::sha256::hkdf_expand_label;
use crate::{CipherSuite, TlsError};

pub const CONTENT_CHANGE_CIPHER_SPEC: u8 = 20;
pub const CONTENT_ALERT: u8 = 21;
pub const CONTENT_HANDSHAKE: u8 = 22;
pub const CONTENT_APPLICATION_DATA: u8 = 23;

pub const TLS_LEGACY_VERSION: [u8; 2] = [0x03, 0x03];
pub const MAX_TLS_PLAINTEXT: usize = 16_384;
pub const MAX_TLS_CIPHERTEXT: usize = 16_384 + 256;

/// Minimal blocking stream abstraction implemented for PS2 `TcpSocket` and host `std::net::TcpStream`.
pub trait NetStream {
    fn read_chunk(&mut self, dst: &mut [u8], timeout_ms: u32) -> Result<usize, TlsError>;
    fn write_chunk(&mut self, src: &[u8]) -> Result<usize, TlsError>;
}

/// Active TLS 1.3 unidirectional AEAD traffic key and 64-bit sequence counter (zeroized on drop).
pub struct TrafficKey {
    suite: CipherSuite,
    key: [u8; 32],
    aes_gcm: Option<Aes128GcmKey>,
    iv: [u8; 12],
    seq: u64,
}

impl Drop for TrafficKey {
    fn drop(&mut self) {
        crate::zeroize_bytes(&mut self.key);
        crate::zeroize_bytes(&mut self.iv);
        self.seq = 0;
    }
}

impl TrafficKey {
    /// Derives `key` and `iv` from a 32-byte traffic secret per RFC 8446 §7.3.
    pub fn from_secret(suite: CipherSuite, secret: &[u8; 32]) -> Self {
        let mut key = [0u8; 32];
        let mut iv = [0u8; 12];
        hkdf_expand_label(secret, b"key", b"", &mut key[..suite.key_len()]);
        hkdf_expand_label(secret, b"iv", b"", &mut iv);
        let aes_gcm = if suite == CipherSuite::Aes128GcmSha256 {
            let mut k16 = [0u8; 16];
            k16.copy_from_slice(&key[..16]);
            let gcm = Aes128GcmKey::new(&k16);
            crate::zeroize_bytes(&mut k16);
            Some(gcm)
        } else {
            None
        };
        Self {
            suite,
            key,
            aes_gcm,
            iv,
            seq: 0,
        }
    }

    /// Computes RFC 8446 §5.3 per-record AEAD nonce (`iv XOR padded_seqno`).
    #[inline]
    pub fn nonce_for_seq(&self) -> [u8; 12] {
        let mut nonce = self.iv;
        let seq_be = self.seq.to_be_bytes();
        for i in 0..8 {
            nonce[4 + i] ^= seq_be[i];
        }
        nonce
    }

    /// Encrypts `plaintext` with `inner_type` into a complete TLS 1.3 `TLSCiphertext` record in `out`.
    pub fn encrypt_record(
        &mut self,
        inner_type: u8,
        plaintext: &[u8],
        out: &mut [u8],
    ) -> Result<usize, TlsError> {
        self.encrypt_record_padded(inner_type, plaintext, 0, out)
    }

    /// Encrypts `plaintext` with `inner_type` and `zero_pad` trailing RFC 8446 §5.4 padding bytes.
    pub fn encrypt_record_padded(
        &mut self,
        inner_type: u8,
        plaintext: &[u8],
        zero_pad: usize,
        out: &mut [u8],
    ) -> Result<usize, TlsError> {
        let inner_len = plaintext
            .len()
            .checked_add(1)
            .and_then(|n| n.checked_add(zero_pad))
            .ok_or(TlsError::InvalidRecord)?;
        if plaintext.len() > MAX_TLS_PLAINTEXT || inner_len + 16 > MAX_TLS_CIPHERTEXT {
            return Err(TlsError::InvalidRecord);
        }
        let payload_len = inner_len + 16;
        let total_len = 5 + payload_len;
        if out.len() < total_len {
            return Err(TlsError::BufferTooSmall);
        }
        if self.seq == u64::MAX {
            return Err(TlsError::InvalidRecord);
        }

        let len_be = (payload_len as u16).to_be_bytes();
        let aad = [
            CONTENT_APPLICATION_DATA,
            TLS_LEGACY_VERSION[0],
            TLS_LEGACY_VERSION[1],
            len_be[0],
            len_be[1],
        ];
        out[..5].copy_from_slice(&aad);
        out[5..5 + plaintext.len()].copy_from_slice(plaintext);
        out[5 + plaintext.len()] = inner_type;
        if zero_pad > 0 {
            out[5 + plaintext.len() + 1..5 + inner_len].fill(0);
        }

        let nonce = self.nonce_for_seq();
        let tag = match self.suite {
            CipherSuite::ChaCha20Poly1305Sha256 => {
                chacha20_poly1305_seal(&self.key, &nonce, &aad, &mut out[5..5 + inner_len])
            }
            CipherSuite::Aes128GcmSha256 => {
                if let Some(ref gcm) = self.aes_gcm {
                    gcm.seal(&nonce, &aad, &mut out[5..5 + inner_len])
                } else {
                    let mut k16 = [0u8; 16];
                    k16.copy_from_slice(&self.key[..16]);
                    Aes128GcmKey::new(&k16).seal(&nonce, &aad, &mut out[5..5 + inner_len])
                }
            }
        };
        out[5 + inner_len..5 + inner_len + 16].copy_from_slice(&tag);
        self.seq += 1;
        Ok(total_len)
    }

    /// Decrypts a `TLSCiphertext` payload in place, strips trailing zero padding, and returns
    /// `(inner_content_type, plaintext_len)` where plaintext occupies `payload[..plaintext_len]`.
    pub fn decrypt_record(
        &mut self,
        header: &[u8; 5],
        payload: &mut [u8],
    ) -> Result<(u8, usize), TlsError> {
        if header[0] != CONTENT_APPLICATION_DATA || payload.len() < 17 || payload.len() > MAX_TLS_CIPHERTEXT
        {
            return Err(TlsError::InvalidRecord);
        }
        if self.seq == u64::MAX {
            return Err(TlsError::InvalidRecord);
        }
        let ct_len = payload.len() - 16;
        let mut tag = [0u8; 16];
        tag.copy_from_slice(&payload[ct_len..]);
        let nonce = self.nonce_for_seq();

        let ok = match self.suite {
            CipherSuite::ChaCha20Poly1305Sha256 => {
                chacha20_poly1305_open(&self.key, &nonce, header, &mut payload[..ct_len], &tag)
            }
            CipherSuite::Aes128GcmSha256 => {
                if let Some(ref gcm) = self.aes_gcm {
                    gcm.open(&nonce, header, &mut payload[..ct_len], &tag)
                } else {
                    let mut k16 = [0u8; 16];
                    k16.copy_from_slice(&self.key[..16]);
                    Aes128GcmKey::new(&k16).open(&nonce, header, &mut payload[..ct_len], &tag)
                }
            }
        };
        if !ok {
            return Err(TlsError::DecryptFailed);
        }
        self.seq += 1;

        // Strip trailing zero padding per RFC 8446 §5.4 to locate inner content type byte.
        let mut end = ct_len;
        while end > 0 && payload[end - 1] == 0 {
            end -= 1;
        }
        if end == 0 {
            return Err(TlsError::InvalidRecord);
        }
        let inner_type = payload[end - 1];
        let pt_len = end - 1;
        if pt_len > MAX_TLS_PLAINTEXT {
            return Err(TlsError::InvalidRecord);
        }
        Ok((inner_type, pt_len))
    }
}

/// Reads exactly `dst.len()` bytes across arbitrarily small chunks (safe for `ps2ips` 896 B reads)
/// with an iteration cap defending against 1-byte slowloris trickle stalls.
pub fn read_exact_stream<S: NetStream>(
    stream: &mut S,
    dst: &mut [u8],
    timeout_ms: u32,
) -> Result<(), TlsError> {
    const MAX_CHUNKS_PER_READ: usize = 2048;
    let mut got = 0usize;
    let mut chunks = 0usize;
    while got < dst.len() {
        chunks += 1;
        if chunks > MAX_CHUNKS_PER_READ {
            return Err(TlsError::Timeout);
        }
        let n = stream.read_chunk(&mut dst[got..], timeout_ms)?;
        if n == 0 {
            return Err(TlsError::UnexpectedEof);
        }
        got += n;
    }
    Ok(())
}

/// Writes all bytes of `src` across arbitrarily small chunks (safe for `ps2ips` 896 B writes).
pub fn write_all_stream<S: NetStream>(stream: &mut S, src: &[u8]) -> Result<(), TlsError> {
    let mut sent = 0usize;
    while sent < src.len() {
        let n = stream.write_chunk(&src[sent..])?;
        if n == 0 {
            return Err(TlsError::Io);
        }
        sent += n;
    }
    Ok(())
}

/// Reads one raw TLS record (`5-byte header + payload`) into `rx_buf`, returning `(header, payload_len)`.
pub fn read_raw_record<S: NetStream>(
    stream: &mut S,
    rx_buf: &mut [u8],
    timeout_ms: u32,
) -> Result<([u8; 5], usize), TlsError> {
    let mut hdr = [0u8; 5];
    read_exact_stream(stream, &mut hdr, timeout_ms)?;
    let len = usize::from(u16::from_be_bytes([hdr[3], hdr[4]]));
    if len > MAX_TLS_CIPHERTEXT {
        return Err(TlsError::InvalidRecord);
    }
    if len > rx_buf.len() {
        return Err(TlsError::BufferTooSmall);
    }
    if len > 0 {
        read_exact_stream(stream, &mut rx_buf[..len], timeout_ms)?;
    }
    Ok((hdr, len))
}

/// Sends one unencrypted TLS record (coalescing header + payload into a single write for small records).
pub fn write_plaintext_record<S: NetStream>(
    stream: &mut S,
    content_type: u8,
    legacy_ver: [u8; 2],
    payload: &[u8],
) -> Result<(), TlsError> {
    if payload.len() > MAX_TLS_PLAINTEXT {
        return Err(TlsError::InvalidRecord);
    }
    let len_be = (payload.len() as u16).to_be_bytes();
    let hdr = [content_type, legacy_ver[0], legacy_ver[1], len_be[0], len_be[1]];
    if payload.len() <= 1024 {
        let mut coalesced = [0u8; 5 + 1024];
        coalesced[..5].copy_from_slice(&hdr);
        coalesced[5..5 + payload.len()].copy_from_slice(payload);
        return write_all_stream(stream, &coalesced[..5 + payload.len()]);
    }
    write_all_stream(stream, &hdr)?;
    write_all_stream(stream, payload)
}
