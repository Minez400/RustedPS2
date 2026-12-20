//! RFC 8446 TLS 1.3 client handshake state machine and encrypted bidirectional [`TlsStream`].

use crate::handshake_msg::{
    build_client_hello_with_sigs, extract_cert_request_context, extract_leaf_certificate,
    parse_certificate_verify, parse_server_hello, GROUP_X25519, HS_CERTIFICATE,
    HS_CERTIFICATE_REQUEST, HS_CERTIFICATE_VERIFY, HS_ENCRYPTED_EXTENSIONS, HS_FINISHED,
    HS_KEY_UPDATE, HS_NEW_SESSION_TICKET, HS_SERVER_HELLO, OPPORTUNISTIC_SIG_ALGS,
    SIG_ECDSA_SECP256R1_SHA256, SIG_ED25519, VERIFIED_SIG_ALGS,
};
use crate::key_schedule::{finished_verify_data, update_traffic_secret, KeySchedule};
use crate::record::{
    read_raw_record, write_all_stream, write_plaintext_record, NetStream, TrafficKey,
    CONTENT_ALERT, CONTENT_APPLICATION_DATA, CONTENT_CHANGE_CIPHER_SPEC, CONTENT_HANDSHAKE,
    TLS_LEGACY_VERSION,
};
use crate::rng::TlsRng;
use crate::sha256::{ct_eq, Sha256};
use crate::sig_verify::{verify_ecdsa_p256_sha256, verify_ed25519};
use crate::x25519::{x25519_public_key, x25519_shared_secret};
use crate::x509::{enforce_verify_mode, inspect_leaf_cert, LeafPublicKey, TlsVerifyMode};
use crate::{CipherSuite, TlsError};

const HANDSHAKE_TIMEOUT_MS: u32 = 8_000;
const MAX_HANDSHAKE_RECORDS: usize = 64;
const MAX_EMPTY_RECORDS: usize = 16;
const MAX_POST_HS_RECORDS: usize = 32;

/// Configuration for initiating a TLS 1.3 client connection.
#[derive(Clone, Copy)]
pub struct TlsConfig<'a> {
    pub server_name: &'a str,
    pub alpn: &'a [&'a [u8]],
    pub verify: TlsVerifyMode,
}

/// Caller-owned static-friendly scratch buffers (~46 KB total, zero heap, zero stack bloat).
pub struct TlsBuffers {
    pub rx: [u8; 18_432],
    pub tx: [u8; 4_096],
    pub hs_reasm: [u8; 24_576],
}

impl TlsBuffers {
    pub const fn new() -> Self {
        Self {
            rx: [0u8; 18_432],
            tx: [0u8; 4_096],
            hs_reasm: [0u8; 24_576],
        }
    }
}

impl Default for TlsBuffers {
    fn default() -> Self {
        Self::new()
    }
}

/// Active RFC 8446 TLS 1.3 client stream over any [`NetStream`] transport.
pub struct TlsStream<'b, S: NetStream> {
    stream: S,
    bufs: &'b mut TlsBuffers,
    suite: CipherSuite,
    rx_key: TrafficKey,
    tx_key: TrafficKey,
    client_app_secret: [u8; 32],
    server_app_secret: [u8; 32],
    app_pos: usize,
    app_end: usize,
    post_hs_len: usize,
    eof: bool,
}

impl<S: NetStream> Drop for TlsStream<'_, S> {
    fn drop(&mut self) {
        crate::zeroize_bytes(&mut self.client_app_secret);
        crate::zeroize_bytes(&mut self.server_app_secret);
    }
}

/// Builds the 130-byte RFC 8446 §4.4.3 server `CertificateVerify` signing input:
/// `64 * 0x20 || "TLS 1.3, server CertificateVerify\0" || transcript_hash`.
fn build_server_cert_verify_input(transcript_hash: &[u8; 32]) -> [u8; 130] {
    const LABEL: &[u8; 34] = b"TLS 1.3, server CertificateVerify\0";
    let mut out = [0x20u8; 130];
    out[64..98].copy_from_slice(LABEL);
    out[98..130].copy_from_slice(transcript_hash);
    out
}

