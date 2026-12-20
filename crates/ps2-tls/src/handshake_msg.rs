//! RFC 8446 §4 TLS 1.3 handshake wire codecs (`ClientHello`, `ServerHello` / HRR, `Certificate`).

use crate::record::TLS_LEGACY_VERSION;
use crate::{CipherSuite, TlsError};

pub const HS_CLIENT_HELLO: u8 = 1;
pub const HS_SERVER_HELLO: u8 = 2;
pub const HS_NEW_SESSION_TICKET: u8 = 4;
pub const HS_ENCRYPTED_EXTENSIONS: u8 = 8;
pub const HS_CERTIFICATE: u8 = 11;
pub const HS_CERTIFICATE_REQUEST: u8 = 13;
pub const HS_CERTIFICATE_VERIFY: u8 = 15;
pub const HS_FINISHED: u8 = 20;
pub const HS_KEY_UPDATE: u8 = 24;

pub const GROUP_X25519: u16 = 0x001D;

/// RFC 8446 §4.1.3 SHA-256("HelloRetryRequest") sentinel carried in `ServerHello.random`.
pub const HELLO_RETRY_REQUEST_RANDOM: [u8; 32] = [
    0xCF, 0x21, 0xAD, 0x74, 0xE5, 0x9A, 0x61, 0x11, 0xBE, 0x1D, 0x8C, 0x02, 0x1E, 0x65, 0xB8, 0x91,
    0xC2, 0xA2, 0x11, 0x16, 0x7A, 0xBB, 0x8C, 0x5E, 0x07, 0x9E, 0x09, 0xE2, 0xC8, 0xA8, 0x33, 0x9C,
];

/// Parsed `ServerHello` (or `HelloRetryRequest`) fields.
pub struct ParsedServerHello<'a> {
    pub is_hrr: bool,
    pub legacy_session_id: &'a [u8],
    pub suite: CipherSuite,
    pub peer_x25519_pub: Option<[u8; 32]>,
    pub hrr_selected_group: Option<u16>,
    pub hrr_cookie: Option<&'a [u8]>,
}

pub const SIG_ECDSA_SECP256R1_SHA256: u16 = 0x0403;
pub const SIG_ED25519: u16 = 0x0807;

/// Signature schemes cryptographically verified by `ps2-tls` (`ecdsa_secp256r1_sha256`, `ed25519`).
pub const VERIFIED_SIG_ALGS: [u16; 2] = [SIG_ECDSA_SECP256R1_SHA256, SIG_ED25519];

/// Broad signature scheme list advertised in `TlsVerifyMode::Opportunistic`.
pub const OPPORTUNISTIC_SIG_ALGS: [u16; 8] = [
    SIG_ECDSA_SECP256R1_SHA256,
    SIG_ED25519,
    0x0503, // ecdsa_secp384r1_sha384
    0x0804, // rsa_pss_rsae_sha256
    0x0805, // rsa_pss_rsae_sha384
    0x0806, // rsa_pss_rsae_sha512
    0x0401, // rsa_pkcs1_sha256
    0x0501, // rsa_pkcs1_sha384
];

struct BufW<'a> {
    buf: &'a mut [u8],
    pos: usize,
}

impl<'a> BufW<'a> {
    fn new(buf: &'a mut [u8]) -> Self {
        Self { buf, pos: 0 }
    }

    fn u8(&mut self, v: u8) -> Result<(), TlsError> {
        if self.pos >= self.buf.len() {
            return Err(TlsError::BufferTooSmall);
        }
        self.buf[self.pos] = v;
        self.pos += 1;
        Ok(())
    }

    fn u16(&mut self, v: u16) -> Result<(), TlsError> {
        self.bytes(&v.to_be_bytes())
    }

    fn bytes(&mut self, data: &[u8]) -> Result<(), TlsError> {
        let end = self.pos.checked_add(data.len()).ok_or(TlsError::BufferTooSmall)?;
        if end > self.buf.len() {
            return Err(TlsError::BufferTooSmall);
        }
        self.buf[self.pos..end].copy_from_slice(data);
        self.pos = end;
        Ok(())
    }
}

