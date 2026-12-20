#![forbid(unsafe_code)]
//! Primitivas zero-alloc para autenticacao Ed25519, E2EE (ChaCha20-Poly1305)
//! e criptografia vinculada ao MAC do PS2 usando `ps2_tls`.

use ps2_tls::chacha20::{chacha20_poly1305_open, chacha20_poly1305_seal};
use ps2_tls::rng::TlsRng;
use ps2_tls::sha256::{hkdf_expand, hkdf_extract, hmac_sha256, Sha256};
use ps2_tls::sig_verify::ed25519_sign_seed;

const HEX_LOWER: &[u8; 16] = b"0123456789abcdef";
const HEX_UPPER: &[u8; 16] = b"0123456789ABCDEF";
const AUTH_ROUNDS: usize = 256;

#[derive(Clone, Copy)]
pub struct Text<const N: usize> {
    pub buf: [u8; N],
    pub len: usize,
}

impl<const N: usize> Text<N> {
    pub const fn empty() -> Self {
        Self { buf: [0; N], len: 0 }
    }

    pub fn from(s: &str) -> Self {
        let mut t = Self::empty();
        for ch in s.chars() {
            t.push_char(ch);
        }
        t
    }

    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.buf[..self.len]).unwrap_or("")
    }

    pub fn push(&mut self, b: u8) {
        if self.len < N {
            self.buf[self.len] = if (32..127).contains(&b) { b } else { b'?' };
            self.len += 1;
        }
    }

    pub fn push_char(&mut self, ch: char) {
        if ch < ' ' || ch == '\x7f' {
            return;
        }
        let mut enc = [0u8; 4];
        let bytes = ch.encode_utf8(&mut enc).as_bytes();
        if self.len + bytes.len() <= N {
            self.buf[self.len..self.len + bytes.len()].copy_from_slice(bytes);
            self.len += bytes.len();
        }
    }

    pub fn pop_char(&mut self) {
        while self.len > 0 {
            self.len -= 1;
            if (self.buf[self.len] & 0xC0) != 0x80 {
                break;
            }
        }
    }
}

/// Clips a UTF-8 string to at most `max_chars` characters on a valid char boundary.
pub fn clip_utf8(s: &str, max_chars: usize) -> &str {
    match s.char_indices().nth(max_chars) {
        Some((idx, _)) => &s[..idx],
        None => s,
    }
}

pub fn hex_encode(src: &[u8], dst: &mut [u8]) -> usize {
    let n = src.len().min(dst.len() / 2);
    for i in 0..n {
        let b = src[i];
        dst[i * 2] = HEX_LOWER[usize::from(b >> 4)];
        dst[i * 2 + 1] = HEX_LOWER[usize::from(b & 0x0F)];
    }
    n * 2
}

pub fn hex_decode(src: &[u8], dst: &mut [u8]) -> Option<usize> {
    if src.len() % 2 != 0 || src.len() / 2 > dst.len() {
        return None;
    }
    let n = src.len() / 2;
    for i in 0..n {
        let hi = hex_val(src[i * 2])?;
        let lo = hex_val(src[i * 2 + 1])?;
        dst[i] = (hi << 4) | lo;
    }
    Some(n)
}

const fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

pub fn format_mac_colon<'a>(mac: &[u8; 6], out: &'a mut [u8; 17]) -> &'a str {
    for i in 0..6 {
        let b = mac[i];
        out[i * 3] = HEX_UPPER[usize::from(b >> 4)];
        out[i * 3 + 1] = HEX_UPPER[usize::from(b & 0x0F)];
        if i < 5 {
            out[i * 3 + 2] = b':';
        }
    }
    core::str::from_utf8(out).unwrap_or("00:00:00:00:00:00")
}

/// Deriva uma semente Ed25519 (32 B) localmente a partir de `(nome, senha, MAC)`.
/// A senha nunca sai do PS2 e o servidor nunca guarda nem senha nem hash.
pub fn derive_auth_seed(name: &str, password: &str, mac: &[u8; 6]) -> [u8; 32] {
    let mut sh = Sha256::new();
    sh.update(b"ps2-chat-auth-v1\0");
    sh.update(name.as_bytes());
    sh.update(b"\0");
    sh.update(mac);
    sh.update(&1u32.to_be_bytes());
    let salt_block = sh.finalize();

    let pw = password.as_bytes();
    let mut u = hmac_sha256(pw, &salt_block);
    let mut acc = u;
    for _ in 1..AUTH_ROUNDS {
        u = hmac_sha256(pw, &u);
        for (a, &b) in acc.iter_mut().zip(u.iter()) {
            *a ^= b;
        }
    }
    acc
}

/// Assina o desafio `nonce` enviado pelo servidor com Ed25519 ligado ao nome e MAC do PS2.
pub fn sign_login_challenge(
    seed: &[u8; 32],
    name: &str,
    mac: &[u8; 6],
    nonce: &[u8],
) -> Option<([u8; 32], [u8; 64])> {
    const PREFIX: &[u8] = b"ps2-chat-login:";
    let nb = name.as_bytes();
    let total = PREFIX.len() + nb.len() + 1 + mac.len() + nonce.len();
    let mut buf = [0u8; 96];
    if total > buf.len() {
        return None;
    }
    let mut pos = 0;
    buf[pos..pos + PREFIX.len()].copy_from_slice(PREFIX);
    pos += PREFIX.len();
    buf[pos..pos + nb.len()].copy_from_slice(nb);
    pos += nb.len();
    buf[pos] = b'\t';
    pos += 1;
    buf[pos..pos + 6].copy_from_slice(mac);
    pos += 6;
    buf[pos..pos + nonce.len()].copy_from_slice(nonce);
    pos += nonce.len();
    Some(ed25519_sign_seed(seed, &buf[..pos]))
}