fn verify_cert_verify_sig(
    leaf_pub: LeafPublicKey,
    scheme: u16,
    sig: &[u8],
    transcript_hash: &[u8; 32],
    mode: TlsVerifyMode,
) -> Result<(), TlsError> {
    let cv_input = build_server_cert_verify_input(transcript_hash);
    match (scheme, leaf_pub) {
        (SIG_ED25519, LeafPublicKey::Ed25519(pk)) => {
            if verify_ed25519(&pk, &cv_input, sig) {
                Ok(())
            } else {
                Err(TlsError::BadCertificate)
            }
        }
        (SIG_ECDSA_SECP256R1_SHA256, LeafPublicKey::EcdsaP256(pk)) => {
            if verify_ecdsa_p256_sha256(&pk, &cv_input, sig) {
                Ok(())
            } else {
                Err(TlsError::BadCertificate)
            }
        }
        // Mismatched scheme for a supported key type is always rejected.
        (_, LeafPublicKey::Ed25519(_) | LeafPublicKey::EcdsaP256(_)) => {
            Err(TlsError::BadCertificate)
        }
        // RSA / ECDSA P-384 certificates: rejected in strict PinnedSha256 mode, accepted in
        // RequireHostname/Opportunistic (RequireHostname still enforces RFC 6125 SAN/CN match).
        (_, LeafPublicKey::Unsupported) => match mode {
            TlsVerifyMode::Opportunistic | TlsVerifyMode::RequireHostname => Ok(()),
            TlsVerifyMode::PinnedSha256(_) => Err(TlsError::BadCertificate),
        },
    }
}

