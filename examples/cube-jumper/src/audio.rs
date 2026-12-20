//! Efeitos sonoros e pad atmosferico por fase usando o sintetizador nativo `ps2::sound::Synth`
//! (`#[ps2::main(audio = true)]` embarca e atualiza `rps2-audio.irx` automaticamente).

use ps2::prelude::Synth;

const LEVEL_PADS: [[f32; 3]; 3] = [
    [146.83, 220.00, 329.63],
    [164.81, 246.94, 392.00],
    [185.00, 277.18, 440.00],
];

pub struct SynthAudio {
    pub ready: bool,
    pub muted: bool,
    last_level: usize,
    last_paused: bool,
}

impl SynthAudio {
    pub fn init(muted: bool) -> Self {
        let ready = Synth::is_ready();
        Synth::set_volume(0.86);
        Synth::set_muted(muted);
        Synth::set_drone_chord(LEVEL_PADS[0]);
        Synth::set_ambient_drone(ready, 0.042);
        Self {
            ready,
            muted,
            last_level: 0,
            last_paused: false,
        }
    }

    pub fn set_muted(&mut self, muted: bool) {
        self.muted = muted;
        Synth::set_muted(muted);
    }

    /// Ajusta acorde e volume do pad ambiental quando a fase ou pausa mudam (streaming e automatico no SDK).
    pub fn sync_state(&mut self, paused: bool, level_idx: usize) {
        if !self.ready {
            return;
        }
        let idx = level_idx % LEVEL_PADS.len();
        if idx != self.last_level {
            self.last_level = idx;
            Synth::set_drone_chord(LEVEL_PADS[idx]);
        }
        if paused != self.last_paused {
            self.last_paused = paused;
            Synth::set_ambient_drone(true, if paused { 0.018 } else { 0.042 });
        }
    }

    fn voice(&self, freq_hz: f32, slide: f32, amp: f32, decay: f32, pan: f32, bell_mix: f32) {
        if self.ready && !self.muted {
            Synth::play_voice(freq_hz, slide, amp, decay, pan, bell_mix);
        }
    }

    pub fn play_menu_move(&self) {
        self.voice(660.0, 260.0, 0.16, 22.0, 0.0, 0.30);
    }

    pub fn play_menu_select(&self) {
        self.voice(587.33, 0.0, 0.18, 12.0, -0.2, 0.35);
        self.voice(880.00, 0.0, 0.18, 9.5, 0.2, 0.42);
    }

    pub fn play_menu_back(&self) {
        self.voice(440.0, -320.0, 0.16, 15.0, 0.0, 0.20);
    }

    pub fn play_jump(&self) {
        self.voice(310.0, 920.0, 0.24, 11.0, 0.0, 0.25);
    }

    pub fn play_double_jump(&self) {
        self.voice(520.0, 1280.0, 0.22, 9.5, -0.2, 0.42);
        self.voice(780.0, 960.0, 0.16, 10.5, 0.2, 0.45);
    }

    pub fn play_land(&self, impact: f32) {
        let vol = (impact * 0.016).clamp(0.08, 0.24);
        self.voice(135.0, -240.0, vol, 18.0, 0.0, 0.08);
    }

    pub fn play_dash(&self) {
        self.voice(680.0, -900.0, 0.20, 10.0, -0.35, 0.50);
        self.voice(960.0, -1100.0, 0.18, 11.0, 0.35, 0.55);
    }

    pub fn play_bounce(&self) {
        self.voice(280.0, 1450.0, 0.25, 6.2, -0.25, 0.38);
        self.voice(420.0, 1650.0, 0.22, 5.8, 0.25, 0.45);
    }

    pub fn play_crumble(&self) {
        self.voice(185.0, -190.0, 0.20, 13.0, 0.0, 0.15);
    }

    pub fn play_crystal_combo(&self, combo: u8) {
        const SCALE: [f32; 8] = [
            880.00, 987.77, 1108.73, 1318.51, 1479.98, 1760.00, 1975.53, 2217.46,
        ];
        let idx = (combo.saturating_sub(1) as usize).min(SCALE.len() - 1);
        let root = SCALE[idx];
        self.voice(root, 120.0, 0.22, 5.6, -0.3, 0.48);
        self.voice(root * 1.498, 80.0, 0.20, 4.8, 0.3, 0.56);
    }

    pub fn play_save_ok(&self) {
        self.voice(659.25, 0.0, 0.16, 8.5, -0.25, 0.40);
        self.voice(987.77, 0.0, 0.18, 6.2, 0.25, 0.48);
    }

    pub fn play_checkpoint(&self) {
        self.voice(587.33, 0.0, 0.22, 4.2, -0.35, 0.38);
        self.voice(880.00, 0.0, 0.20, 3.6, 0.35, 0.48);
    }

    pub fn play_fall(&self) {
        self.voice(320.0, -520.0, 0.22, 5.2, 0.0, 0.18);
    }

    pub fn play_win(&self) {
        self.voice(587.33, 0.0, 0.22, 2.4, -0.45, 0.42);
        self.voice(739.99, 0.0, 0.20, 2.3, -0.15, 0.46);
        self.voice(880.00, 0.0, 0.22, 2.2, 0.15, 0.50);
        self.voice(1174.66, 0.0, 0.20, 2.0, 0.45, 0.56);
    }
}
