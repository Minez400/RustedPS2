# 🔊 Áudio SPU2 & Sintetizador (`ps2::sound` & `Synth`)

`🌍 No prelude` (`Synth`, `SynthPreset`, `load_sound`, `play_sound`, `play_sound_ex`) · Controle direto: `use ps2::sound::{Sound, Sfx, AudioStream, WavHeader};`

Motor de áudio sobre o chip **SPU2** do PlayStation 2 (**48 canais de hardware** e **2 MB de SPU2 RAM**) impulsionado pelo driver nativo em Rust **`rps2-audio.irx`** (`AUDSRV`). Oferece sintetizador retrô zero-asset (`Synth`), efeitos `.wav` cozidos automaticamente para `.vag` ADPCM e streaming PCM longo via `AudioStream`.

---

## 💡 Quando Usar

- Adicionar efeitos sonoros retrô (pulo, moeda, clique, dano) e trilha ambiente sem nenhum arquivo `.wav` (`#[ps2::main(audio = true)]` + `Synth`).
- Tocar efeitos gravados (`.wav` em `assets/`, convertidos automaticamente para `.vag` ADPCM pelo `rps2`).
- Fazer streaming de músicas longas (`.wav` PCM) sem estourar os 2 MB de SPU2 RAM (`AudioStream`).

---

## 🎯 Exemplo de Uso

```rust
#![no_std]
#![no_main]

use ps2::prelude::*;

// `audio = true` embute `rps2-audio.irx` e alimenta o SPU2 automaticamente em `next_frame()`
#[ps2::main(resolution = "640x448p", audio = true)]
fn main() {
    Synth::set_drone_chord([146.83, 220.00, 329.63]);
    Synth::set_ambient_drone(true, 0.14);

    // Efeito cozido automaticamente de `assets/sfx/jump.wav`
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
            // Voz customizada: freq, pitch_slide (Hz/s), amp, decay, pan, bell_mix
            Synth::play_voice(310.0, 920.0, 0.24, 11.0, 0.0, 0.30);
        }
    }
}
```

---

## 📖 Referência da API

### Sintetizador Zero-Asset (`Synth` & `SynthPreset`)

| Função / Método | Descrição | Exemplo Rápido |
|---|---|---|
| `Synth::is_ready() -> bool` | Indica se o driver `rps2-audio.irx` foi inicializado com sucesso. | `if Synth::is_ready() { ... }` |
| `Synth::play(preset)` | Dispara preset pronto (`Click`, `Jump`, `Coin`, `Hit`, `Confirm`, `PowerUp`). | `Synth::play(SynthPreset::Coin);` |
| `Synth::play_tone(freq_hz, dur_s, vol, pan)` | Toca nota simples com frequência, duração, volume (`0..1`) e pan (`-1..1`). | `Synth::play_tone(440.0, 0.15, 0.6, 0.0);` |
| `Synth::play_voice(freq, slide, amp, decay, pan, bell)` | Voz sintetizada com varredura de pitch e harmônico metálico. | `Synth::play_voice(310.0, 920.0, 0.24, 11.0, 0.0, 0.3);` |
| `Synth::set_drone_chord([f0, f1, f2])` | Define acorde de 3 frequências (Hz) para o drone ambiente. | `Synth::set_drone_chord([110.0, 165.0, 220.0]);` |
| `Synth::set_ambient_drone(enabled, volume)` | Liga/desliga o drone ambiente contínuo. | `Synth::set_ambient_drone(true, 0.12);` |
| `Synth::set_volume(vol)` | Ajusta o volume mestre do sintetizador (`0.0..=1.0`). | `Synth::set_volume(0.8);` |
| `Synth::set_muted(bool)` / `Synth::is_muted()` | Silencia ou consulta estado de mudo. | `Synth::set_muted(muted);` |

### Efeitos `.vag` via Assets (`prelude`)