impl<'b, S: NetStream> TlsStream<'b, S> {
    /// Performs a complete RFC 8446 TLS 1.3 1-RTT client handshake (with `HelloRetryRequest`,
    /// middlebox `ChangeCipherSpec` compatibility, and Ed25519/ECDSA P-256 `CertificateVerify`).
    pub fn connect(
        mut stream: S,
        cfg: TlsConfig<'_>,
        rng: &mut TlsRng,
        bufs: &'b mut TlsBuffers,
    ) -> Result<Self, TlsError> {
        let mut client_random = [0u8; 32];
        let mut session_id = [0u8; 32];
        let mut client_sk = [0u8; 32];
        rng.fill_bytes(&mut client_random);
        rng.fill_bytes(&mut session_id);
        rng.fill_bytes(&mut client_sk);
        let client_pk = x25519_public_key(client_sk);

        let sig_algs: &[u16] = match cfg.verify {
            TlsVerifyMode::Opportunistic | TlsVerifyMode::RequireHostname => &OPPORTUNISTIC_SIG_ALGS,
            TlsVerifyMode::PinnedSha256(_) => &VERIFIED_SIG_ALGS,
        };

        let mut transcript = Sha256::new();

        // 1. Send ClientHello1 (legacy_record_version = 0x0301 for middlebox compatibility)
        let ch1_len = build_client_hello_with_sigs(
            &client_random,
            &session_id,
            &client_pk,
            cfg.server_name,
            cfg.alpn,
            sig_algs,
            None,
            &mut bufs.tx,
        )?;
        write_plaintext_record(&mut stream, CONTENT_HANDSHAKE, [0x03, 0x01], &bufs.tx[..ch1_len])?;
        transcript.update(&bufs.tx[..ch1_len]);

        // 2. Read ServerHello (and handle up to 1 HelloRetryRequest per RFC 8446 §4.1.4)
        let mut reasm_pos = 0usize;
        let mut reasm_len = 0usize;
        let mut sent_ccs = false;
        let mut hs_records_seen = 0usize;
        let (suite, peer_pub) = {
            let mut hrr_suite: Option<CipherSuite> = None;
            loop {
                let (mtype, mstart, mend) = next_handshake_msg(
                    &mut stream,
                    None,
                    &mut bufs.rx,
                    &mut bufs.hs_reasm,
                    &mut reasm_pos,
                    &mut reasm_len,
                    &mut hs_records_seen,
                    HANDSHAKE_TIMEOUT_MS,
                )?;
                if mtype != HS_SERVER_HELLO {
                    crate::zeroize_bytes(&mut client_sk);
                    return Err(TlsError::BadHandshake);
                }
                let parsed = match parse_server_hello(&bufs.hs_reasm[mstart + 4..mend]) {
                    Ok(p) => p,
                    Err(e) => {
                        crate::zeroize_bytes(&mut client_sk);
                        return Err(e);
                    }
                };
                // RFC 8446 §4.1.3: ServerHello / HRR MUST echo legacy_session_id exactly.
                if parsed.legacy_session_id != session_id {
                    crate::zeroize_bytes(&mut client_sk);
                    return Err(TlsError::BadHandshake);
                }
                if parsed.is_hrr {
                    if hrr_suite.is_some() {
                        crate::zeroize_bytes(&mut client_sk);
                        return Err(TlsError::BadHandshake);
                    }
                    hrr_suite = Some(parsed.suite);
                    if let Some(grp) = parsed.hrr_selected_group {
                        if grp != GROUP_X25519 {
                            crate::zeroize_bytes(&mut client_sk);
                            return Err(TlsError::UnsupportedKeyExchange);
                        }
                    }
                    // RFC 8446 §4.1.4: HRR must request a change (cookie or selected_group).
                    if parsed.hrr_cookie.is_none() && parsed.hrr_selected_group.is_none() {
                        crate::zeroize_bytes(&mut client_sk);
                        return Err(TlsError::BadHandshake);
                    }
                    // Replace transcript with synthetic message_hash(ClientHello1) per RFC 8446 §4.4.1
                    let ch1_hash = transcript.clone().finalize();
                    transcript = Sha256::new();
                    transcript.update(&[0xFE, 0x00, 0x00, 0x20]);
                    transcript.update(&ch1_hash);
                    transcript.update(&bufs.hs_reasm[mstart..mend]);

                    // Copy optional cookie before reusing hs_reasm
                    let mut cookie_buf = [0u8; 256];
                    let cookie_opt = match parsed.hrr_cookie {
                        Some(c) if c.len() <= cookie_buf.len() => {
                            cookie_buf[..c.len()].copy_from_slice(c);
                            Some(&cookie_buf[..c.len()])
                        }
                        Some(_) => {
                            crate::zeroize_bytes(&mut client_sk);
                            return Err(TlsError::BufferTooSmall);
                        }
                        None => None,
                    };

                    // Send middlebox CCS once (RFC 8446 Appendix D.4) + ClientHello2
                    write_plaintext_record(
                        &mut stream,
                        CONTENT_CHANGE_CIPHER_SPEC,
                        TLS_LEGACY_VERSION,
                        &[1],
                    )?;
                    sent_ccs = true;
                    let ch2_len = build_client_hello_with_sigs(
                        &client_random,
                        &session_id,
                        &client_pk,
                        cfg.server_name,
                        cfg.alpn,
                        sig_algs,
                        cookie_opt,
                        &mut bufs.tx,
                    )?;
                    write_plaintext_record(
                        &mut stream,
                        CONTENT_HANDSHAKE,
                        TLS_LEGACY_VERSION,
                        &bufs.tx[..ch2_len],
                    )?;
                    transcript.update(&bufs.tx[..ch2_len]);
                    continue;
                }

                if let Some(prev_suite) = hrr_suite {
                    if parsed.suite != prev_suite {
                        crate::zeroize_bytes(&mut client_sk);
                        return Err(TlsError::BadHandshake);
                    }
                }
                let Some(peer_pk) = parsed.peer_x25519_pub else {
                    crate::zeroize_bytes(&mut client_sk);
                    return Err(TlsError::UnsupportedKeyExchange);
                };
                // No trailing unencrypted handshake bytes allowed after ServerHello in the same flight.
                if reasm_pos != reasm_len {
                    crate::zeroize_bytes(&mut client_sk);
                    return Err(TlsError::BadHandshake);
                }
                transcript.update(&bufs.hs_reasm[mstart..mend]);
                break (parsed.suite, peer_pk);
            }
        };

        // 3. Derive handshake traffic keys from X25519 shared secret + hello transcript hash
        let shared_opt = x25519_shared_secret(client_sk, peer_pub);
        crate::zeroize_bytes(&mut client_sk);
        let mut shared = shared_opt.ok_or(TlsError::UnsupportedKeyExchange)?;
        let hello_hash = transcript.clone().finalize();
        let mut ks = KeySchedule::new();
        let hs_secrets = ks.advance_handshake(&shared, &hello_hash);
        crate::zeroize_bytes(&mut shared);
        let mut rx_key = TrafficKey::from_secret(suite, &hs_secrets.server_handshake_secret);
        let mut tx_key = TrafficKey::from_secret(suite, &hs_secrets.client_handshake_secret);

        // 4. Read encrypted server handshake flight:
        //    EncryptedExtensions -> [CertificateRequest] -> Certificate -> CertificateVerify -> Finished
        let mut seen_ee = false;
        let mut seen_cert = false;
        let mut seen_cv = false;
        let mut cert_requested = false;
        let mut cert_req_ctx = [0u8; 32];
        let mut cert_req_ctx_len = 0usize;
        let mut leaf_pub = LeafPublicKey::Unsupported;
        reasm_pos = 0;
        reasm_len = 0;

        loop {
            let (mtype, mstart, mend) = next_handshake_msg(
                &mut stream,
                Some(&mut rx_key),
                &mut bufs.rx,
                &mut bufs.hs_reasm,
                &mut reasm_pos,
                &mut reasm_len,
                &mut hs_records_seen,
                HANDSHAKE_TIMEOUT_MS,
            )?;
            let msg = &bufs.hs_reasm[mstart..mend];
            let body = &msg[4..];

            match mtype {
                HS_ENCRYPTED_EXTENSIONS if !seen_ee => {
                    seen_ee = true;
                    transcript.update(msg);
                }
                HS_CERTIFICATE_REQUEST if seen_ee && !seen_cert && !cert_requested => {
                    let ctx = extract_cert_request_context(body)?;
                    if ctx.len() > cert_req_ctx.len() {
                        return Err(TlsError::BufferTooSmall);
                    }
                    cert_req_ctx[..ctx.len()].copy_from_slice(ctx);
                    cert_req_ctx_len = ctx.len();
                    cert_requested = true;
                    transcript.update(msg);
                }
                HS_CERTIFICATE if seen_ee && !seen_cert => {
                    let leaf_der = extract_leaf_certificate(body)?;
                    let summary = inspect_leaf_cert(leaf_der, cfg.server_name)?;
                    enforce_verify_mode(&summary, cfg.verify)?;
                    leaf_pub = summary.public_key;
                    seen_cert = true;
                    transcript.update(msg);
                }
                HS_CERTIFICATE_VERIFY if seen_cert && !seen_cv => {
                    let (scheme, sig) = parse_certificate_verify(body)?;
                    let cert_hash = transcript.clone().finalize();
                    verify_cert_verify_sig(leaf_pub, scheme, sig, &cert_hash, cfg.verify)?;
                    seen_cv = true;
                    transcript.update(msg);
                }
                HS_FINISHED if seen_ee && seen_cert && seen_cv => {
                    let expected = finished_verify_data(
                        &hs_secrets.server_handshake_secret,
                        &transcript.clone().finalize(),
                    );
                    if !ct_eq(body, &expected) {
                        return Err(TlsError::BadFinishedMac);
                    }
                    // No trailing handshake bytes allowed in the Server Finished record.
                    if reasm_pos != reasm_len {
                        return Err(TlsError::BadHandshake);
                    }
                    transcript.update(msg);
                    break;
                }
                _ => return Err(TlsError::BadHandshake),
            }
        }

        // 5. Derive application traffic secrets right after Server Finished (RFC 8446 §7.1)
        let server_fin_hash = transcript.clone().finalize();
        let app_secrets = ks.advance_application(&server_fin_hash);

        // 6. Send middlebox CCS (only if not already sent on HRR) + optional empty client Certificate + Client Finished
        if !sent_ccs {
            write_plaintext_record(
                &mut stream,
                CONTENT_CHANGE_CIPHER_SPEC,
                TLS_LEGACY_VERSION,
                &[1],
            )?;
        }
        if cert_requested {
            // Echo exact certificate_request_context from CertificateRequest (RFC 8446 §4.4.2).
            let body_len = 1 + cert_req_ctx_len + 3;
            let mut empty_cert = [0u8; 4 + 1 + 32 + 3];
            empty_cert[0] = HS_CERTIFICATE;
            empty_cert[1] = 0;
            empty_cert[2] = (body_len >> 8) as u8;
            empty_cert[3] = body_len as u8;
            empty_cert[4] = cert_req_ctx_len as u8;
            empty_cert[5..5 + cert_req_ctx_len].copy_from_slice(&cert_req_ctx[..cert_req_ctx_len]);
            let total = 4 + body_len;
            transcript.update(&empty_cert[..total]);
            let rlen =
                tx_key.encrypt_record(CONTENT_HANDSHAKE, &empty_cert[..total], &mut bufs.tx)?;
            write_all_stream(&mut stream, &bufs.tx[..rlen])?;
        }
        let client_verify = finished_verify_data(
            &hs_secrets.client_handshake_secret,
            &transcript.clone().finalize(),
        );
        let mut cfin = [0u8; 36];
        cfin[0] = HS_FINISHED;
        cfin[3] = 32;
        cfin[4..36].copy_from_slice(&client_verify);
        let rlen = tx_key.encrypt_record(CONTENT_HANDSHAKE, &cfin, &mut bufs.tx)?;
        write_all_stream(&mut stream, &bufs.tx[..rlen])?;

        // 7. Activate application traffic keys
        let rx_app = TrafficKey::from_secret(suite, &app_secrets.server_app_secret);
        let tx_app = TrafficKey::from_secret(suite, &app_secrets.client_app_secret);

        Ok(Self {
            stream,
            bufs,
            suite,
            rx_key: rx_app,
            tx_key: tx_app,
            client_app_secret: app_secrets.client_app_secret,
            server_app_secret: app_secrets.server_app_secret,
            app_pos: 0,
            app_end: 0,
            post_hs_len: 0,
            eof: false,
        })
    }