/// Deriva chave de 32 bytes para ChaCha20-Poly1305.
/// - `mac_locked = false`: chave compartilhada da sala (`sala` + `chave_e2e`).
/// - `mac_locked = true`: vincula tambem o MAC deste PS2 (somente este console decifra).
pub fn derive_room_key(room: &str, secret: &str, mac: &[u8; 6], mac_locked: bool) -> [u8; 32] {
    let prk = hkdf_extract(b"ps2-chat-room-e2ee-v2", secret.as_bytes());
    let mut info = [0u8; 64];
    let rb = room.as_bytes();
    let mut len = rb.len().min(32);
    info[..len].copy_from_slice(&rb[..len]);
    if mac_locked {
        const TAG: &[u8] = b"|MAC|";
        info[len..len + TAG.len()].copy_from_slice(TAG);
        len += TAG.len();
        info[len..len + 6].copy_from_slice(mac);
        len += 6;
    }
    let mut key = [0u8; 32];
    hkdf_expand(&prk, &info[..len], &mut key);
    key
}

fn build_msg_aad(room: &str, user: &str, mac_hex_lower: &[u8; 12], out: &mut [u8; 64]) -> usize {
    let mut pos = 0;
    for part in [room.as_bytes(), b"\t", user.as_bytes(), b"\t", mac_hex_lower] {
        let take = part.len().min(out.len() - pos);
        out[pos..pos + take].copy_from_slice(&part[..take]);
        pos += take;
    }
    pos
}

/// Cifra uma mensagem em `out_ct[..plaintext.len()]` com ChaCha20-Poly1305.
/// O AAD inclui `(sala, usuario, MAC)` para impedir adulteracao de autor ou MAC.
pub fn seal_chat_msg(
    key: &[u8; 32],
    rng: &mut TlsRng,
    room: &str,
    user: &str,
    mac: &[u8; 6],
    plaintext: &[u8],
    out_ct: &mut [u8],
) -> Option<([u8; 12], [u8; 16], usize)> {
    if plaintext.is_empty() || plaintext.len() > out_ct.len() {
        return None;
    }
    let mut mac_hex = [0u8; 12];
    hex_encode(mac, &mut mac_hex);
    let mut aad = [0u8; 64];
    let aad_len = build_msg_aad(room, user, &mac_hex, &mut aad);

    let mut nonce = [0u8; 12];
    rng.fill_bytes(&mut nonce);
    let n = plaintext.len();
    out_ct[..n].copy_from_slice(plaintext);
    let tag = chacha20_poly1305_seal(key, &nonce, &aad[..aad_len], &mut out_ct[..n]);
    Some((nonce, tag, n))
}

/// Decifra e autentica uma mensagem recebida (`buf` e modificado in-place).
pub fn open_chat_msg(
    key: &[u8; 32],
    room: &str,
    user: &str,
    mac_hex_lower: &[u8; 12],
    nonce: &[u8; 12],
    tag: &[u8; 16],
    buf: &mut [u8],
) -> bool {
    let mut aad = [0u8; 64];
    let aad_len = build_msg_aad(room, user, mac_hex_lower, &mut aad);
    chacha20_poly1305_open(key, nonce, &aad[..aad_len], buf, tag)
}

/// Chave do cofre local no Memory Card derivada diretamente do MAC da placa do PS2.
pub fn derive_mc_vault_key(mac: &[u8; 6]) -> [u8; 32] {
    let prk = hkdf_extract(b"ps2-chat-mc-vault-v2", mac);
    let mut key = [0u8; 32];
    hkdf_expand(&prk, b"mc-profile-aead", &mut key);
    key
}

pub fn seal_mac_vault(
    mac: &[u8; 6],
    rng: &mut TlsRng,
    plaintext: &[u8],
    out: &mut [u8],
) -> Option<usize> {
    const HDR: usize = 4 + 12 + 16; // magic + nonce + tag
    if plaintext.len() + HDR > out.len() {
        return None;
    }
    let key = derive_mc_vault_key(mac);
    let mut nonce = [0u8; 12];
    rng.fill_bytes(&mut nonce);

    let n = plaintext.len();
    out[..4].copy_from_slice(b"R2CH");
    out[4..16].copy_from_slice(&nonce);
    out[HDR..HDR + n].copy_from_slice(plaintext);
    let mut aad = [0u8; 16];
    aad[..10].copy_from_slice(b"R2CH-MC-V2");
    aad[10..16].copy_from_slice(mac);
    let tag = chacha20_poly1305_seal(&key, &nonce, &aad, &mut out[HDR..HDR + n]);
    out[16..32].copy_from_slice(&tag);
    Some(HDR + n)
}

pub fn open_mac_vault(mac: &[u8; 6], sealed: &[u8], out_plain: &mut [u8]) -> Option<usize> {
    const HDR: usize = 4 + 12 + 16;
    if sealed.len() <= HDR || &sealed[..4] != b"R2CH" {
        return None;
    }
    let n = sealed.len() - HDR;
    if n > out_plain.len() {
        return None;
    }
    let mut nonce = [0u8; 12];
    let mut tag = [0u8; 16];
    nonce.copy_from_slice(&sealed[4..16]);
    tag.copy_from_slice(&sealed[16..32]);
    out_plain[..n].copy_from_slice(&sealed[HDR..]);

    let key = derive_mc_vault_key(mac);
    let mut aad = [0u8; 16];
    aad[..10].copy_from_slice(b"R2CH-MC-V2");
    aad[10..16].copy_from_slice(mac);
    if chacha20_poly1305_open(&key, &nonce, &aad, &mut out_plain[..n], &tag) {
        Some(n)
    } else {
        None
    }
}
