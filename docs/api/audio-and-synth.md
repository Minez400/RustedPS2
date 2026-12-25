# SPU2 Audio & Synthesizer (`ps2::sound` & `Synth`)

`In prelude` (`Synth`, `SynthPreset`, `Music`, `load_sound`, `play_sound`, `play_sound_ex`) · Direct control: `use ps2::sound::{Sound, Sfx, AudioStream, AdpcmStream, WavHeader};`

Audio engine running on the PlayStation 2 **SPU2** (**48 hardware voices** and **2 MB SPU2 RAM**), powered by the native Rust driver **`rps2-audio.irx`** (`AUDSRV`). Provides a zero-asset retro synthesizer (`Synth`), auto-cooked `.vag` ADPCM sound effects, and background streaming for `.wav`, `.ads`, and `.vag` tracks via `Music`.

---

## When to Use

- Add retro sound effects (jump, coin, click, hit) and ambient drones without any `.wav` files (`#[ps2::main(audio = true)]` + `Synth`).
- Play recorded sound effects (`.wav` inside `assets/`, auto-cooked to `.vag` ADPCM by `rps2`).
- Stream long music tracks (`.wav` PCM or `.ads`/`.vag` ADPCM) without filling the 2 MB SPU2 RAM (`Music` / `AudioStream`).

---

## Example

```rust
#![no_std]
#![no_main]

use ps2::prelude::*;

// `audio = true` embeds `rps2-audio.irx` and pumps the SPU2 automatically inside `next_frame()`
#[ps2::main(resolution = "640x448p", audio = true)]
fn main() {
    Synth::set_drone_chord([146.83, 220.00, 329.63]);
    Synth::set_ambient_drone(true, 0.14);

    // Sound effect auto-cooked from `assets/sfx/jump.wav`
    let sfx_jump = try_load_sound("sfx/jump.wav");

    while next_frame() {
        if pad(0).just_pressed(Btn::Cross) {
            Synth::play(SynthPreset::Jump);
            if let Some(s) = sfx_jump {
                play_sound_ex(s, 0.85, 0.0);
            }
        }
        if pad(0).just_pressed(Btn::Circle) {
            Synth::play_tone(523.25, 0.18, 0.7, 0.0);
        }
        if pad(0).just_pressed(Btn::Square) {
            // Custom voice: freq, pitch_slide (Hz/s), amp, decay, pan, bell_mix
            Synth::play_voice(310.0, 920.0, 0.24, 11.0, 0.0, 0.30);
        }
    }
}
```

---

## API Reference

### Zero-Asset Synthesizer (`Synth` & `SynthPreset`)

| Function / Method | Description | Quick Example |
|---|---|---|
| `Synth::is_ready() -> bool` | Returns `true` if `rps2-audio.irx` initialized successfully. | `if Synth::is_ready() { ... }` |
| `Synth::play(preset)` | Plays a built-in preset (`Click`, `Jump`, `Coin`, `Hit`, `Confirm`, `PowerUp`). | `Synth::play(SynthPreset::Coin);` |
| `Synth::play_tone(freq_hz, dur_s, vol, pan)` | Plays a simple note with frequency, duration, volume (`0..1`), and pan (`-1..1`). | `Synth::play_tone(440.0, 0.15, 0.6, 0.0);` |
| `Synth::play_voice(freq, slide, amp, decay, pan, bell)` | Synthesized voice with pitch sweep and metallic overtone mix. | `Synth::play_voice(310.0, 920.0, 0.24, 11.0, 0.0, 0.3);` |
| `Synth::set_drone_chord([f0, f1, f2])` | Sets the 3-frequency chord (Hz) for the ambient drone. | `Synth::set_drone_chord([110.0, 165.0, 220.0]);` |
| `Synth::set_ambient_drone(enabled, volume)` | Toggles the continuous ambient drone. | `Synth::set_ambient_drone(true, 0.12);` |
| `Synth::set_volume(vol)` | Adjusts master synthesizer volume (`0.0..=1.0`). | `Synth::set_volume(0.8);` |
| `Synth::set_muted(bool)` / `Synth::is_muted()` | Mutes or queries mute state. | `Synth::set_muted(muted);` |