fn is_ipv4_literal(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit() || b == b'.')
}

/// Serializes an RFC 8446 `ClientHello` handshake message (including 4-byte handshake header) into `out`.
pub fn build_client_hello(
    client_random: &[u8; 32],
    legacy_session_id: &[u8; 32],
    x25519_pub: &[u8; 32],
    server_name: &str,
    alpn: &[&[u8]],
    hrr_cookie: Option<&[u8]>,
    out: &mut [u8],
) -> Result<usize, TlsError> {
    build_client_hello_with_sigs(
        client_random,
        legacy_session_id,
        x25519_pub,
        server_name,
        alpn,
        &OPPORTUNISTIC_SIG_ALGS,
        hrr_cookie,
        out,
    )
}

/// Serializes an RFC 8446 `ClientHello` advertising an explicit list of `signature_algorithms`.
#[allow(clippy::too_many_arguments)]
pub fn build_client_hello_with_sigs(
    client_random: &[u8; 32],
    legacy_session_id: &[u8; 32],
    x25519_pub: &[u8; 32],
    server_name: &str,
    alpn: &[&[u8]],
    sig_algs: &[u16],
    hrr_cookie: Option<&[u8]>,
    out: &mut [u8],
) -> Result<usize, TlsError> {
    let mut w = BufW::new(out);
    w.bytes(&[HS_CLIENT_HELLO, 0, 0, 0])?; // 4-byte handshake header patched at end
    w.bytes(&TLS_LEGACY_VERSION)?;
    w.bytes(client_random)?;
    w.u8(32)?;
    w.bytes(legacy_session_id)?;

    // Cipher suites: prefer ChaCha20-Poly1305 (0x1303) on MIPS R5900, fallback AES-128-GCM (0x1301).
    w.u16(4)?;
    w.u16(CipherSuite::ChaCha20Poly1305Sha256 as u16)?;
    w.u16(CipherSuite::Aes128GcmSha256 as u16)?;

    // Legacy compression methods: [null]
    w.bytes(&[1, 0])?;

    let exts_len_pos = w.pos;
    w.u16(0)?; // extensions length patched below
    let exts_start = w.pos;

    // 1. SNI (0x0000) — omitted for raw IPv4 literals per RFC 6066 §3
    let host = server_name.trim().trim_end_matches('.');
    if !host.is_empty() && host.len() <= 253 && !is_ipv4_literal(host) {
        let name_len = host.len() as u16;
        let list_len = 1 + 2 + name_len;
        w.u16(0x0000)?;
        w.u16(2 + list_len)?;
        w.u16(list_len)?;
        w.u8(0)?; // host_name
        w.u16(name_len)?;
        w.bytes(host.as_bytes())?;
    }

    // 2. supported_groups (0x000a): x25519 (0x001d)
    w.u16(0x000A)?;
    w.u16(4)?;
    w.u16(2)?;
    w.u16(GROUP_X25519)?;

    // 3. signature_algorithms (0x000d)
    let sig_bytes = (sig_algs.len() * 2) as u16;
    w.u16(0x000D)?;
    w.u16(2 + sig_bytes)?;
    w.u16(sig_bytes)?;
    for &alg in sig_algs {
        w.u16(alg)?;
    }

    // 4. ALPN (0x0010), e.g. "http/1.1"
    if !alpn.is_empty() {
        let mut proto_list_len = 0usize;
        for p in alpn {
            if !p.is_empty() && p.len() <= 255 {
                proto_list_len += 1 + p.len();
            }
        }
        if proto_list_len > 0 && proto_list_len <= 255 {
            w.u16(0x0010)?;
            w.u16((2 + proto_list_len) as u16)?;
            w.u16(proto_list_len as u16)?;
            for p in alpn {
                if !p.is_empty() && p.len() <= 255 {
                    w.u8(p.len() as u8)?;
                    w.bytes(p)?;
                }
            }
        }
    }

    // 5. supported_versions (0x002b): TLS 1.3 (0x0304)
    w.u16(0x002B)?;
    w.u16(3)?;
    w.u8(2)?;
    w.u16(0x0304)?;

    // 6. key_share (0x0033): x25519 public key
    w.u16(0x0033)?;
    w.u16(38)?;
    w.u16(36)?;
    w.u16(GROUP_X25519)?;
    w.u16(32)?;
    w.bytes(x25519_pub)?;

    // 7. Optional HelloRetryRequest cookie (0x002c)
    if let Some(cookie) = hrr_cookie {
        if cookie.len() <= 2048 {
            w.u16(0x002C)?;
            w.u16((2 + cookie.len()) as u16)?;
            w.u16(cookie.len() as u16)?;
            w.bytes(cookie)?;
        }
    }

    let exts_len = (w.pos - exts_start) as u16;
    let total_len = w.pos;
    let body_len = total_len - 4;
    w.buf[exts_len_pos..exts_len_pos + 2].copy_from_slice(&exts_len.to_be_bytes());
    w.buf[1] = ((body_len >> 16) & 0xFF) as u8;
    w.buf[2] = ((body_len >> 8) & 0xFF) as u8;
    w.buf[3] = (body_len & 0xFF) as u8;
    Ok(total_len)
}

