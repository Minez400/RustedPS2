//! Efeitos sonoros pentatonicos e pad ambiente via `ps2::sound::Synth` (`#[ps2::main(audio = true)]`).

use ps2::prelude::{Rng32, Synth};

// Pentatonic PS2 crystal bell frequencies in Hz (D5..D7).
const CHIME_SCALE_HZ: [f32; 8] = [
    587.33, 659.25, 739.99, 880.0, 987.77, 1174.66, 1318.51, 1479.98,
];

pub struct SynthAudio {
    pub ready: bool,
    last_muted: bool,
}

impl SynthAudio {
    pub fn init() -> Self {
        let ready = Synth::is_ready();
        Synth::set_volume(0.84);
        Synth::set_drone_chord([146.83, 220.00, 329.63]);
        Synth::set_ambient_drone(ready, 0.055);
        Self {
            ready,
            last_muted: false,
        }
    }

    fn voice(&self, freq_hz: f32, amp: f32, decay: f32, pan: f32, bell_mix: f32) {
        if self.ready && !self.last_muted {
            Synth::play_voice(freq_hz, 0.0, amp, decay, pan, bell_mix);
        }
    }

    pub fn play_click(&self, combo: u32, is_crit: bool, rng: &mut Rng32) {
        let note_idx = (combo as usize) % CHIME_SCALE_HZ.len();
        let base_hz = CHIME_SCALE_HZ[note_idx];
        let pan = (rng.next_f32() - 0.5) * 0.7;
        self.voice(base_hz, 0.24, 11.5, pan, 0.35);
        if is_crit {
            self.voice(base_hz * 1.5, 0.20, 7.5, -pan, 0.48);
        }
    }

    pub fn play_buy(&self) {
        self.voice(587.33, 0.22, 6.2, -0.35, 0.30);
        self.voice(739.99, 0.19, 5.4, 0.0, 0.35);
        self.voice(880.00, 0.20, 4.6, 0.35, 0.42);
    }

    pub fn play_denied(&self) {
        self.voice(196.00, 0.18, 16.0, -0.15, 0.10);
        self.voice(164.81, 0.16, 13.0, 0.15, 0.12);
    }

    pub fn play_golden_spawn(&self) {
        self.voice(987.77, 0.16, 4.2, -0.45, 0.55);
        self.voice(1318.51, 0.18, 3.6, 0.0, 0.60);
        self.voice(1479.98, 0.16, 3.2, 0.45, 0.65);
    }

    pub fn play_golden(&self) {
        self.voice(587.33, 0.24, 3.2, -0.4, 0.45);
        self.voice(880.00, 0.22, 2.8, 0.0, 0.50);
        self.voice(1174.66, 0.20, 2.5, 0.4, 0.55);
        self.voice(1479.98, 0.18, 2.2, 0.0, 0.60);
    }

    pub fn play_achievement(&self) {
        self.voice(739.99, 0.20, 3.8, -0.4, 0.42);
        self.voice(880.00, 0.20, 3.4, -0.1, 0.48);
        self.voice(1174.66, 0.22, 2.9, 0.2, 0.52);
        self.voice(1479.98, 0.18, 2.5, 0.45, 0.58);
    }

    pub fn play_rebirth(&self) {
        self.voice(293.66, 0.24, 1.9, -0.5, 0.28);
        self.voice(440.00, 0.22, 2.0, -0.2, 0.35);
        self.voice(587.33, 0.22, 2.2, 0.0, 0.45);
        self.voice(880.00, 0.20, 2.4, 0.25, 0.52);
        self.voice(1174.66, 0.18, 2.6, 0.5, 0.60);
    }

    pub fn step_and_stream(&mut self, muted: bool, energy: f32) {
        if !self.ready {
            return;
        }
        if muted != self.last_muted {
            self.last_muted = muted;
            Synth::set_muted(muted);
        }
        if !muted {
            let vol = 0.055 + 0.045 * energy.clamp(0.0, 1.0);
            Synth::set_ambient_drone(true, vol);
        }
    }
}
