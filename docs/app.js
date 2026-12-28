(() => {
  const REPO = "https://github.com/Minez400/RustedPS2/tree/main/examples/";

  const SNIPPETS = {
    "3d": `#![no_std]
#![no_main]

use ps2::prelude::*;

#[ps2::main(resolution = "640x448p", depth = 16, clear_color = 0x0A1228)]
fn main() {
    set_fog(rgb(12, 20, 36), 18.0, 60.0);
    set_shadow_plane(0.0, 0.45, ShadowMode::Alpha);

    let _floor = Entity::plane([0.0, 0.0, 0.0], [16.0, 16.0])
        .tint(rgb(50, 75, 110))
        .collider(Collider::solid_box([16.0, 0.5, 16.0]))
        .spawn();

    let player = Entity::box_mesh([0.0, 1.5, 0.0], [0.8, 1.2, 0.8])
        .tint(CYAN).cast_shadow(true)
        .collider(Collider::solid_box([0.8, 1.2, 0.8]))
        .spawn();

    let mut cam = FollowCamera::new(Vec3::new(0.0, 3.2, 6.5));
    while next_frame() {
        let [mx, my] = pad(0).move_axis();
        let _hit = move_and_slide(player, Vec3::new(mx * 5.0 * dt(), -0.1, my * 5.0 * dt()));
        cam.update_ignoring(player.pos(), 0.0, 5.0, dt(), player);
        draw_scene();
    }
}`,
    audio: `#[ps2::main(resolution = "640x448p", audio = true)]
fn main() {
    // Auto-detects .wav (PCM), .ads or .vag (Sony ADPCM) over SPU2 AutoDMA
    let _ = Music::play("host:theme.wav", true);
    Music::set_volume(0.8);

    while next_frame() {
        if pad(0).just_pressed(Btn::Cross) {
            Synth::play(SynthPreset::Jump); // zero-asset retro synth
        }
        if pad(0).just_pressed(Btn::Triangle) {
            if Music::is_playing() { Music::pause(); } else { Music::resume(); }
        }
        if pad(0).just_pressed(Btn::L1) {
            Music::seek_secs((Music::position_secs() - 5.0).max(0.0));
        }
    }
}`,
    https: `use ps2::net::{Http, NetIrxBundle, ip_config, json, start_with_bundle};
use ps2::prelude::*;

static NET_IRX: NetIrxBundle<'static> = embed_net_irx!("irx");
static HTTP_BUF: StaticSlot<[u8; 256 * 1024]> = StaticSlot::new([0; 256 * 1024]);

// Non-blocking DHCP + pure-Rust RFC 8446 TLS 1.3 HTTPS
let _ = start_with_bundle(&NET_IRX);
if let Some(buf) = HTTP_BUF.take() {
    if ip_config().is_some_and(|c| c.ip.0 != [0, 0, 0, 0]) {
        if let Ok(res) = Http::get("https://api.example.com/status", buf) {
            if let Ok(text) = core::str::from_utf8(res.body) {
                let _players = json::get_i64(text, "players").unwrap_or(0);
            }
        }
    }
}`,
    save: `use ps2::prelude::*;

static MY_ICON: &[u8] = include_bytes!("my_game.ico");

// Automatically writes icon.sys, 3D .ico, and CRC32 save (mc0: -> mc1: -> host:)
let slot = SaveSlot::new("BASCUS-99100GAME")
    .title("My PS2 Game", "Progress")
    .icon_color([72, 204, 255, 255])
    .icon_bytes(MY_ICON);

let _ = slot.save(1, &highscore.to_le_bytes());

let mut buf = [0u8; 16];
if let Ok((len, _backend)) = slot.load(1, &mut buf) {
    if len >= 4 {
        highscore = u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]);
    }
}`,
  };

  const EXAMPLES = [
    { name: "cube-jumper", cat: "game", label: "Game", desc: "3-stage 3D platformer with PSMT8 textures, 3D checkpoint totems, fog, Synth, and Memory Card 3D icon." },
    { name: "dino-runner", cat: "game", label: "Game", desc: "Faithful Chrome Dino runner with GS Day/Night inversion, 7 Moon phases, SPU2 audio, and T-Rex MC icon." },
    { name: "cube-clicker", cat: "game", label: "Game", desc: "Incremental 3D clicker inspired by the PS2 OSDSYS crystal cube and monoliths." },
    { name: "engine-demo", cat: "graphics", label: "3D & Graphics", desc: "Interactive showcase of primitives, materials, fog, point lights, shadows, physics, PIP, and UiMenu." },
    { name: "cube-3d", cat: "graphics", label: "3D & Graphics", desc: "Lightweight 60 FPS VU1/GS 3D scene with orbital camera and directional lighting." },
    { name: "raytracer-room", cat: "graphics", label: "3D & Graphics", desc: "Real-time CPU raytracer writing directly to a dynamic PSMCT32 GS texture in VRAM." },
    { name: "ps2-browser", cat: "system", label: "System & Net", desc: "Native PS2 web browser with HTTPS TLS 1.3, HTML-lite, cookies, tabs, and inline PNG/JPEG images." },
    { name: "ps2-chat", cat: "system", label: "System & Net", desc: "E2EE TCP chat (ChaCha20-Poly1305 + Ed25519), bottom-docked 4-layer OSK, and Python backend." },
    { name: "ps2-media-player", cat: "system", label: "System & Net", desc: "SPU2 .wav/.ads/.vag music player and .ps2vid/.avi MJPEG + synced PCM video player." },
    { name: "file-manager", cat: "system", label: "System & Net", desc: "File explorer across host:, mc0:, mc1:, mass: (USB), hdd0:/pfs0:, and cdrom0:." },
    { name: "iop-tester", cat: "system", label: "System & Net", desc: "Live diagnostic suite testing all 7 native Rust IOP IRX drivers." },
    { name: "pad-tester", cat: "system", label: "System & Net", desc: "Full DualShock 2 visualizer: buttons, analog deadzones, 0..=255 pressure, and dual rumble." },
    { name: "hello-ps2", cat: "system", label: "Starter", desc: "Minimal 12-line starter app with #[ps2::main], FPS, and EE RAM / GS VRAM telemetry." },
  ];

  function highlightRust(src) {
    const esc = src.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
    return esc
      .replace(/(\/\/[^\n]*)/g, '<span class="tok-cm">$1</span>')
      .replace(/("[^"]*")/g, '<span class="tok-str">$1</span>')
      .replace(/\b(use|fn|let|mut|if|else|while|static)\b/g, '<span class="tok-kw">$1</span>')
      .replace(/\b(Entity|Collider|Vec3|FollowCamera|ShadowMode|Music|Synth|SynthPreset|Btn|Http|NetIrxBundle|StaticSlot|SaveSlot|Ok|Some)\b/g, '<span class="tok-ty">$1</span>')
      .replace(/(#!\[[^\]]+\]|#\[[^\]]+\])/g, '<span class="tok-mac">$1</span>');
  }

  let activeTab = "3d";
  const codeContent = document.getElementById("codeContent");
  const copyCodeBtn = document.getElementById("copyCodeBtn");

  function renderCode(key) {
    activeTab = key;
    codeContent.innerHTML = highlightRust(SNIPPETS[key]);
    document.querySelectorAll(".tab").forEach((btn) => {
      const on = btn.dataset.tab === key;
      btn.classList.toggle("is-active", on);
      btn.setAttribute("aria-selected", String(on));
    });
  }

  document.querySelectorAll(".tab").forEach((btn) => {
    btn.addEventListener("click", () => renderCode(btn.dataset.tab));
  });

  async function copyText(text, btn) {
    try {
      await navigator.clipboard.writeText(text);
      const prev = btn.textContent;
      btn.textContent = "Copied!";
      setTimeout(() => { btn.textContent = prev; }, 1400);
    } catch (_) {}
  }

  copyCodeBtn.addEventListener("click", () => copyText(SNIPPETS[activeTab], copyCodeBtn));

  document.querySelectorAll(".copy-mini").forEach((btn) => {
    btn.addEventListener("click", () => copyText(btn.dataset.copy, btn));
  });

  const exampleGrid = document.getElementById("exampleGrid");
  function renderExamples(filter) {
    const items = filter === "all" ? EXAMPLES : EXAMPLES.filter((e) => e.cat === filter);
    exampleGrid.innerHTML = items
      .map(
        (ex) => `
        <a class="ex-card" href="${REPO}${ex.name}" target="_blank" rel="noopener">
          <div class="ex-top">
            <span class="ex-name">${ex.name}</span>
            <span class="ex-cat">${ex.label}</span>
          </div>
          <p class="ex-desc">${ex.desc}</p>
        </a>`
      )
      .join("");
  }

  document.querySelectorAll(".filter-btn").forEach((btn) => {
    btn.addEventListener("click", () => {
      document.querySelectorAll(".filter-btn").forEach((b) => b.classList.remove("is-active"));
      btn.classList.add("is-active");
      renderExamples(btn.dataset.filter);
    });
  });

  const navToggle = document.getElementById("navToggle");
  const navLinks = document.getElementById("navLinks");
  navToggle.addEventListener("click", () => {
    const open = navLinks.classList.toggle("is-open");
    navToggle.setAttribute("aria-expanded", String(open));
  });
  navLinks.querySelectorAll("a").forEach((a) => {
    a.addEventListener("click", () => {
      navLinks.classList.remove("is-open");
      navToggle.setAttribute("aria-expanded", "false");
    });
  });

  renderCode("3d");
  renderExamples("all");
})();