    #[inline]
    pub const fn cipher_suite(&self) -> CipherSuite {
        self.suite
    }

    /// Encrypts and writes all bytes of `data` as one or more TLS 1.3 `ApplicationData` records.
    pub fn write_all(&mut self, mut data: &[u8]) -> Result<(), TlsError> {
        // Reserve 5 header + 1 inner_type + 16 tag = 22 bytes inside `bufs.tx` (4096 B).
        let max_chunk = self.bufs.tx.len().saturating_sub(32);
        while !data.is_empty() {
            let take = data.len().min(max_chunk);
            let rlen = self
                .tx_key
                .encrypt_record(CONTENT_APPLICATION_DATA, &data[..take], &mut self.bufs.tx)?;
            write_all_stream(&mut self.stream, &self.bufs.tx[..rlen])?;
            data = &data[take..];
        }
        Ok(())
    }

    /// Reads decrypted application data into `out` (`Ok(0)` indicates authenticated `close_notify`).
    ///
    /// Rejects unauthenticated TCP EOF (`Err(TlsError::UnexpectedEof)`) and plaintext Alerts
    /// (`Err(TlsError::InvalidRecord)`) to prevent TLS truncation and injection attacks.
    pub fn read(&mut self, out: &mut [u8], timeout_ms: u32) -> Result<usize, TlsError> {
        if out.is_empty() {
            return Ok(0);
        }
        if self.app_pos < self.app_end {
            let take = (self.app_end - self.app_pos).min(out.len());
            out[..take].copy_from_slice(&self.bufs.rx[self.app_pos..self.app_pos + take]);
            self.app_pos += take;
            return Ok(take);
        }
        if self.eof {
            return Ok(0);
        }

        let mut empty_app_count = 0usize;
        let mut non_app_count = 0usize;
        loop {
            let (hdr, len) = read_raw_record(&mut self.stream, &mut self.bufs.rx, timeout_ms)?;
            // Post-handshake: all records MUST be encrypted ApplicationData (RFC 8446 §5).
            if hdr[0] != CONTENT_APPLICATION_DATA {
                return Err(TlsError::InvalidRecord);
            }
            let (inner_type, plen) = self
                .rx_key
                .decrypt_record(&hdr, &mut self.bufs.rx[..len])?;

            match inner_type {
                CONTENT_APPLICATION_DATA => {
                    if plen == 0 {
                        empty_app_count += 1;
                        if empty_app_count > MAX_EMPTY_RECORDS {
                            return Err(TlsError::InvalidRecord);
                        }
                        continue;
                    }
                    let take = plen.min(out.len());
                    out[..take].copy_from_slice(&self.bufs.rx[..take]);
                    self.app_pos = take;
                    self.app_end = plen;
                    return Ok(take);
                }
                CONTENT_HANDSHAKE => {
                    non_app_count += 1;
                    if non_app_count > MAX_POST_HS_RECORDS {
                        return Err(TlsError::InvalidRecord);
                    }
                    // Process fragmented or coalesced post-handshake NewSessionTicket / KeyUpdate.
                    self.handle_post_handshake(plen)?;
                }
                CONTENT_ALERT => {
                    if plen != 2 {
                        return Err(TlsError::InvalidRecord);
                    }
                    if self.bufs.rx[1] == 0 {
                        self.eof = true;
                        return Ok(0);
                    }
                    return Err(TlsError::Alert(self.bufs.rx[1]));
                }
                _ => return Err(TlsError::InvalidRecord),
            }
        }
    }

