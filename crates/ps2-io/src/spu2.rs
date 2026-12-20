//! PlayStation 2 SPU2 (48 hardware voices, 2 MB SPU2 RAM) resource manager and `.vag` parser.
//! Hardware limits verified against `ps2tek` and `ps2sdk` (`libsd` / `audsrv`).

use ps2_formats::{MAGIC_VAGP, VAG_HEADER_SIZE};

pub const SPU2_TOTAL_VOICES: usize = 48;
pub const SPU2_VOICES_PER_CORE: usize = 24;
pub const SPU2_NATIVE_HZ: u32 = 48_000;
pub const SPU2_PITCH_UNITY: u16 = 0x1000;
pub const SPU2_MAX_VOLUME: u16 = 0x3FFF;
/// First usable address in SPU2 RAM after IOP reserved/reverb scratch area (`0x5010`).
pub const SPU2_RAM_USER_START: u32 = 0x0000_5010;
/// Total SPU2 sound RAM size (2 MB).
pub const SPU2_RAM_TOTAL_BYTES: u32 = 2 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spu2Error {
    InvalidVagHeader,
    OutOfSoundRam,
    NoFreeVoice,
}

/// Parsed Sony `.vag` ADPCM metadata header (48 bytes big-endian).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VagHeaderInfo {
    pub version: u32,
    pub data_size: u32,
    pub sample_rate: u32,
}

/// Parses a 48-byte big-endian Sony `.vag` header (`VAGp`).
pub fn parse_vag_header(bytes: &[u8]) -> Result<VagHeaderInfo, Spu2Error> {
    if bytes.len() < VAG_HEADER_SIZE || bytes[0..4] != MAGIC_VAGP {
        return Err(Spu2Error::InvalidVagHeader);
    }
    let version = u32::from_be_bytes(bytes[4..8].try_into().unwrap());
    let data_size = u32::from_be_bytes(bytes[12..16].try_into().unwrap());
    let sample_rate = u32::from_be_bytes(bytes[16..20].try_into().unwrap());
    if sample_rate == 0 {
        return Err(Spu2Error::InvalidVagHeader);
    }
    Ok(VagHeaderInfo {
        version,
        data_size,
        sample_rate,
    })
}

/// Converts a sample rate in Hz to the SPU2 hardware 16-bit pitch register value
/// (`0x1000` = 48,000 Hz, clamped to hardware maximum `0x3FFF`).
#[inline]
pub const fn hz_to_spu2_pitch(sample_rate_hz: u32) -> u16 {
    let raw = ((sample_rate_hz as u64) * (SPU2_PITCH_UNITY as u64)) / (SPU2_NATIVE_HZ as u64);
    if raw > 0x3FFF {
        0x3FFF
    } else if raw == 0 {
        1
    } else {
        raw as u16
    }
}

/// SPU2 hardware ADSR1/ADSR2 envelope register encoder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AdsrConfig {
    pub attack_rate: u8,
    pub decay_rate: u8,
    pub sustain_level: u8,
    pub sustain_rate: u8,
    pub release_rate: u8,
}

impl AdsrConfig {
    /// Immediate full-volume envelope for sound effects (zero attack delay, full sustain).
    pub const INSTANT_SFX: Self = Self {
        attack_rate: 0,
        decay_rate: 0,
        sustain_level: 15,
        sustain_rate: 0,
        release_rate: 8,
    };

    /// Encodes `(ADSR1, ADSR2)` 16-bit hardware register values.
    #[inline]
    pub const fn encode(self) -> (u16, u16) {
        let adsr1 = ((self.sustain_level as u16) & 0xF)
            | (((self.decay_rate as u16) & 0xF) << 4)
            | (((self.attack_rate as u16) & 0x7F) << 8);
        let adsr2 = ((self.release_rate as u16) & 0x1F) | (((self.sustain_rate as u16) & 0x7F) << 6);
        (adsr1, adsr2)
    }
}

/// Handle to a resident ADPCM sample uploaded to SPU2 RAM.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SoundSampleHandle {
    pub spu2_addr: u32,
    pub byte_len: u32,
    pub pitch: u16,
}

/// Identifies one of the 48 SPU2 hardware voices (`core` 0..=1, `voice` 0..=23).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VoiceId {
    pub core: u8,
    pub voice: u8,
}

/// Deterministic zero-allocation manager for SPU2 RAM (2 MB) and all 48 hardware voices.
pub struct Spu2Manager {
    ram_cursor: u32,
    ram_pinned: u32,
    voice_busy: [bool; SPU2_TOTAL_VOICES],
    master_volume: u16,
}

