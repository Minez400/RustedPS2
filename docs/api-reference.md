# API Quick Reference

Single-page cheat sheet for `use ps2::prelude::*;` and specialized `ps2::*` modules.

---

## Boot, Loop & Telemetry (`prelude`)

- `#[ps2::main(resolution = "640x448p", depth = 16, clear_color = 0x0A1228, audio = true, boot_logo = true, debug_toggle = "select")]`
- `next_frame() -> bool` — Presents frame (VSync + swap), polls input, pumps `Synth`/`Music`, starts next frame.
- `dt() -> f32` · `fps() -> f32` · `frame_time_ms() -> f32` · `elapsed_secs() -> f32` · `frame_count() -> u64`
- `free_ram_kb()` · `free_vram_kb()` · `memory_stats() -> MemoryStats`
- `StackStr<N>` · `StaticSlot<T>` · `fmt_time_mmss(secs)` · `fmt_time_tenths(secs)`

## Screen & Color (`ps2::screen` / `prelude`)

- `screen_size() -> (u16, u16)` · `set_resolution(Res::...)` · `resolution_name()` · `set_clear_color(Rgba32)` · `Screen::set_dither(bool)`
- `rgb(r, g, b)` · `rgba(r, g, b, a_0_to_128)` · `rgba8(r, g, b, a_0_to_255)` · `tint_rgb(r, g, b)` · `Color::tint_hex(0xRRGGBB)` · `Color::NEUTRAL_TINT` · `lerp_color(a, b, t)`
- `RenderTarget::create(w, h)` → `.render(|| ...)` → `.draw_at(x, y, w, h)` / `.texture()`

## 2D Drawing, Sprites & Text (`ps2::draw` / `prelude`)

- `Draw::batch(|d| { d.rect(...).rect_outline(...).rect_gradient(...).panel(...).progress_bar(...).line(...).circle(...).triangle(...).quad(...).sprite(...); })`
- `load_image("hero.png")` / `try_load_image(...)`
- `Sprite::new(tex)` / `Sprite::region(tex, [u0, v0, u1, v1])` → `.at(x, y)` · `.size(w, h)` · `.scale(s)` · `.tint(c)` · `.filter(TexFilter::Nearest | Linear)` · `.flip_x(bool)` · `.flip_y(bool)` · `.draw()`
- `SpriteSheet` · `SpriteAnim` · `TileMap` · `draw_nine_slice(...)` · `draw_billboard_3d(...)` · `enable_layers(true)` · `on_layer(Layer::..., || ...)`
- `text!(x, y, col, fmt, ...)` · `text_center!(...)` · `text_right!(...)` · `text_outline!(...)` · `text_styled!(x, y, TextStyle, fmt, ...)`
- `load_font("ui.ttf")` · `measure_text(font, scale, s)` · `wrap_text_lines(s, max_chars)` · `set_text_filter(TexFilter)`

## 3D World, Lighting, Camera & Physics (`ps2::render3d`, `ps2::physics` / `prelude`)

- `Entity::cube(pos, half)` · `Entity::box_mesh(pos, size)` · `Entity::plane(pos, size_xz)` · `Entity::cylinder(pos, r, h)` · `Entity::sphere(pos, r)`
  - `.rot(r)` · `.scale(s)` · `.scale_xyz(s)` · `.tint(c)` · `.material(Material::Solid | Textured | Emissive | Wireframe)` · `.cast_shadow(bool)` · `.collider(Collider)` · `.spawn()`
- `id.update(|e| { e.pos(p).rot(r); })` · `id.pos()` · `id.despawn()` · `draw_scene()` · `set_auto_sort_transparency(true)`
- `load_model("ship.obj")` · `draw_model(mesh, pos, rot, scale)` · `SceneGraph<N>` · `VuProgramBuilder<N>`
- `LightSystem::new(amb).with_light(slot, LightSlot::directional(...) | LightSlot::point(...))` · `set_light_system(...)`
- `set_fog(color, near, far)` · `set_shadow_plane(y, opacity, ShadowMode)`
- `set_camera(pos, target)` · `set_camera_orbit(target, yaw, pitch, dist)` · `FollowCamera::new(offset)` · `project_to_screen(pos)`
- `Collider::solid_box(size)` · `Collider::trigger(size)` · `move_and_slide(id, delta) -> SlideResult` · `raycast_world_ignoring(o, d, max, mask, ignore) -> Option<RayHit>`