| Função | Descrição | Exemplo Rápido |
|---|---|---|
| `load_sound(path) -> SoundHandle` / `try_load_sound(path)` | Carrega `.vag` cozido de `assets/` no `data.rpak` para a SPU2 RAM. | `let sfx = load_sound("sfx/boom.wav");` |
| `play_sound(handle)` | Toca o efeito com volume máximo (`1.0`) e centro (`pan = 0.0`). | `play_sound(sfx);` |
| `play_sound_ex(handle, vol, pan)` | Toca com volume (`0.0..=1.0`) e panorâmica estéreo (`-1.0` esq .. `+1.0` dir). | `play_sound_ex(sfx, 0.7, -0.4);` |

### Música Plug-and-Play em 1 Linha (`Music` no `prelude`)

Streaming automático de **`.wav` (PCM 16-bit)** e **`.ads` / `.vag` (Sony ADPCM 4-bit, 3,5× menor)** bombeado automaticamente em cada `next_frame()` via `rps2-audio.irx`:

| Método | Descrição | Exemplo Rápido |
|---|---|---|
| `Music::play(path, looping)` | Auto-detecta `.wav`, `.ads` ou `.vag` de `host:`, `cdrom0:`, `mass:` ou `hdd0:`. | `Music::play("host:bgm.ads", true)?;` |
| `Music::play_wav(path, looping)` / `play_wav_bytes(bytes, looping)` | Toca `.wav` PCM de disco ou `&'static [u8]` embutido. | `Music::play_wav("host:tema.wav", true)?;` |
| `Music::play_adpcm(path, looping)` / `play_adpcm_bytes(bytes, looping)` | Toca `.ads` (estéreo intercalado) ou `.vag` (mono) com compressão 3,5:1. | `Music::play_adpcm("cdrom0:\\BGM.ADS;1", true)?;` |
| `Music::pause()` / `resume()` / `stop()` / `is_playing()` | Controla reprodução (`stop()` retoma o `Synth` automaticamente). | `Music::pause();` |
| `Music::set_volume(0.0..=1.0)` / `volume()` | Ajusta ou lê o volume normalizado da música. | `Music::set_volume(0.75);` |
| `Music::position_secs()` / `duration_secs()` / `seek_secs(t)` | Posição atual, duração total e seek em segundos. | `Music::seek_secs(30.0);` |

### Controle Direto SPU2 (`ps2::sound::{Sound, Sfx, AudioStream, AdpcmStream}`)

| Tipo / Método | Descrição | Exemplo Rápido |
|---|---|---|
| `Sound::init() -> Result<(), AudsrvError>` | Inicializa o servidor `AUDSRV` no IOP. | `Sound::init()?;` |
| `Sound::set_volume(vol: i32)` | Volume mestre do canal PCM de streaming (`0..=100`). | `Sound::set_volume(80);` |
| `Sound::set_stream_format(AudsrvFmt)` | Configura taxa (`44100`/`48000` Hz), bits (`8`/`16`) e canais (`1`/`2`). | `Sound::set_stream_format(wav.to_audsrv_fmt())?;` |
| `Sound::stop_stream()` | Para imediatamente a reprodução do stream PCM. | `Sound::stop_stream();` |
| `Sfx::load_vag_bytes(id, bytes)` | Envia bytes Sony `.vag` ADPCM diretamente para a SPU2 RAM. | `let s = Sfx::load_vag_bytes(0, &data)?;` |
| `sfx.play(ch, vol, pan)` / `sfx.is_playing(ch)` / `sfx.free()` | Dispara (`ch = -1` auto ou `0..23`), consulta estado ou libera slot. | `s.play(-1, 90, 0);` |
| `WavHeader::parse(bytes)` | Faz parsing de cabeçalho RIFF/WAVE sem heap (`to_audsrv_fmt()`). | `let wav = WavHeader::parse(&hdr)?;` |
| `AudioStream::<BUF>::from_wav_header(wav, looping)` | Streamer PCM incremental (`play`, `pause`, `set_volume`, `pull_next_chunk`). | `let chunk = bgm.pull_next_chunk(&mut f, 2048)?;` |

---

> 🔗 **Veja também:** [Loop & Boot (`audio = true`)](loop-and-boot.md) · [Sistema & Arquivos](system-fs-archive.md) · [UI de Console](ui.md) · [Índice da API](README.md)
