# Programming PlayStation 2 in Rust

A practical, copy-pasteable guide to building games and apps for the PlayStation 2 using `use ps2::prelude::*;`.

Create a playground project first:

```powershell
rps2 new demo -t 3d
cd demo
rps2 dev
```

---

## 1. Hello World & the 60 FPS Loop

Every RustedPS2 app starts with `#![no_std]`, `#![no_main]`, and `#[ps2::main]`. The macro sets up the Graphics Synthesizer, double buffering, Z-buffer, crash/panic screen, and asset pack automatically.

```rust
#![no_std]
#![no_main]

use ps2::prelude::*;

#[ps2::main(resolution = "640x448p", depth = 16, clear_color = 0x0A1228, debug_toggle = "select")]
fn main() {
    while next_frame() {
        text_center!(320.0, 48.0, 2.0, YELLOW, "HELLO PLAYSTATION 2!");
        text!(24.0, 110.0, WHITE, "FPS: {:.1} ({:.2} ms)", fps(), frame_time_ms());
        text!(24.0, 132.0, CYAN, "Free RAM: {} KB | Free VRAM: {} KB", free_ram_kb(), free_vram_kb());
        text!(24.0, 164.0, GRAY, "Press SELECT to toggle the debug overlay");
    }
}
```

---

## 2. DualShock 2 Input (Buttons, Analog, Pressure & Rumble)

```rust
let p = pad(0);

// D-Pad + left analog stick combined (normalized [-1.0..=1.0])
let [mx, my] = p.move_axis();
x += mx * 180.0 * dt();
y += my * 180.0 * dt();

// Edge triggers (true only on the press/release frame)
if p.just_pressed(Btn::Cross) {
    // Timed vibration: small motor on, large motor = 180/255, for 120 ms
    p.rumble_pulse(true, 180, 0.12);
}

// DualShock 2 analog button pressure (0.0..=1.0)
let throttle = p.pressure_f32(Btn::R2);

// Menu navigation (D-Pad + stick with auto-repeat)
if p.nav_just_pressed(Btn::Up) {
    selected = selected.saturating_sub(1);
}
```

---

## 3. 2D Graphics, Sprites & Fonts

Use `Draw::batch` whenever drawing multiple shapes in one frame so everything runs under a single lock. Drop `.png`, `.wav`, `.ttf`, or `.obj` files into `assets/` and `rps2` cooks them into `data.rpak` automatically.

```rust
use ps2::prelude::*;

#[ps2::main(resolution = "640x448p", depth = 16)]
fn main() {
    let hero = load_image("hero.png");
    let font = load_font("ui.ttf");

    const TITLE: TextStyle = TextStyle::new(CYAN)
        .scale(1.4)
        .align(TextAlign::Center)
        .outline(BLACK);

    while next_frame() {
        Draw::batch(|d| {
            d.rect_gradient(0.0, 0.0, 640.0, 448.0, rgb(12, 20, 42), rgb(24, 42, 78))
             .panel(16.0, 16.0, 260.0, 56.0, rgba(10, 14, 24, 0x68), CYAN)
             .circle(540.0, 90.0, 24.0, YELLOW, true);
        });

        Sprite::new(hero)
            .at(280.0, 200.0)
            .scale(2.0)
            .tint(Color::NEUTRAL_TINT) // 1.0x unmodified texture color
            .draw();

        text_styled!(320.0, 32.0, TITLE, "STAGE {}", 1);
        text!(font, 28.0, 32.0, WHITE, "Score: {:05}", 1250);
    }
}
```

---

## 4. 3D Worlds, Lighting, Camera & Physics

```rust
#![no_std]
#![no_main]

use ps2::prelude::*;

#[ps2::main(resolution = "640x448p", depth = 16)]
fn main() {
    // Lighting, fog & planar shadows
    set_light_system(
        LightSystem::new([0.16, 0.18, 0.24]).with_light(
            0,
            LightSlot::directional([0.4, 0.8, 0.3], rgb(255, 245, 225), 1.0),
        ),
    );
    set_fog(rgb(12, 20, 36), 18.0, 60.0);
    set_shadow_plane(0.0, 0.45, ShadowMode::Alpha);

    // Spawn floor and player with AABB colliders
    let _floor = Entity::plane([0.0, 0.0, 0.0], [16.0, 16.0])
        .tint(rgb(50, 75, 110))
        .collider(Collider::solid_box([16.0, 0.5, 16.0]))
        .spawn();

    let player = Entity::box_mesh([0.0, 1.5, 0.0], [0.8, 1.2, 0.8])
        .tint(CYAN)
        .cast_shadow(true)
        .collider(Collider::solid_box([0.8, 1.2, 0.8]))
        .spawn();

    let mut vy = 0.0_f32;
    let mut cam = FollowCamera::new(Vec3::new(0.0, 3.2, 6.5));

    while next_frame() {
        let p = pad(0);
        let [mx, my] = p.move_axis();
        vy -= 18.0 * dt();

        let hit = move_and_slide(player, Vec3::new(mx * 5.0 * dt(), vy * dt(), my * 5.0 * dt()));
        if hit.grounded {
            vy = if p.just_pressed(Btn::Cross) { 7.5 } else { 0.0 };
        }

        cam.update_ignoring(player.pos(), 0.0, 5.0, dt(), player);
        draw_scene();
    }
}
```

