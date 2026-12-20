#![forbid(unsafe_code)]
//! Cofre local do perfil no Memory Card (`SaveSlot("PS2CHAT")`),
//! criptografado com `ChaCha20-Poly1305` vinculado ao MAC do PS2.
//! A senha de login nao e salva em disco.

use ps2::mc::{SaveBackend, SaveSlot};
use ps2_tls::rng::TlsRng;

use crate::crypto::{open_mac_vault, seal_mac_vault, Text};

const VAULT_SLOT_ID: &str = "PS2CHAT";
const VAULT_VERSION: u16 = 2;
const PLAIN_LEN: usize = 16 + 16 + 33 + 16 + 6 + 1; // 88 bytes

pub struct Profile {
    pub name: Text<15>,
    pub room: Text<15>,
    pub room_key: Text<32>,
    pub ip: Text<15>,
    pub port: Text<5>,
    pub mac_locked: bool,
}

fn slot() -> SaveSlot<'static> {
    SaveSlot::new(VAULT_SLOT_ID)
        .title("PS2 Chat E2EE", "Perfil MAC-Lock")
        .icon_color([40, 210, 255, 255])
}

fn write_field<const N: usize>(t: &Text<N>, dst: &mut [u8]) {
    dst[0] = t.len.min(N) as u8;
    dst[1..1 + N].copy_from_slice(&t.buf);
}

fn read_field<const N: usize>(src: &[u8]) -> Text<N> {
    let mut t = Text::empty();
    let len = usize::from(src[0]).min(N);
    for &b in &src[1..1 + len] {
        t.push(b);
    }
    t
}

pub fn save_profile(mac: &[u8; 6], rng: &mut TlsRng, prof: &Profile) -> Option<SaveBackend> {
    let mut plain = [0u8; PLAIN_LEN];
    write_field(&prof.name, &mut plain[0..16]);
    write_field(&prof.room, &mut plain[16..32]);
    write_field(&prof.room_key, &mut plain[32..65]);
    write_field(&prof.ip, &mut plain[65..81]);
    write_field(&prof.port, &mut plain[81..87]);
    plain[87] = u8::from(prof.mac_locked);

    let mut sealed = [0u8; PLAIN_LEN + 32];
    let n = seal_mac_vault(mac, rng, &plain, &mut sealed)?;
    slot().save(VAULT_VERSION, &sealed[..n]).ok()
}

pub fn load_profile(mac: &[u8; 6]) -> Option<(Profile, SaveBackend)> {
    let mut sealed = [0u8; 160];
    let (len, backend) = slot().load(VAULT_VERSION, &mut sealed).ok()?;
    let mut plain = [0u8; PLAIN_LEN];
    let plen = open_mac_vault(mac, &sealed[..len], &mut plain)?;
    if plen != PLAIN_LEN {
        return None;
    }
    let prof = Profile {
        name: read_field(&plain[0..16]),
        room: read_field(&plain[16..32]),
        room_key: read_field(&plain[32..65]),
        ip: read_field(&plain[65..81]),
        port: read_field(&plain[81..87]),
        mac_locked: plain[87] != 0,
    };
    Some((prof, backend))
}
