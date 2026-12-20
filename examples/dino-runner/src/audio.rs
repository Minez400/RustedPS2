//! Authentic 8-bit Chrome Dino sound effects synthesized on PS2 SPU2 via `ps2::sound::Synth`.

use ps2::sound::Synth;

/// Retro sound controller with two-note milestone chime scheduling (`B5 -> E6`).
pub struct DinoAudio {
    chime_delay: f32,
    chime_pending: bool,
}

impl DinoAudio {
    pub const fn new() -> Self {
        Self {
            chime_delay: 0.0,
            chime_pending: false,
        }
    }

    pub fn set_muted(&self, muted: bool) {
        Synth::set_muted(muted);
    }

    /// Advances scheduled multi-note effects (must be called once per frame).
    pub fn tick(&mut self, dt: f32) {
        if !self.chime_pending {
            return;
        }
        self.chime_delay -= dt;
        if self.chime_delay <= 0.0 {
            self.chime_pending = false;
            // Second high note of Chrome's 100-point chime (E6 ~ 1318.5 Hz)
            Synth::play_voice(1318.5, 0.0, 0.34, 8.5, 0.0, 0.20);
        }
    }

    /// Crisp upward blip matching Chrome Dino's jump SFX.
    pub fn play_jump(&self) {
        Synth::play_voice(460.0, 1400.0, 0.28, 22.0, 0.0, 0.12);
    }

    /// Iconic two-tone 100-point achievement ding (`B5 -> E6`).
    pub fn play_milestone(&mut self) {
        Synth::play_voice(987.8, 0.0, 0.30, 16.0, 0.0, 0.18);
        self.chime_delay = 0.085;
        self.chime_pending = true;
    }

    /// Crunchy low retro crash thud matching Chrome Dino's Game Over SFX.
    pub fn play_crash(&mut self) {
        self.chime_pending = false;
        Synth::play_voice(195.0, -520.0, 0.42, 11.0, 0.0, 0.45);
        Synth::play_voice(112.0, -180.0, 0.34, 9.5, 0.0, 0.35);
    }

    /// Subtle UI navigation tick in the Title Menu.
    pub fn play_menu_move(&self) {
        Synth::play_voice(660.0, 120.0, 0.14, 38.0, 0.0, 0.10);
    }

    /// Crisp UI confirm blip in the Title Menu.
    pub fn play_menu_confirm(&self) {
        Synth::play_voice(784.0, 420.0, 0.22, 20.0, 0.0, 0.15);
    }
}