    fn handle_post_handshake(&mut self, plen: usize) -> Result<(), TlsError> {
        if plen == 0 {
            return Err(TlsError::InvalidRecord);
        }
        if self.post_hs_len + plen > self.bufs.hs_reasm.len() {
            return Err(TlsError::BufferTooSmall);
        }
        self.bufs.hs_reasm[self.post_hs_len..self.post_hs_len + plen]
            .copy_from_slice(&self.bufs.rx[..plen]);
        self.post_hs_len += plen;

        let mut pos = 0usize;
        while pos + 4 <= self.post_hs_len {
            let mtype = self.bufs.hs_reasm[pos];
            let mlen = (usize::from(self.bufs.hs_reasm[pos + 1]) << 16)
                | (usize::from(self.bufs.hs_reasm[pos + 2]) << 8)
                | usize::from(self.bufs.hs_reasm[pos + 3]);
            let total = 4usize.checked_add(mlen).ok_or(TlsError::InvalidRecord)?;
            if total > self.bufs.hs_reasm.len() {
                return Err(TlsError::BufferTooSmall);
            }
            if pos + total > self.post_hs_len {
                // Wait for remaining fragment in a subsequent CONTENT_HANDSHAKE record.
                break;
            }
            let body_start = pos + 4;
            match mtype {
                HS_KEY_UPDATE => {
                    if mlen != 1 {
                        return Err(TlsError::InvalidRecord);
                    }
                    let req = self.bufs.hs_reasm[body_start];
                    if req >= 2 {
                        return Err(TlsError::InvalidRecord);
                    }
                    // RFC 8446 §4.6.3: KeyUpdate must be the last message in its record (key changes now).
                    if pos + total != self.post_hs_len {
                        return Err(TlsError::InvalidRecord);
                    }
                    self.server_app_secret = update_traffic_secret(&self.server_app_secret);
                    self.rx_key = TrafficKey::from_secret(self.suite, &self.server_app_secret);
                    if req == 1 {
                        let ku = [HS_KEY_UPDATE, 0, 0, 1, 0];
                        let rlen = self
                            .tx_key
                            .encrypt_record(CONTENT_HANDSHAKE, &ku, &mut self.bufs.tx)?;
                        write_all_stream(&mut self.stream, &self.bufs.tx[..rlen])?;
                        self.client_app_secret = update_traffic_secret(&self.client_app_secret);
                        self.tx_key = TrafficKey::from_secret(self.suite, &self.client_app_secret);
                    }
                }
                HS_NEW_SESSION_TICKET => {
                    // Valid post-handshake ticket (stateless client ignores it).
                }
                _ => {
                    return Err(TlsError::InvalidRecord);
                }
            }
            pos += total;
        }

        if pos > 0 {
            let rem = self.post_hs_len - pos;
            if rem > 0 {
                self.bufs.hs_reasm.copy_within(pos..self.post_hs_len, 0);
            }
            self.post_hs_len = rem;
        }
        Ok(())
    }

