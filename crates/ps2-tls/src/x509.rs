//! Zero-allocation `#![no_std]` strict DER ASN.1 X.509 leaf certificate inspector
//! (SAN `dNSName`/`iPAddress`, CN fallback, validity window, SPKI extraction, SHA-256 pin).

use crate::sha256::{ct_eq, Sha256};
use crate::TlsError;

/// Certificate verification policy for PlayStation 2 TLS 1.3 connections.
///
/// - `Opportunistic`: accepts any structurally valid X.509 leaf cert (verifies `CertificateVerify`
///   whenever the leaf key is Ed25519 or ECDSA P-256).
/// - `RequireHostname`: enforces RFC 6125 SAN (`dNSName`/`iPAddress`) or CN hostname match **and**
///   cryptographic `CertificateVerify` verification (Ed25519 / ECDSA P-256). Note: without a CA
///   trust store, self-signed certs for the same hostname remain possible unless pinned.
/// - `PinnedSha256(pin)`: enforces exact leaf SHA-256 pin, hostname match, and cryptographic
///   `CertificateVerify` proof of private-key possession (strong active MITM defense).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TlsVerifyMode {
    /// Accepts any structurally valid X.509 leaf certificate (maximum compatibility on console).
    Opportunistic,
    /// Enforces RFC 6125 leaf certificate SAN/CN match and cryptographic `CertificateVerify`.
    RequireHostname,
    /// Enforces exact leaf SHA-256 pin, hostname match, and cryptographic `CertificateVerify`.
    PinnedSha256([u8; 32]),
}

/// Supported leaf certificate public key extracted from `SubjectPublicKeyInfo`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LeafPublicKey {
    /// RFC 8410 Ed25519 (`1.3.101.112`) 32-byte public key.
    Ed25519([u8; 32]),
    /// SEC 1 uncompressed ECDSA P-256 (`1.2.840.10045.2.1` + `1.2.840.10045.3.1.7`) 65-byte key.
    EcdsaP256([u8; 65]),
    /// Unrecognized / unsupported key algorithm (e.g. RSA or P-384).
    Unsupported,
}

/// Optional parsed X.509 validity timestamps (seconds since 1970-01-01T00:00:00Z).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CertValidity {
    pub not_before_unix: i64,
    pub not_after_unix: i64,
}

/// Extracted metadata from a parsed X.509 leaf certificate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CertSummary {
    pub cert_sha256: [u8; 32],
    pub hostname_matched: bool,
    pub has_san: bool,
    pub public_key: LeafPublicKey,
    pub validity: Option<CertValidity>,
}

const OID_SAN: [u8; 3] = [0x55, 0x1D, 0x11]; // 2.5.29.17
const OID_CN: [u8; 3] = [0x55, 0x04, 0x03]; // 2.5.4.3
const OID_ED25519: [u8; 3] = [0x2B, 0x65, 0x70]; // 1.3.101.112
const OID_EC_PUBLIC_KEY: [u8; 7] = [0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x02, 0x01]; // 1.2.840.10045.2.1
const OID_PRIME256V1: [u8; 8] = [0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x03, 0x01, 0x07]; // 1.2.840.10045.3.1.7

/// Reads one strict ASN.1 DER TLV `(tag, value_slice, rest_slice)` rejecting non-canonical lengths.
fn read_tlv(input: &[u8]) -> Option<(u8, &[u8], &[u8])> {
    if input.len() < 2 {
        return None;
    }
    let tag = input[0];
    let len_b = input[1];
    let (len, hdr_len) = if len_b < 0x80 {
        (usize::from(len_b), 2usize)
    } else {
        let count = usize::from(len_b & 0x7F);
        // DER forbids indefinite length (0x80), lengths > 3 bytes here, and non-minimal encodings.
        if count == 0 || count > 3 || input.len() < 2 + count {
            return None;
        }
        // Reject leading zero length byte (non-canonical DER).
        if input[2] == 0 {
            return None;
        }
        let mut l = 0usize;
        for &b in &input[2..2 + count] {
            l = (l << 8) | usize::from(b);
        }
        // Reject long-form encoding for lengths < 128.
        if l < 0x80 {
            return None;
        }
        (l, 2 + count)
    };
    let end = hdr_len.checked_add(len)?;
    if end > input.len() {
        return None;
    }
    Some((tag, &input[hdr_len..end], &input[end..]))
}

