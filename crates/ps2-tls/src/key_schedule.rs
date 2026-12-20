//! RFC 8446 §7.1 TLS 1.3 HKDF key schedule and `Finished` MAC verification helper.

use crate::sha256::{derive_secret, hkdf_expand_label, hkdf_extract, hmac_sha256, Sha256};

/// Handshake traffic secrets derived after `ServerHello` (zeroized on drop; non-Copy/non-Debug).
pub struct HandshakeSecrets {
    pub client_handshake_secret: [u8; 32],
    pub server_handshake_secret: [u8; 32],
}

impl Drop for HandshakeSecrets {
    fn drop(&mut self) {
        crate::zeroize_bytes(&mut self.client_handshake_secret);
        crate::zeroize_bytes(&mut self.server_handshake_secret);
    }
}

/// Application traffic secrets derived after `Server Finished` (zeroized on drop; non-Copy/non-Debug).
pub struct ApplicationSecrets {
    pub client_app_secret: [u8; 32],
    pub server_app_secret: [u8; 32],
}

impl Drop for ApplicationSecrets {
    fn drop(&mut self) {
        crate::zeroize_bytes(&mut self.client_app_secret);
        crate::zeroize_bytes(&mut self.server_app_secret);
    }
}

/// Stateful RFC 8446 §7.1 SHA-256 TLS 1.3 key schedule (`Early -> Handshake -> Master`).
pub struct KeySchedule {
    secret: [u8; 32],
    empty_hash: [u8; 32],
}

impl Drop for KeySchedule {
    fn drop(&mut self) {
        crate::zeroize_bytes(&mut self.secret);
        crate::zeroize_bytes(&mut self.empty_hash);
    }
}

impl KeySchedule {
    /// Initializes the schedule with `Early Secret = HKDF-Extract(0, 0)` (non-PSK handshake).
    pub fn new() -> Self {
        let zero = [0u8; 32];
        Self {
            secret: hkdf_extract(&zero, &zero),
            empty_hash: Sha256::digest(b""),
        }
    }

    /// Advances from Early Secret to Handshake Secret using the X25519 `shared_secret`
    /// and `hello_transcript_hash = SHA256(ClientHello || ... || ServerHello)`.
    pub fn advance_handshake(
        &mut self,
        shared_secret: &[u8; 32],
        hello_transcript_hash: &[u8; 32],
    ) -> HandshakeSecrets {
        let mut derived = derive_secret(&self.secret, b"derived", &self.empty_hash);
        self.secret = hkdf_extract(&derived, shared_secret);
        crate::zeroize_bytes(&mut derived);
        HandshakeSecrets {
            client_handshake_secret: derive_secret(&self.secret, b"c hs traffic", hello_transcript_hash),
            server_handshake_secret: derive_secret(&self.secret, b"s hs traffic", hello_transcript_hash),
        }
    }

    /// Advances from Handshake Secret to Master Secret using
    /// `server_fin_hash = SHA256(ClientHello || ... || ServerFinished)`.
    pub fn advance_application(&mut self, server_fin_hash: &[u8; 32]) -> ApplicationSecrets {
        let mut derived = derive_secret(&self.secret, b"derived", &self.empty_hash);
        self.secret = hkdf_extract(&derived, &[0u8; 32]);
        crate::zeroize_bytes(&mut derived);
        ApplicationSecrets {
            client_app_secret: derive_secret(&self.secret, b"c ap traffic", server_fin_hash),
            server_app_secret: derive_secret(&self.secret, b"s ap traffic", server_fin_hash),
        }
    }
}

impl Default for KeySchedule {
    fn default() -> Self {
        Self::new()
    }
}

/// Computes RFC 8446 §4.4.4 `Finished.verify_data`:
/// `HMAC(HKDF-Expand-Label(base_key, "finished", "", 32), transcript_hash)`.
pub fn finished_verify_data(base_key: &[u8; 32], transcript_hash: &[u8; 32]) -> [u8; 32] {
    let mut finished_key = [0u8; 32];
    hkdf_expand_label(base_key, b"finished", b"", &mut finished_key);
    let mac = hmac_sha256(&finished_key, transcript_hash);
    crate::zeroize_bytes(&mut finished_key);
    mac
}

/// Computes RFC 8446 §7.2 `application_traffic_secret_N+1` for TLS 1.3 `KeyUpdate`.
pub fn update_traffic_secret(current: &[u8; 32]) -> [u8; 32] {
    let mut next = [0u8; 32];
    hkdf_expand_label(current, b"traffic upd", b"", &mut next);
    next
}