    /// Best-effort TLS `close_notify` alert before closing the underlying TCP socket.
    pub fn close_notify(&mut self) {
        if let Ok(rlen) = self
            .tx_key
            .encrypt_record(CONTENT_ALERT, &[1, 0], &mut self.bufs.tx)
        {
            let _ = write_all_stream(&mut self.stream, &self.bufs.tx[..rlen]);
        }
        self.eof = true;
    }
}

/// Reads and reassembles the next complete TLS 1.3 handshake message across record boundaries.
#[allow(clippy::too_many_arguments)]
fn next_handshake_msg<S: NetStream>(
    stream: &mut S,
    mut rx_key: Option<&mut TrafficKey>,
    rx_buf: &mut [u8],
    reasm: &mut [u8],
    reasm_pos: &mut usize,
    reasm_len: &mut usize,
    records_seen: &mut usize,
    timeout_ms: u32,
) -> Result<(u8, usize, usize), TlsError> {
    loop {
        let avail = *reasm_len - *reasm_pos;
        if avail >= 4 {
            let p = *reasm_pos;
            let mtype = reasm[p];
            let body_len = (usize::from(reasm[p + 1]) << 16)
                | (usize::from(reasm[p + 2]) << 8)
                | usize::from(reasm[p + 3]);
            let total = 4usize.checked_add(body_len).ok_or(TlsError::BadHandshake)?;
            if total > reasm.len() {
                return Err(TlsError::BufferTooSmall);
            }
            if avail >= total {
                *reasm_pos += total;
                return Ok((mtype, p, p + total));
            }
        }

        // Compact remaining unread handshake fragment to offset 0 before reading next TLS record.
        if *reasm_pos > 0 {
            if avail > 0 {
                reasm.copy_within(*reasm_pos..*reasm_len, 0);
            }
            *reasm_pos = 0;
            *reasm_len = avail;
        }

        *records_seen += 1;
        if *records_seen > MAX_HANDSHAKE_RECORDS {
            return Err(TlsError::BadHandshake);
        }

        let (hdr, len) = read_raw_record(stream, rx_buf, timeout_ms)?;
        if hdr[0] == CONTENT_CHANGE_CIPHER_SPEC {
            // RFC 8446 §5: middlebox CCS MUST be exactly a single byte `[1]` and not mid-message.
            if len != 1 || rx_buf[0] != 1 || *reasm_len > 0 {
                return Err(TlsError::InvalidRecord);
            }
            continue;
        }
        if hdr[0] == CONTENT_ALERT {
            // Plaintext alert is only allowed before encryption keys are installed (ServerHello).
            if rx_key.is_some() {
                return Err(TlsError::InvalidRecord);
            }
            let desc = if len >= 2 { rx_buf[1] } else { 80 };
            return Err(TlsError::Alert(desc));
        }

        let (inner_type, plen) = if let Some(ref mut key) = rx_key {
            key.decrypt_record(&hdr, &mut rx_buf[..len])?
        } else {
            (hdr[0], len)
        };

        if inner_type == CONTENT_ALERT {
            let desc = if plen >= 2 { rx_buf[1] } else { 80 };
            return Err(TlsError::Alert(desc));
        }
        if inner_type != CONTENT_HANDSHAKE || plen == 0 {
            return Err(TlsError::BadHandshake);
        }
        if *reasm_len + plen > reasm.len() {
            return Err(TlsError::BufferTooSmall);
        }
        reasm[*reasm_len..*reasm_len + plen].copy_from_slice(&rx_buf[..plen]);
        *reasm_len += plen;
    }
}