/// Parses an ASCII IPv4 dotted-quad literal (`"a.b.c.d"`) into `[u8; 4]`.
fn parse_ipv4_literal(s: &str) -> Option<[u8; 4]> {
    let mut out = [0u8; 4];
    let mut idx = 0usize;
    for part in s.split('.') {
        if idx >= 4 || part.is_empty() || part.len() > 3 {
            return None;
        }
        let mut val = 0u16;
        for &b in part.as_bytes() {
            if !b.is_ascii_digit() {
                return None;
            }
            val = val * 10 + u16::from(b - b'0');
        }
        if val > 255 {
            return None;
        }
        out[idx] = val as u8;
        idx += 1;
    }
    if idx == 4 { Some(out) } else { None }
}

/// Matches an ASCII DNS hostname against a certificate SAN/CN pattern per RFC 6125 §6.4.3.
pub fn host_matches_pattern(pattern: &str, host: &str) -> bool {
    let p = pattern.trim().trim_end_matches('.');
    let h = host.trim().trim_end_matches('.');
    if p.is_empty() || h.is_empty() {
        return false;
    }
    if p.eq_ignore_ascii_case(h) {
        return true;
    }
    if let Some(rest) = p.strip_prefix("*.") {
        // Disallow top-level wildcards like `*.org` and multi-label wildcard matches.
        if !rest.contains('.') || rest.starts_with('.') || rest.contains('*') {
            return false;
        }
        let Some(dot) = h.find('.') else {
            return false;
        };
        let label = &h[..dot];
        let suffix = &h[dot + 1..];
        return !label.is_empty() && suffix.eq_ignore_ascii_case(rest);
    }
    false
}

fn parse_2digits(b: &[u8]) -> Option<u32> {
    if b.len() < 2 || !b[0].is_ascii_digit() || !b[1].is_ascii_digit() {
        return None;
    }
    Some(u32::from(b[0] - b'0') * 10 + u32::from(b[1] - b'0'))
}

fn civil_to_unix(year: i64, month: u32, day: u32, hour: u32, min: u32, sec: u32) -> Option<i64> {
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 23 || min > 59 || sec > 60 {
        return None;
    }
    // Howard Hinnant's proleptic Gregorian days-since-1970 formula.
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let m = u64::from(month);
    let d = u64::from(day);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + (doe as i64) - 719_468;
    Some(days * 86_400 + i64::from(hour) * 3600 + i64::from(min) * 60 + i64::from(sec))
}

fn parse_asn1_time(tag: u8, val: &[u8]) -> Option<i64> {
    match tag {
        // UTCTime: YYMMDDHHMMSSZ (RFC 5280 §4.1.2.5.1: 50..=99 -> 1950..=1999, 00..=49 -> 2000..=2049)
        0x17 if val.len() == 13 && val[12] == b'Z' => {
            let yy = parse_2digits(&val[0..2])?;
            let year = if yy >= 50 { 1900 + i64::from(yy) } else { 2000 + i64::from(yy) };
            let mo = parse_2digits(&val[2..4])?;
            let dd = parse_2digits(&val[4..6])?;
            let hh = parse_2digits(&val[6..8])?;
            let mm = parse_2digits(&val[8..10])?;
            let ss = parse_2digits(&val[10..12])?;
            civil_to_unix(year, mo, dd, hh, mm, ss)
        }
        // GeneralizedTime: YYYYMMDDHHMMSSZ
        0x18 if val.len() == 15 && val[14] == b'Z' => {
            let cc = parse_2digits(&val[0..2])?;
            let yy = parse_2digits(&val[2..4])?;
            let year = i64::from(cc * 100 + yy);
            let mo = parse_2digits(&val[4..6])?;
            let dd = parse_2digits(&val[6..8])?;
            let hh = parse_2digits(&val[8..10])?;
            let mm = parse_2digits(&val[10..12])?;
            let ss = parse_2digits(&val[12..14])?;
            civil_to_unix(year, mo, dd, hh, mm, ss)
        }
        _ => None,
    }
}

