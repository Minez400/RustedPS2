//! Zero-allocation Scratchpad-friendly particle emitter (`<= 16 KB` for `N <= 256`, `#![no_std]`).
//! Designed to live directly inside PS2 EE `0x7000_0000` Scratchpad RAM (`ps2_hal::mmio::SCRATCHPAD_BASE`).

use ps2_formats::Rgba32;
use ps2_gs::tex_regs::BlendMode;
use ps2_hal::gif::GifPacket;

use crate::draw2d::Color;
use crate::ui::UiContext;

const TRANSPARENT_RGBA: Rgba32 = Rgba32::new(0, 0, 0, 0);

#[derive(Clone, Copy, Debug)]
pub struct Particle {
    pub pos: [f32; 3],
    pub vel: [f32; 3],
    pub life: f32,
    pub inv_max_life: f32,
    pub size_start: f32,
    pub size_end: f32,
    pub color_start: Rgba32,
    pub color_end: Rgba32,
    pub active: bool,
}

impl Default for Particle {
    fn default() -> Self {
        Self {
            pos: [0.0; 3],
            vel: [0.0; 3],
            life: 0.0,
            inv_max_life: 1.0,
            size_start: 4.0,
            size_end: 0.0,
            color_start: Rgba32::WHITE,
            color_end: TRANSPARENT_RGBA,
            active: false,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ParticleSpawnConfig {
    pub origin: [f32; 3],
    pub vel_min: [f32; 3],
    pub vel_max: [f32; 3],
    pub life_secs: f32,
    pub size_start: f32,
    pub size_end: f32,
    pub color_start: Rgba32,
    pub color_end: Rgba32,
}

impl Default for ParticleSpawnConfig {
    fn default() -> Self {
        Self {
            origin: [0.0; 3],
            vel_min: [-20.0, -40.0, 0.0],
            vel_max: [20.0, -10.0, 0.0],
            life_secs: 1.0,
            size_start: 8.0,
            size_end: 1.0,
            color_start: Rgba32::WHITE,
            color_end: TRANSPARENT_RGBA,
        }
    }
}

/// Fixed-capacity particle system fitting cleanly inside PS2 EE 16 KB Scratchpad for `N <= 256`.
pub struct ParticleEmitter<const MAX: usize> {
    slots: [Particle; MAX],
    rng_state: u32,
    active_count: u16,
}

impl<const MAX: usize> ParticleEmitter<MAX> {
    pub const fn new(seed: u32) -> Self {
        let non_zero_seed = if seed == 0 { 0x9E37_79B9 } else { seed };
        Self {
            slots: [Particle {
                pos: [0.0; 3],
                vel: [0.0; 3],
                life: 0.0,
                inv_max_life: 1.0,
                size_start: 4.0,
                size_end: 0.0,
                color_start: Rgba32::WHITE,
                color_end: TRANSPARENT_RGBA,
                active: false,
            }; MAX],
            rng_state: non_zero_seed,
            active_count: 0,
        }
    }

    /// Safe in-place initialization directly into a `MaybeUninit<Self>` slot (keeps ~13 KB off EE stack).
    pub fn init_in_place_slot(dst: &mut core::mem::MaybeUninit<Self>, seed: u32) -> &mut Self {
        // Safety: `init_in_place` initializes every field of `ParticleEmitter<MAX>`.
        unsafe {
            Self::init_in_place(dst.as_mut_ptr(), seed);
            dst.assume_init_mut()
        }
    }

    /// Initializes `ParticleEmitter<MAX>` directly in-place at `dst` without a stack temporary.
    ///
    /// # Safety
    /// `dst` must be valid, properly aligned, and writable for `size_of::<Self>()` bytes.
    pub unsafe fn init_in_place(dst: *mut Self, seed: u32) {
        let non_zero_seed = if seed == 0 { 0x9E37_79B9 } else { seed };
        let empty = Particle {
            pos: [0.0; 3],
            vel: [0.0; 3],
            life: 0.0,
            inv_max_life: 1.0,
            size_start: 4.0,
            size_end: 0.0,
            color_start: Rgba32::WHITE,
            color_end: TRANSPARENT_RGBA,
            active: false,
        };
        let mut i = 0;
        while i < MAX {
            unsafe { core::ptr::addr_of_mut!((*dst).slots[i]).write(empty) };
            i += 1;
        }
        unsafe {
            core::ptr::addr_of_mut!((*dst).rng_state).write(non_zero_seed);
            core::ptr::addr_of_mut!((*dst).active_count).write(0);
        }
    }

    #[inline]
    pub const fn active_count(&self) -> usize {
        self.active_count as usize
    }

    #[inline]
    pub fn clear(&mut self) {
        for p in &mut self.slots {
            p.active = false;
        }
        self.active_count = 0;
    }

    #[inline]
    fn next_u32(&mut self) -> u32 {
        let mut x = self.rng_state;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng_state = x;
        x
    }

    #[inline]
    fn rand_unit(&mut self) -> f32 {
        (self.next_u32() & 0xFFFF) as f32 / 65535.0
    }

    pub fn emit(&mut self, count: usize, cfg: &ParticleSpawnConfig) -> usize {
        let mut spawned = 0usize;
        let max_life = if cfg.life_secs.is_finite() {
            cfg.life_secs.max(1e-3)
        } else {
            1.0
        };
        let inv_max = 1.0 / max_life;

        for idx in 0..MAX {
            if spawned >= count {
                break;
            }
            if !self.slots[idx].active {
                let rx = self.rand_unit();
                let ry = self.rand_unit();
                let rz = self.rand_unit();
                self.slots[idx] = Particle {
                    pos: cfg.origin,
                    vel: [
                        cfg.vel_min[0] + (cfg.vel_max[0] - cfg.vel_min[0]) * rx,
                        cfg.vel_min[1] + (cfg.vel_max[1] - cfg.vel_min[1]) * ry,
                        cfg.vel_min[2] + (cfg.vel_max[2] - cfg.vel_min[2]) * rz,
                    ],
                    life: max_life,
                    inv_max_life: inv_max,
                    size_start: cfg.size_start,
                    size_end: cfg.size_end,
                    color_start: cfg.color_start,
                    color_end: cfg.color_end,
                    active: true,
                };
                spawned += 1;
                self.active_count += 1;
            }
        }
        spawned
    }

    pub fn step(&mut self, dt: f32, gravity: [f32; 3]) {
        if !dt.is_finite() || dt <= 0.0 || self.active_count == 0 {
            return;
        }
        let mut alive = 0u16;
        for p in &mut self.slots {
            if !p.active {
                continue;
            }
            p.life -= dt;
            if p.life <= 0.0 {
                p.active = false;
                continue;
            }
            p.vel[0] += gravity[0] * dt;
            p.vel[1] += gravity[1] * dt;
            p.vel[2] += gravity[2] * dt;
            p.pos[0] += p.vel[0] * dt;
            p.pos[1] += p.vel[1] * dt;
            p.pos[2] += p.vel[2] * dt;
            alive += 1;
        }
        self.active_count = alive;
    }

    /// Submits active screen-space billboard quads into a GS `GifPacket`.
    /// Batches `ALPHA_1` + `PRIM(Sprite)` once (`3` QWs/particle instead of `10` QWs/particle).
    pub fn render_2d<const N: usize>(
        &self,
        pkt: &mut GifPacket<N>,
        ui: &UiContext,
        blend: BlendMode,
    ) {
        use ps2_gs::tex_regs::{encode_alpha, AlphaConfig};
        use ps2_hal::gs_regs::{
            coord_to_gs_fixed4, encode_xyz2, GsPrimConfig, GsPrimType, GsReg,
        };

        if self.active_count == 0 || pkt.remaining() < 6 {
            return;
        }
        if blend.uses_alpha_blend() {
            let _ = pkt.push_ad(GsReg::Alpha1, encode_alpha(blend.alpha_config()));
        }
        let prim = GsPrimConfig {
            alpha_blend: blend.uses_alpha_blend(),
            ..GsPrimConfig::flat(GsPrimType::Sprite)
        };
        let _ = pkt.push_ad(GsReg::Prim, prim.encode());
        for p in &self.slots {
            if !p.active {
                continue;
            }
            if pkt.remaining() < 4 {
                break;
            }
            let t = (1.0 - (p.life * p.inv_max_life)).clamp(0.0, 1.0);
            let half = (p.size_start + (p.size_end - p.size_start) * t) * 0.5;
            let color = Color::lerp(p.color_start, p.color_end, t);
            let fx0 = coord_to_gs_fixed4(p.pos[0] - half, ui.origin_x);
            let fy0 = coord_to_gs_fixed4(p.pos[1] - half, ui.origin_y);
            let fx1 = coord_to_gs_fixed4(p.pos[0] + half, ui.origin_x);
            let fy1 = coord_to_gs_fixed4(p.pos[1] + half, ui.origin_y);
            let _ = pkt.push_ad(GsReg::Rgbaq, color.to_gs_rgbaq(1.0));
            let _ = pkt.push_ad(GsReg::Xyz2, encode_xyz2(fx0, fy0, 0));
            let _ = pkt.push_ad(GsReg::Xyz2, encode_xyz2(fx1, fy1, 0));
        }
        if blend.uses_alpha_blend() && pkt.remaining() >= 1 {
            let _ = pkt.push_ad(GsReg::Alpha1, encode_alpha(AlphaConfig::STANDARD_BLEND));
        }
    }
}

/// Initializes and returns a mutable Scratchpad-resident `ParticleEmitter<256>` at `0x7000_0000`.
/// Initializes directly in place to avoid putting ~13 KB on the EE stack.
///
/// Panics if called more than once (prevents creating aliasing `&'static mut` references to the
/// 16 KB Scratchpad).
///
/// # Safety
/// Must be called only on PlayStation 2 EE hardware when `0x7000_0000..0x7000_4000` is not
/// concurrently used by any other Scratchpad DMA or resident buffer.
#[cfg(target_arch = "mips")]
pub unsafe fn init_scratchpad_emitter(seed: u32) -> &'static mut ParticleEmitter<256> {
    const {
        assert!(
            core::mem::size_of::<ParticleEmitter<256>>() <= 16_384,
            "ParticleEmitter<256> exceeds 16 KB EE Scratchpad RAM"
        );
    }
    static CLAIMED: ps2_hal::critical::CriticalCell<bool> =
        ps2_hal::critical::CriticalCell::new(false);
    assert!(
        !CLAIMED.replace(true),
        "init_scratchpad_emitter may only be called once"
    );
    let ptr = ps2_hal::mmio::SCRATCHPAD_BASE as *mut ParticleEmitter<256>;
    unsafe {
        core::ptr::write_bytes(ptr, 0, 1);
        (*ptr).rng_state = if seed == 0 { 0x9E37_79B9 } else { seed };
        &mut *ptr
    }
}