impl Spu2Manager {
    pub const fn new() -> Self {
        Self {
            ram_cursor: SPU2_RAM_USER_START,
            ram_pinned: SPU2_RAM_USER_START,
            voice_busy: [false; SPU2_TOTAL_VOICES],
            master_volume: SPU2_MAX_VOLUME,
        }
    }

    /// Reserves 16-byte aligned SPU2 RAM for an ADPCM `.vag` payload.
    pub fn alloc_sample(
        &mut self,
        adpcm_bytes: u32,
        sample_rate_hz: u32,
    ) -> Result<SoundSampleHandle, Spu2Error> {
        let aligned_len = adpcm_bytes
            .max(16)
            .checked_add(15)
            .ok_or(Spu2Error::OutOfSoundRam)?
            & !15;
        let aligned_addr = self
            .ram_cursor
            .checked_add(15)
            .ok_or(Spu2Error::OutOfSoundRam)?
            & !15;
        let end = aligned_addr
            .checked_add(aligned_len)
            .ok_or(Spu2Error::OutOfSoundRam)?;
        if end > SPU2_RAM_TOTAL_BYTES {
            return Err(Spu2Error::OutOfSoundRam);
        }
        self.ram_cursor = end;
        Ok(SoundSampleHandle {
            spu2_addr: aligned_addr,
            byte_len: aligned_len,
            pitch: hz_to_spu2_pitch(sample_rate_hz),
        })
    }

    #[inline]
    pub const fn ram_cursor(&self) -> u32 {
        self.ram_cursor
    }

    #[inline]
    pub fn restore_ram_cursor(&mut self, cursor: u32) {
        if cursor >= SPU2_RAM_USER_START && cursor <= self.ram_cursor {
            self.ram_cursor = cursor;
        }
    }

    pub fn pin_ram_watermark(&mut self) {
        self.ram_pinned = self.ram_cursor;
    }

    pub fn reset_level_ram(&mut self) {
        self.ram_cursor = self.ram_pinned;
    }

    #[inline]
    pub const fn free_ram_bytes(&self) -> u32 {
        SPU2_RAM_TOTAL_BYTES.saturating_sub(self.ram_cursor)
    }

    #[inline]
    pub const fn used_ram_bytes(&self) -> u32 {
        self.ram_cursor
    }

    /// Claims the next free hardware voice restricted to Core 0 (`0..23`), matching IOP `AUDSRV` ADPCM channels.
    pub fn acquire_core0_voice(&mut self) -> Result<VoiceId, Spu2Error> {
        let mut idx = 0;
        while idx < SPU2_VOICES_PER_CORE {
            if !self.voice_busy[idx] {
                self.voice_busy[idx] = true;
                return Ok(VoiceId {
                    core: 0,
                    voice: idx as u8,
                });
            }
            idx += 1;
        }
        Err(Spu2Error::NoFreeVoice)
    }

    /// Claims the next free hardware voice across Core 0 (0..23) and Core 1 (24..47).
    pub fn acquire_voice(&mut self) -> Result<VoiceId, Spu2Error> {
        let mut idx = 0;
        while idx < SPU2_TOTAL_VOICES {
            if !self.voice_busy[idx] {
                self.voice_busy[idx] = true;
                return Ok(VoiceId {
                    core: (idx / SPU2_VOICES_PER_CORE) as u8,
                    voice: (idx % SPU2_VOICES_PER_CORE) as u8,
                });
            }
            idx += 1;
        }
        Err(Spu2Error::NoFreeVoice)
    }

    pub fn release_voice(&mut self, id: VoiceId) {
        if id.core >= 2 || (id.voice as usize) >= SPU2_VOICES_PER_CORE {
            return;
        }
        let idx = (id.core as usize) * SPU2_VOICES_PER_CORE + (id.voice as usize);
        self.voice_busy[idx] = false;
    }

    /// Computes stereo `(left, right)` SPU2 volumes from `gain` (`0.0..=1.0`) and `pan` (`-1.0..=1.0`).
    #[inline]
    pub fn stereo_volumes(&self, gain: f32, pan: f32) -> (u16, u16) {
        let g = gain.clamp(0.0, 1.0) * (self.master_volume as f32);
        let p = pan.clamp(-1.0, 1.0);
        let l = (g * (1.0 - p.max(0.0))) as u16;
        let r = (g * (1.0 + p.min(0.0))) as u16;
        (l.min(SPU2_MAX_VOLUME), r.min(SPU2_MAX_VOLUME))
    }

    pub fn set_master_volume(&mut self, volume: u16) {
        self.master_volume = volume.min(SPU2_MAX_VOLUME);
    }
}

impl Default for Spu2Manager {
    fn default() -> Self {
        Self::new()
    }
}
