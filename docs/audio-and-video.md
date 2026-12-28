# Audio (SPU2) & Video Playback

> **Imports:** `use ps2::prelude::*;` (`Synth`, `Music`, `load_sound`, `play_sound`) · Direct control in `ps2::sound` and `ps2::video`.

Add `audio = true` to `#[ps2::main]` to automatically embed and boot the pure-Rust **`rps2-audio.irx`** SPU2 AutoDMA driver.

---

## 1. Zero-Asset Synth & `.vag` Sound Effects

```rust
#![no_std]
#![no_main]

use ps2::prelude::*;

#[ps2::main(resolution = "640x448p", audio = true)]
fn main() {
    // Optional ambient synth drone
    Synth::set_drone_chord([146.83, 220.00, 329.63]);
    Synth::set_ambient_drone(true, 0.14);

    // Sound effect auto-cooked from assets/jump.wav -> Sony .vag ADPCM
    let sfx_jump = try_load_sound("jump.wav");

    while next_frame() {
        if pad(0).just_pressed(Btn::Cross) {
            Synth::play(SynthPreset::Jump);
            if let Some(s) = sfx_jump {
                play_sound_ex(s, 0.85, 0.0); // volume 0..1, pan -1..+1
            }
        }
        if pad(0).just_pressed(Btn::Circle) {
            Synth::play_tone(523.25, 0.18, 0.7, 0.0);
        }
    }
}
```

### Synth & SFX API

| Function / Method | What it does |
|---|---|
| `Synth::play(preset)` | Plays built-in preset (`Click`, `Jump`, `Coin`, `Hit`, `Confirm`, `PowerUp`) |
| `Synth::play_tone(hz, dur_s, vol, pan)` | Plays a custom tone |
| `Synth::play_voice(freq, slide, amp, decay, pan, bell)` | Custom pitch-swept voice with metallic overtone |
| `Synth::set_drone_chord([f0, f1, f2])` / `set_ambient_drone(on, vol)` | Continuous 3-note ambient background pad |
| `Synth::set_volume(0.0..=1.0)` / `set_muted(bool)` | Master synth volume and mute |
| `load_sound(path)` / `play_sound(h)` / `play_sound_ex(h, vol, pan)` | Plays cooked `.vag` samples from SPU2 RAM |

---

## 2. One-Line Background Music (`Music`)

`Music` streams **`.wav` (16-bit PCM)** and **`.ads` / `.vag` (4-bit Sony ADPCM, ~3.5× smaller)** from `host:`, `cdrom0:`, `mass:`, `hdd0:`, or embedded `&'static [u8]`. It is pumped automatically inside `next_frame()`.

```rust
// Auto-detects .wav, .ads, or .vag and loops seamlessly
let _ = Music::play("host:theme.wav", true);
Music::set_volume(0.8);

if pad(0).just_pressed(Btn::Triangle) {
    if Music::is_playing() { Music::pause(); } else { Music::resume(); }
}
if pad(0).just_pressed(Btn::L1) {
    Music::seek_secs((Music::position_secs() - 5.0).max(0.0));
}
if pad(0).just_pressed(Btn::Circle) {
    Music::stop(); // automatically resumes Synth
}
```

| Method | What it does |
|---|---|
| `Music::play(path, looping)` | Auto-detects `.wav`, `.ads`, or `.vag` from any PS2 mount point |
| `Music::play_wav` / `play_wav_bytes` / `play_adpcm` / `play_adpcm_bytes` | Explicit disk or embedded-slice streaming |
| `Music::pause()` / `resume()` / `stop()` / `is_playing()` | Playback state controls |
| `Music::set_volume(0.0..=1.0)` / `position_secs()` / `duration_secs()` / `seek_secs(t)` | Volume, progress bar timing, and seeking |
| `Sound::init` / `set_stream_format` / `feed_pcm` / `Sfx::load_vag_bytes` | Low-level SPU2 AutoDMA / ADPCM voice control (`ps2::sound`) |

---

## 3. Video Playback (`.ps2vid`, `.avi` & IPU)

Modern `.mp4`/`.mkv` videos are too heavy for the PS2 CPU to decode directly. Convert any video on your PC using `rps2 cook-video` (powered by `ffmpeg`):

```powershell
# Convert any .mp4 into a smooth PS2 stream (MJPEG + synced 24 kHz stereo PCM)
rps2 cook-video intro.mp4 -o intro.ps2vid --fps 20 --size 240x180 --codec mjpeg
```

Then play it with `Ps2VidDemuxer` (or `AviDemuxer` for `.avi`, or `VideoPlayer` for hardware IPU MPEG1/2):

| Type / Function (`ps2::video`) | What it does |
|---|---|
| `Ps2VidDemuxer::open(reader)` | Demuxes `.ps2vid` video frames & synced PCM chunks (`next_chunk`, `read_payload`, `rewind`) |
| `AviDemuxer::open(reader)` | Demuxes RIFF `.avi` (`MJPEG` + PCM; flags heavy XviD/H.264 via `hdr.is_too_heavy_for_ps2()`) |
| `VideoPlayer::new(reader)` | Hardware IPU MPEG1/2 decoder (`play`, `pause`, `stop`, `update(dt)`) |
| `parse_next_pss_packet(data, start)` | Extracts MPEG-2 video/audio PES packets from Sony `.PSS` streams |

> See [examples/ps2-media-player](../examples/ps2-media-player/src/main.rs) for a complete audio + video player example.

---

**Next →** **[Saves, Files & Networking](saves-files-and-net.md)** · **Prev ←** **[3D, Lighting & Physics](3d-and-physics.md)** · **[Docs Index](README.md)**