fn parse_validity(val_seq: &[u8]) -> Result<Option<CertValidity>, TlsError> {
    if val_seq.is_empty() {
        return Ok(None);
    }
    let (t1, v1, rest) = read_tlv(val_seq).ok_or(TlsError::BadCertificate)?;
    let (t2, v2, tail) = read_tlv(rest).ok_or(TlsError::BadCertificate)?;
    if !tail.is_empty() {
        return Err(TlsError::BadCertificate);
    }
    let nb = parse_asn1_time(t1, v1).ok_or(TlsError::BadCertificate)?;
    let na = parse_asn1_time(t2, v2).ok_or(TlsError::BadCertificate)?;
    if nb > na {
        return Err(TlsError::BadCertificate);
    }
    Ok(Some(CertValidity {
        not_before_unix: nb,
        not_after_unix: na,
    }))
}

fn parse_spki(spki_body: &[u8]) -> LeafPublicKey {
    let Some((0x30, alg_body, after_alg)) = read_tlv(spki_body) else {
        return LeafPublicKey::Unsupported;
    };
    let Some((0x06, alg_oid, alg_params)) = read_tlv(alg_body) else {
        return LeafPublicKey::Unsupported;
    };
    let Some((0x03, bit_str, _)) = read_tlv(after_alg) else {
        return LeafPublicKey::Unsupported;
    };
    if bit_str.is_empty() || bit_str[0] != 0 {
        return LeafPublicKey::Unsupported;
    }
    let key_bytes = &bit_str[1..];

    if alg_oid == OID_ED25519 && key_bytes.len() == 32 {
        let mut pk = [0u8; 32];
        pk.copy_from_slice(key_bytes);
        return LeafPublicKey::Ed25519(pk);
    }
    if alg_oid == OID_EC_PUBLIC_KEY && key_bytes.len() == 65 && key_bytes[0] == 0x04 {
        if let Some((0x06, curve_oid, _)) = read_tlv(alg_params) {
            if curve_oid == OID_PRIME256V1 {
                let mut pk = [0u8; 65];
                pk.copy_from_slice(key_bytes);
                return LeafPublicKey::EcdsaP256(pk);
            }
        }
    }
    LeafPublicKey::Unsupported
}