### `.vag` Sound Effects via Assets (`prelude`)

| Function | Description | Quick Example |
|---|---|---|
| `load_sound(path) -> SoundHandle` / `try_load_sound(path)` | Loads a cooked `.vag` from `assets/` in `data.rpak` into SPU2 RAM. | `let sfx = load_sound("sfx/boom.wav");` |
| `play_sound(handle)` | Plays at full volume (`1.0`) and center pan (`0.0`). | `play_sound(sfx);` |
| `play_sound_ex(handle, vol, pan)` | Plays with normalized volume (`0.0..=1.0`) and stereo pan (`-1.0`..`+1.0`). | `play_sound_ex(sfx, 0.7, -0.4);` |

### One-Line Streaming Music (`Music` in `prelude`)

Automatic background streaming for **`.wav` (16-bit PCM)** and **`.ads` / `.vag` (4-bit Sony ADPCM, ~3.5× smaller)** pumped automatically inside `next_frame()` via `rps2-audio.irx`:

| Method | Description | Quick Example |
|---|---|---|
| `Music::play(path, looping)` | Auto-detects `.wav`, `.ads`, or `.vag` from `host:`, `cdrom0:`, `mass:`, or `hdd0:`. | `Music::play("host:bgm.ads", true)?;` |
| `Music::play_wav(path, looping)` / `play_wav_bytes(bytes, looping)` | Plays PCM `.wav` from disk or embedded `&'static [u8]`. | `Music::play_wav("host:theme.wav", true)?;` |
| `Music::play_adpcm(path, looping)` / `play_adpcm_bytes(bytes, looping)` | Plays `.ads` (interleaved stereo) or `.vag` (mono) ADPCM. | `Music::play_adpcm("cdrom0:\\BGM.ADS;1", true)?;` |
| `Music::pause()` / `resume()` / `stop()` / `is_playing()` | Controls playback (`stop()` automatically resumes `Synth`). | `Music::pause();` |
| `Music::set_volume(0.0..=1.0)` / `volume()` | Sets or reads normalized music volume. | `Music::set_volume(0.75);` |
| `Music::position_secs()` / `duration_secs()` / `seek_secs(t)` | Playback position, total duration, and seeking in seconds. | `Music::seek_secs(30.0);` |

### Direct SPU2 Control (`ps2::sound::{Sound, Sfx, AudioStream, AdpcmStream}`)

| Type / Method | Description | Quick Example |
|---|---|---|
| `Sound::init() -> Result<(), AudsrvError>` | Initializes the `AUDSRV` server on the IOP. | `Sound::init()?;` |
| `Sound::set_volume(vol: i32)` | Master PCM stream volume (`0..=100`). | `Sound::set_volume(80);` |
| `Sound::set_stream_format(AudsrvFmt)` | Sets sample rate (`8000`–`48000` Hz), bits (`16`), and channels (`1`/`2`). | `Sound::set_stream_format(wav.to_audsrv_fmt())?;` |
| `Sound::stop_stream()` | Stops PCM stream playback immediately. | `Sound::stop_stream();` |
| `Sfx::load_vag_bytes(id, bytes)` | Uploads Sony `.vag` ADPCM bytes directly into SPU2 RAM. | `let s = Sfx::load_vag_bytes(0, &data)?;` |
| `sfx.play(ch, vol, pan)` / `sfx.is_playing(ch)` / `sfx.free()` | Plays (`ch = -1` auto or `0..23`), queries voice state, or frees the slot. | `s.play(-1, 90, 0);` |
| `WavHeader::parse(bytes)` | Zero-heap RIFF/WAVE header parser (`to_audsrv_fmt()`). | `let wav = WavHeader::parse(&hdr)?;` |
| `AudioStream::<BUF>::from_wav_header(wav, looping)` | Incremental PCM streamer (`play`, `pause`, `set_volume`, `pull_next_chunk`). | `let chunk = bgm.pull_next_chunk(&mut f, 2048)?;` |

---

> **See also:** [Loop & Boot (`audio = true`)](loop-and-boot.md) · [System & Files](system-fs-archive.md) · [Console UI](ui.md) · [API Index](README.md)