/// Parses a `ServerHello` or `HelloRetryRequest` handshake body (without the 4-byte handshake header).
pub fn parse_server_hello(body: &[u8]) -> Result<ParsedServerHello<'_>, TlsError> {
    if body.len() < 38 || body[0..2] != TLS_LEGACY_VERSION {
        return Err(TlsError::BadHandshake);
    }
    let is_hrr = body[2..34] == HELLO_RETRY_REQUEST_RANDOM;
    let sid_len = usize::from(body[34]);
    if sid_len > 32 {
        return Err(TlsError::BadHandshake);
    }
    let after_sid = 35 + sid_len;
    if body.len() < after_sid + 5 {
        return Err(TlsError::BadHandshake);
    }
    let legacy_session_id = &body[35..after_sid];
    let raw_suite = u16::from_be_bytes([body[after_sid], body[after_sid + 1]]);
    let suite = CipherSuite::from_u16(raw_suite).ok_or(TlsError::UnsupportedCipherSuite)?;
    if body[after_sid + 2] != 0 {
        return Err(TlsError::BadHandshake);
    }
    let exts_len = usize::from(u16::from_be_bytes([body[after_sid + 3], body[after_sid + 4]]));
    let exts_start = after_sid + 5;
    // RFC 8446 §4.1.3: extensions length must consume the entire ServerHello body.
    if exts_start + exts_len != body.len() {
        return Err(TlsError::BadHandshake);
    }

    let mut pos = exts_start;
    let end = exts_start + exts_len;
    let mut ver_ok = false;
    let mut seen_ver = false;
    let mut seen_key_share = false;
    let mut seen_cookie = false;
    let mut peer_x25519_pub = None;
    let mut hrr_selected_group = None;
    let mut hrr_cookie = None;

    while pos < end {
        if pos + 4 > end {
            return Err(TlsError::BadHandshake);
        }
        let ext_type = u16::from_be_bytes([body[pos], body[pos + 1]]);
        let ext_len = usize::from(u16::from_be_bytes([body[pos + 2], body[pos + 3]]));
        pos += 4;
        if pos + ext_len > end {
            return Err(TlsError::BadHandshake);
        }
        let ext = &body[pos..pos + ext_len];
        pos += ext_len;

        match ext_type {
            0x002B => {
                if seen_ver || ext.len() != 2 {
                    return Err(TlsError::BadHandshake);
                }
                seen_ver = true;
                if u16::from_be_bytes([ext[0], ext[1]]) == 0x0304 {
                    ver_ok = true;
                }
            }
            0x0033 => {
                if seen_key_share {
                    return Err(TlsError::BadHandshake);
                }
                seen_key_share = true;
                if is_hrr {
                    if ext.len() != 2 {
                        return Err(TlsError::BadHandshake);
                    }
                    hrr_selected_group = Some(u16::from_be_bytes([ext[0], ext[1]]));
                } else {
                    if ext.len() != 36 {
                        return Err(TlsError::BadHandshake);
                    }
                    let grp = u16::from_be_bytes([ext[0], ext[1]]);
                    let klen = u16::from_be_bytes([ext[2], ext[3]]);
                    if grp == GROUP_X25519 && klen == 32 {
                        let mut pk = [0u8; 32];
                        pk.copy_from_slice(&ext[4..36]);
                        peer_x25519_pub = Some(pk);
                    }
                }
            }
            0x002C => {
                // Cookie extension is valid ONLY inside HelloRetryRequest (RFC 8446 §4.2.2).
                if !is_hrr || seen_cookie || ext.len() < 2 {
                    return Err(TlsError::BadHandshake);
                }
                seen_cookie = true;
                let clen = usize::from(u16::from_be_bytes([ext[0], ext[1]]));
                if clen == 0 || 2 + clen != ext.len() {
                    return Err(TlsError::BadHandshake);
                }
                hrr_cookie = Some(&ext[2..2 + clen]);
            }
            // Reject unsolicited / unknown ServerHello extensions per RFC 8446 §4.2.
            _ => return Err(TlsError::BadHandshake),
        }
    }

    if !ver_ok {
        return Err(TlsError::UnsupportedVersion);
    }

    Ok(ParsedServerHello {
        is_hrr,
        legacy_session_id,
        suite,
        peer_x25519_pub,
        hrr_selected_group,
        hrr_cookie,
    })
}