/// Parses an X.509 DER leaf certificate, computes its SHA-256 fingerprint, extracts SPKI &
/// validity window, and checks SAN (`dNSName` + IPv4 `iPAddress`) / CN match.
pub fn inspect_leaf_cert(der: &[u8], expected_host: &str) -> Result<CertSummary, TlsError> {
    let cert_sha256 = Sha256::digest(der);
    let (tag, cert_body, outer_rem) = read_tlv(der).ok_or(TlsError::BadCertificate)?;
    if tag != 0x30 || !outer_rem.is_empty() {
        return Err(TlsError::BadCertificate);
    }
    let (tbs_tag, mut tbs, _) = read_tlv(cert_body).ok_or(TlsError::BadCertificate)?;
    if tbs_tag != 0x30 {
        return Err(TlsError::BadCertificate);
    }

    // Optional [0] EXPLICIT version
    if tbs.first() == Some(&0xA0) {
        let (_, _, rest) = read_tlv(tbs).ok_or(TlsError::BadCertificate)?;
        tbs = rest;
    }
    // serialNumber, signature, issuer
    for _ in 0..3 {
        let (_, _, rest) = read_tlv(tbs).ok_or(TlsError::BadCertificate)?;
        tbs = rest;
    }
    // validity SEQUENCE
    let (val_tag, val_body, rest) = read_tlv(tbs).ok_or(TlsError::BadCertificate)?;
    if val_tag != 0x30 {
        return Err(TlsError::BadCertificate);
    }
    let validity = parse_validity(val_body)?;
    tbs = rest;

    // subject Name
    let (_, subject_val, rest) = read_tlv(tbs).ok_or(TlsError::BadCertificate)?;
    tbs = rest;
    // subjectPublicKeyInfo
    let (spki_tag, spki_val, mut rest) = read_tlv(tbs).ok_or(TlsError::BadCertificate)?;
    if spki_tag != 0x30 {
        return Err(TlsError::BadCertificate);
    }
    let public_key = parse_spki(spki_val);

    let expected_ip = parse_ipv4_literal(expected_host.trim());
    let mut has_san = false;
    let mut san_matched = false;
    while !rest.is_empty() {
        let (ftag, fval, next) = read_tlv(rest).ok_or(TlsError::BadCertificate)?;
        rest = next;
        if ftag == 0xA3 {
            // [3] EXPLICIT Extensions ::= SEQUENCE OF Extension
            if let Some((0x30, mut exts, _)) = read_tlv(fval) {
                while !exts.is_empty() {
                    let Some((0x30, ext_body, ext_next)) = read_tlv(exts) else {
                        break;
                    };
                    exts = ext_next;
                    let Some((0x06, oid, mut after_oid)) = read_tlv(ext_body) else {
                        continue;
                    };
                    if oid != OID_SAN {
                        continue;
                    }
                    // Optional BOOLEAN critical flag (tag 0x01)
                    if after_oid.first() == Some(&0x01) {
                        if let Some((_, _, r)) = read_tlv(after_oid) {
                            after_oid = r;
                        }
                    }
                    if let Some((0x04, octets, _)) = read_tlv(after_oid) {
                        if let Some((0x30, mut gnames, _)) = read_tlv(octets) {
                            while !gnames.is_empty() {
                                let Some((gtag, gval, gnext)) = read_tlv(gnames) else {
                                    break;
                                };
                                gnames = gnext;
                                if gtag == 0x82 {
                                    // GeneralName dNSName [2] IMPLICIT IA5String
                                    has_san = true;
                                    if expected_ip.is_none() {
                                        if let Ok(pat) = core::str::from_utf8(gval) {
                                            if host_matches_pattern(pat, expected_host) {
                                                san_matched = true;
                                            }
                                        }
                                    }
                                } else if gtag == 0x87 {
                                    // GeneralName iPAddress [7] IMPLICIT OCTET STRING (4B IPv4)
                                    has_san = true;
                                    if let Some(ip4) = expected_ip {
                                        if gval.len() == 4 && gval == ip4 {
                                            san_matched = true;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    let hostname_matched = if has_san {
        san_matched
    } else if expected_ip.is_some() {
        // RFC 6125: do not fall back to CN for raw IP literals.
        false
    } else {
        check_subject_cn(subject_val, expected_host)
    };

    Ok(CertSummary {
        cert_sha256,
        hostname_matched,
        has_san,
        public_key,
        validity,
    })
}

fn check_subject_cn(mut subject_seq: &[u8], expected_host: &str) -> bool {
    while !subject_seq.is_empty() {
        let Some((0x31, mut rdn_set, next_rdn)) = read_tlv(subject_seq) else {
            break;
        };
        subject_seq = next_rdn;
        while !rdn_set.is_empty() {
            let Some((0x30, atv, next_atv)) = read_tlv(rdn_set) else {
                break;
            };
            rdn_set = next_atv;
            let Some((0x06, oid, after_oid)) = read_tlv(atv) else {
                continue;
            };
            if oid == OID_CN {
                if let Some((_, val, _)) = read_tlv(after_oid) {
                    if let Ok(cn) = core::str::from_utf8(val) {
                        if host_matches_pattern(cn, expected_host) {
                            return true;
                        }
                    }
                }
            }
        }
    }
    false
}

/// Validates a parsed [`CertSummary`] according to the configured [`TlsVerifyMode`].
pub fn enforce_verify_mode(summary: &CertSummary, mode: TlsVerifyMode) -> Result<(), TlsError> {
    match mode {
        TlsVerifyMode::Opportunistic => Ok(()),
        TlsVerifyMode::RequireHostname => {
            if summary.hostname_matched {
                Ok(())
            } else {
                Err(TlsError::HostnameMismatch)
            }
        }
        TlsVerifyMode::PinnedSha256(pin) => {
            if !ct_eq(&summary.cert_sha256, &pin) {
                return Err(TlsError::BadCertificate);
            }
            if !summary.hostname_matched {
                return Err(TlsError::HostnameMismatch);
            }
            Ok(())
        }
    }
}