---

## 5. Audio: Synthesizer, SFX & Background Music (`SPU2`)

Enable `audio = true` in `#[ps2::main]` to embed and start the native Rust `rps2-audio.irx` driver automatically.

```rust
#[ps2::main(resolution = "640x448p", audio = true)]
fn main() {
    // Stream background music (.wav, .ads, or .vag) — pumped automatically in next_frame()
    let _ = Music::play("host:theme.wav", true);
    Music::set_volume(0.8);

    // Or load a short cooked .vag SFX from assets/
    let sfx_jump = try_load_sound("jump.wav");

    while next_frame() {
        if pad(0).just_pressed(Btn::Cross) {
            Synth::play(SynthPreset::Jump); // zero-asset retro synth
            if let Some(s) = sfx_jump {
                play_sound_ex(s, 0.9, 0.0);
            }
        }
        if pad(0).just_pressed(Btn::Triangle) {
            if Music::is_playing() { Music::pause(); } else { Music::resume(); }
        }
    }
}
```

---

## 6. Console Menus (`UiMenu`)

```rust
let mut menu = UiMenu::new([
    UiItem::toggle("GS Fog", true),
    UiItem::slider("Volume", 80, 0, 100, 5),
    UiItem::selector("Difficulty", 1, &["Easy", "Normal", "Hard"]),
    UiItem::action("Save Game"),
]);

while next_frame() {
    match menu.update_p0() {
        UiEvent::Moved(_) => Synth::play(SynthPreset::Click),
        UiEvent::Changed { index: 1, value } => Music::set_volume(value as f32 / 100.0),
        UiEvent::Activated(3) => { /* save */ }
        _ => {}
    }
    menu.draw(140.0, 100.0, 360.0);
}
```

---

## 7. Memory Card Saves (`SaveSlot`)

`SaveSlot` automatically creates `icon.sys`, a 3D `.ico` icon (default cube or custom `.ico`), and CRC32-verified saves, trying `mc0:` → `mc1:` → `host:`.

```rust
let slot = SaveSlot::new("BASCUS-99100GAME")
    .title("My PS2 Game", "Save Data")
    .icon_color([72, 204, 255, 255]);

// Save (schema version 1)
let _ = slot.save(1, &highscore.to_le_bytes());

// Load
let mut buf = [0u8; 16];
if let Ok((len, _backend)) = slot.load(1, &mut buf) {
    if len >= 4 {
        highscore = u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]);
    }
}
```

---

## 8. Files & Native HTTPS (TLS 1.3)

Always place large I/O or HTTP buffers in `static` memory (never on `main()`'s stack).

```rust
use ps2::fs::{Fs, OpenFlags, VfsReadSeek};
use ps2::net::{Http, NetIrxBundle, ip_config, json, start_with_bundle};
use ps2::prelude::*;

static NET_IRX: NetIrxBundle<'static> = embed_net_irx!("irx");
static HTTP_BUF: StaticSlot<[u8; 256 * 1024]> = StaticSlot::new([0; 256 * 1024]);

// Filesystem (host:, cdrom0:, mc0:, mass:, hdd0:)
if let Ok(mut f) = Fs::open("host:config.txt", OpenFlags::RDONLY) {
    let mut buf = [0u8; 128];
    let _n = f.read(&mut buf);
}

// Non-blocking DHCP + HTTPS GET + zero-alloc JSON
let _ = start_with_bundle(&NET_IRX);
if let Some(buf) = HTTP_BUF.take() {
    if ip_config().is_some_and(|c| c.ip.0 != [0, 0, 0, 0]) {
        if let Ok(res) = Http::get("https://api.example.com/status", buf) {
            if let Ok(text) = core::str::from_utf8(res.body) {
                let _players = json::get_i64(text, "players").unwrap_or(0);
            }
        }
    }
}
```

---

**Next:** Browse the [API Quick Reference](api-reference.md) or explore the [13 complete examples](../examples/README.md).