/// Extracts the leaf X.509 DER certificate slice from an RFC 8446 §4.4.2 server `Certificate` body.
pub fn extract_leaf_certificate(body: &[u8]) -> Result<&[u8], TlsError> {
    if body.len() < 4 {
        return Err(TlsError::BadCertificate);
    }
    // RFC 8446 §4.4.2: server Certificate messages MUST have an empty certificate_request_context.
    if body[0] != 0 {
        return Err(TlsError::BadCertificate);
    }
    let list_len = (usize::from(body[1]) << 16)
        | (usize::from(body[2]) << 8)
        | usize::from(body[3]);
    let list_start = 4usize;
    if list_len < 5 || list_start + list_len != body.len() {
        return Err(TlsError::BadCertificate);
    }
    let cert_len = (usize::from(body[list_start]) << 16)
        | (usize::from(body[list_start + 1]) << 8)
        | usize::from(body[list_start + 2]);
    let cert_start = list_start + 3;
    if cert_len == 0 || cert_start + cert_len + 2 > list_start + list_len {
        return Err(TlsError::BadCertificate);
    }
    Ok(&body[cert_start..cert_start + cert_len])
}

/// Extracts `certificate_request_context` from an RFC 8446 §4.3.2 `CertificateRequest` body.
pub fn extract_cert_request_context(body: &[u8]) -> Result<&[u8], TlsError> {
    if body.len() < 3 {
        return Err(TlsError::BadHandshake);
    }
    let ctx_len = usize::from(body[0]);
    if 1 + ctx_len + 2 > body.len() {
        return Err(TlsError::BadHandshake);
    }
    Ok(&body[1..1 + ctx_len])
}

/// Parses an RFC 8446 §4.4.3 `CertificateVerify` body into `(signature_scheme, signature_bytes)`.
pub fn parse_certificate_verify(body: &[u8]) -> Result<(u16, &[u8]), TlsError> {
    if body.len() < 4 {
        return Err(TlsError::BadHandshake);
    }
    let scheme = u16::from_be_bytes([body[0], body[1]]);
    let sig_len = usize::from(u16::from_be_bytes([body[2], body[3]]));
    if sig_len == 0 || 4 + sig_len != body.len() {
        return Err(TlsError::BadHandshake);
    }
    Ok((scheme, &body[4..4 + sig_len]))
}
