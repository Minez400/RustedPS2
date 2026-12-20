//! Fixed-capacity runtime SPU2 `.vag` sound sample registry & voice trigger helpers.

use ps2_formats::fnv1a_64;
use ps2_io::spu2::{parse_vag_header, SoundSampleHandle, Spu2Error, Spu2Manager, VoiceId};

#[inline]
const fn next_gen(g: u16) -> u16 {
    let n = g.wrapping_add(1);
    if n == 0 { 1 } else { n }
}

/// Generational handle to a resident SPU2 `.vag` sound sample (rejects stale/unloaded handles).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SoundHandle {
    index: u16,
    generation: u16,
}

impl SoundHandle {
    pub const INVALID: Self = Self {
        index: u16::MAX,
        generation: 0,
    };

    #[inline]
    pub const fn from_raw_parts(index: u16, generation: u16) -> Self {
        Self { index, generation }
    }

    #[inline]
    pub const fn index(self) -> usize {
        self.index as usize
    }

    #[inline]
    pub const fn generation(self) -> u16 {
        self.generation
    }

    #[inline]
    pub const fn is_valid(self) -> bool {
        self.index != u16::MAX && self.generation != 0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioError {
    NotFound,
    BankFull,
    DriverUnsupported,
    Spu2(Spu2Error),
}

impl From<Spu2Error> for AudioError {
    fn from(value: Spu2Error) -> Self {
        Self::Spu2(value)
    }
}

#[derive(Clone, Copy)]
struct SoundSlot {
    hash: u64,
    sample: SoundSampleHandle,
    last_voice: Option<VoiceId>,
    generation: u16,
    valid: bool,
}

impl SoundSlot {
    const EMPTY: Self = Self {
        hash: 0,
        sample: SoundSampleHandle {
            spu2_addr: 0,
            byte_len: 0,
            pitch: 0x1000,
        },
        last_voice: None,
        generation: 1,
        valid: false,
    };
}

/// Tracks up to `MAX` resident `.vag` sound effects inside the 2 MB SPU2 RAM pool.
pub struct SoundBank<const MAX: usize = 16> {
    slots: [SoundSlot; MAX],
}

impl<const MAX: usize> SoundBank<MAX> {
    pub const fn new() -> Self {
        Self {
            slots: [SoundSlot::EMPTY; MAX],
        }
    }

    pub fn load_vag_bytes(
        &mut self,
        hash: u64,
        vag_bytes: &[u8],
        spu2: &mut Spu2Manager,
    ) -> Result<SoundHandle, AudioError> {
        if let Some(idx) = (0..MAX).find(|&i| self.slots[i].valid && self.slots[i].hash == hash) {
            return Ok(SoundHandle::from_raw_parts(
                idx as u16,
                self.slots[idx].generation,
            ));
        }
        let info = parse_vag_header(vag_bytes)?;
        let free = (0..MAX)
            .find(|&i| !self.slots[i].valid)
            .ok_or(AudioError::BankFull)?;
        let saved_cursor = spu2.ram_cursor();
        let sample = spu2.alloc_sample(info.data_size, info.sample_rate)?;
        #[cfg(target_arch = "mips")]
        {
            if ps2_io::audsrv::hw::audsrv_init().is_err()
                || ps2_io::audsrv::hw::audsrv_load_adpcm(vag_bytes, (free + 1) as u32).is_err()
            {
                // Roll back SPU2 RAM cursor so driver errors never leak SPU2 RAM.
                spu2.restore_ram_cursor(saved_cursor);
                return Err(AudioError::DriverUnsupported);
            }
        }
        #[cfg(not(target_arch = "mips"))]
        let _ = saved_cursor;

        let generation = self.slots[free].generation;
        self.slots[free] = SoundSlot {
            hash,
            sample,
            last_voice: None,
            generation,
            valid: true,
        };
        Ok(SoundHandle::from_raw_parts(free as u16, generation))
    }

    pub fn load_vag_named(
        &mut self,
        name: &str,
        vag_bytes: &[u8],
        spu2: &mut Spu2Manager,
    ) -> Result<SoundHandle, AudioError> {
        self.load_vag_bytes(fnv1a_64(name), vag_bytes, spu2)
    }

    /// Claims/reuses a hardware SPU2 voice and triggers playback via IOP `AUDSRV` on PS2 hardware.
    pub fn trigger(
        &mut self,
        handle: SoundHandle,
        spu2: &mut Spu2Manager,
        gain: f32,
        pan: f32,
    ) -> bool {
        let idx = handle.index();
        let Some(slot) = self
            .slots
            .get_mut(idx)
            .filter(|s| s.valid && s.generation == handle.generation())
        else {
            return false;
        };
        if let Some(prev_v) = slot.last_voice.take() {
            spu2.release_voice(prev_v);
        }
        let Ok(voice) = spu2.acquire_core0_voice() else {
            return false;
        };
        slot.last_voice = Some(voice);
        let _volumes = spu2.stereo_volumes(gain, pan);
        let _addr = slot.sample.spu2_addr;
        let _pitch = slot.sample.pitch;
        #[cfg(target_arch = "mips")]
        {
            let vol_pct = (gain.clamp(0.0, 1.0) * 100.0) as i32;
            let pan_pct = (pan.clamp(-1.0, 1.0) * 100.0) as i32;
            let ch = i32::from(voice.voice);
            let _ = ps2_io::audsrv::hw::audsrv_adpcm_set_volume_pan(ch, vol_pct, pan_pct);
            let _ = ps2_io::audsrv::hw::audsrv_ch_play_adpcm(ch, (idx + 1) as u32);
        }
        true
    }

    /// Unloads a single sound slot, releasing its SPU2 voice and freeing IOP ADPCM slot on hardware.
    pub fn unload(&mut self, handle: SoundHandle, spu2: &mut Spu2Manager) -> bool {
        let idx = handle.index();
        let Some(slot) = self
            .slots
            .get_mut(idx)
            .filter(|s| s.valid && s.generation == handle.generation())
        else {
            return false;
        };
        if let Some(v) = slot.last_voice.take() {
            spu2.release_voice(v);
        }
        #[cfg(target_arch = "mips")]
        {
            let _ = ps2_io::audsrv::hw::audsrv_free_adpcm((idx + 1) as u32);
        }
        slot.valid = false;
        slot.generation = next_gen(slot.generation);
        true
    }

    /// Clears all sound slots, releasing every SPU2 voice and IOP ADPCM slot cleanly.
    pub fn clear_and_release(&mut self, spu2: &mut Spu2Manager) {
        let mut i = 0;
        while i < MAX {
            if let Some(v) = self.slots[i].last_voice.take() {
                spu2.release_voice(v);
            }
            if self.slots[i].valid {
                #[cfg(target_arch = "mips")]
                {
                    let _ = ps2_io::audsrv::hw::audsrv_free_adpcm((i + 1) as u32);
                }
                self.slots[i].valid = false;
                self.slots[i].generation = next_gen(self.slots[i].generation);
            }
            i += 1;
        }
    }

    /// Clears slot entries without touching `Spu2Manager` voices (prefer [`Self::clear_and_release`]).
    pub fn clear(&mut self) {
        let mut i = 0;
        while i < MAX {
            self.slots[i].last_voice = None;
            if self.slots[i].valid {
                self.slots[i].valid = false;
                self.slots[i].generation = next_gen(self.slots[i].generation);
            }
            i += 1;
        }
    }
}

impl<const MAX: usize> Default for SoundBank<MAX> {
    fn default() -> Self {
        Self::new()
    }
}