## Math (`ps2::math` / `prelude`)

- `Vec2` · `Vec3` · `Quat` · `Vec4` · `Mat4` · `Frustum` · `Rect` (`.inset`, `.centered_in`, `.split_top/bottom/left/right`) · `Rng32`
- Pure `f32` COP1 helpers: `sqrt`, `rsqrt`, `sin`, `cos`, `tan`, `atan2`, `abs`, `exp_neg`, `lerp`, `lerp_angle`, `damp`, `analog_curve`

## Audio (`ps2::sound` / `prelude`)

- `Synth::play(SynthPreset::Click | Jump | Coin | Hit | Confirm | PowerUp)` · `Synth::play_tone(hz, dur, vol, pan)` · `Synth::set_ambient_drone(on, vol)` · `Synth::set_volume(0.0..=1.0)`
- `load_sound("jump.wav")` · `play_sound(h)` · `play_sound_ex(h, vol, pan)`
- `Music::play(path, looping)` · `play_wav` / `play_adpcm` · `pause()` · `resume()` · `stop()` · `is_playing()` · `set_volume(0.0..=1.0)` · `position_secs()` · `duration_secs()` · `seek_secs(t)`
- Low-level: `Sound::init()`, `Sound::set_stream_format(AudsrvFmt)`, `Sound::feed_pcm(bytes)`, `Sfx::load_vag_bytes(id, bytes)`

## Controllers & Console UI (`ps2::pads`, `ps2::input`, `ps2::ui` / `prelude`)

- `pad(0)` → `.down(Btn)` · `.just_pressed(Btn)` · `.just_released(Btn)` · `.nav_just_pressed(Btn)` · `.move_axis()` · `.left_stick_radial()` · `.right_stick_radial()` · `.pressure_f32(Btn)` · `.rumble(small, large)` · `.rumble_pulse(small, large, secs)`
- `open_multitap(port)` · `UsbKeyboard::open()` · `UsbMouse::init()`
- `UiMenu::new([UiItem::action(...), UiItem::toggle(...), UiItem::slider(...), UiItem::selector(...)])` → `.update_p0() -> UiEvent` · `.draw(x, y, w)`

## Memory Card, Filesystem & System (`ps2::mc`, `ps2::fs`, `ps2::archive`, `ps2::system`)

- `SaveSlot::new("BASCUS-99100GAME").title(l1, l2).icon_color(rgba).icon_bytes(ico)` → `.save(ver, data)` / `.load(ver, &mut buf)` / `.load_any(&mut buf)`
- `probe_mc_port(McPort::SLOT0)` · `McPort` · `McIconSys` · `write_cube_icon` · `crc32_ieee`
- `Fs::open(path, OpenFlags)` · `Fs::format_path(MountPoint::Cdrom0, rel, &mut buf)` · `Fs::mount_mass_with(&embed_usb_irx!())` · `Fs::mount_hdd_with(&embed_hdd_irx!())`
- `Archive::mount_rpak` / `mount_tar` / `mount_zip` · `inflate_gzip` / `inflate_zlib` / `inflate_raw`
- `System::ram_mb()` · `System::uptime_ms()` · `System::clock()` · `System::romver()` · `System::load_irx_buffer` · `System::exit_to_browser()`

## Networking, Video, Particles & Debug (`ps2::net`, `ps2::video`, `ps2::particles`, `Debug`)

- `embed_net_irx!("irx")` · `start_with_bundle(&net)` · `ip_config()` · `resolve_cached(host)` · `TcpSocket` · `UdpSocket`
- `Http::get(url, buf)` · `Http::get_truncated(url, buf)` · `Http::post(url, body, buf)` · `json::get_str/get_i64/get_bool/get_raw` · `HtmlDocument`
- `Ps2VidDemuxer::open(r)` · `AviDemuxer::open(r)` · `VideoPlayer::new(r)` (IPU MPEG1/2)
- `unsafe { init_scratchpad_emitter(seed) }` (256 particles in 16 KB Scratchpad RAM)
- `Debug::toggle_on(Btn::Select)` · `Debug::draw_colliders(true)` · `debug_line!(...)` · `ps2::hw::timer::scope_us(|| ...)`
