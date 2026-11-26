//! Fixed-capacity runtime SPU2 `.vag` sound sample registry & voice trigger helpers.

use ps2_formats::fnv1a_64;
use ps2_io::spu2::{parse_vag_header, SoundSampleHandle, Spu2Error, Spu2Manager, VoiceId};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SoundHandle(pub u16);

impl SoundHandle {
    pub const INVALID: Self = Self(u16::MAX);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioError {
    NotFound,
    BankFull,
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
            return Ok(SoundHandle(idx as u16));
        }
        let info = parse_vag_header(vag_bytes)?;
        let free = (0..MAX)
            .find(|&i| !self.slots[i].valid)
            .ok_or(AudioError::BankFull)?;
        let sample = spu2.alloc_sample(info.data_size, info.sample_rate)?;
        self.slots[free] = SoundSlot {
            hash,
            sample,
            last_voice: None,
            valid: true,
        };
        Ok(SoundHandle(free as u16))
    }

    pub fn load_vag_named(
        &mut self,
        name: &str,
        vag_bytes: &[u8],
        spu2: &mut Spu2Manager,
    ) -> Result<SoundHandle, AudioError> {
        self.load_vag_bytes(fnv1a_64(name), vag_bytes, spu2)
    }

    /// Claims/reuses a hardware SPU2 voice and computes left/right volume registers for playback.
    pub fn trigger(&mut self, handle: SoundHandle, spu2: &mut Spu2Manager, gain: f32, pan: f32) -> bool {
        let idx = handle.0 as usize;
        let Some(slot) = self.slots.get_mut(idx).filter(|s| s.valid) else {
            return false;
        };
        if let Some(prev_v) = slot.last_voice {
            spu2.release_voice(prev_v);
        }
        let Ok(voice) = spu2.acquire_voice() else {
            return false;
        };
        slot.last_voice = Some(voice);
        let _volumes = spu2.stereo_volumes(gain, pan);
        let _addr = slot.sample.spu2_addr;
        let _pitch = slot.sample.pitch;
        true
    }

    pub fn clear(&mut self) {
        let mut i = 0;
        while i < MAX {
            self.slots[i].valid = false;
            i += 1;
        }
    }
}

impl<const MAX: usize> Default for SoundBank<MAX> {
    fn default() -> Self {
        Self::new()
    }
}
