//! 2D PS2 startup mist clouds, starburst particles, click shockwaves, golden beacon, and floating `+N` popups.

use core::fmt::Write;
use ps2::prelude::*;
use ps2::screen::BlendMode;

use crate::format::{fmt_cubos, with_alpha, StackStr};
use crate::game::CrystalTheme;

const MAX_STARS: usize = 28;
const MAX_SPARKS: usize = 44;
const MAX_RINGS: usize = 6;
const MAX_POPUPS: usize = 14;

#[derive(Clone, Copy)]
struct BgStar {
    x: f32,
    y: f32,
    speed: f32,
    size: f32,
    phase: f32,
}

#[derive(Clone, Copy)]
struct ClickSpark {
    active: bool,
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    life: f32,
    max_life: f32,
    size: f32,
    color: Rgba32,
}

impl ClickSpark {
    const EMPTY: Self = Self {
        active: false,
        x: 0.0,
        y: 0.0,
        vx: 0.0,
        vy: 0.0,
        life: 0.0,
        max_life: 1.0,
        size: 3.0,
        color: WHITE,
    };
}

#[derive(Clone, Copy)]
struct ShockRing {
    active: bool,
    x: f32,
    y: f32,
    radius: f32,
    max_radius: f32,
    life: f32,
    max_life: f32,
    color: Rgba32,
}

impl ShockRing {
    const EMPTY: Self = Self {
        active: false,
        x: 0.0,
        y: 0.0,
        radius: 10.0,
        max_radius: 110.0,
        life: 0.0,
        max_life: 0.5,
        color: CYAN,
    };
}

#[derive(Clone, Copy)]
struct FloatingPopup {
    active: bool,
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    life: f32,
    max_life: f32,
    scale: f32,
    color: Rgba32,
    text: StackStr<20>,
}

impl FloatingPopup {
    const EMPTY: Self = Self {
        active: false,
        x: 0.0,
        y: 0.0,
        vx: 0.0,
        vy: -40.0,
        life: 0.0,
        max_life: 1.0,
        scale: 1.0,
        color: WHITE,
        text: StackStr::new(),
    };
}

pub struct FxState {
    stars: [BgStar; MAX_STARS],
    sparks: [ClickSpark; MAX_SPARKS],
    rings: [ShockRing; MAX_RINGS],
    popups: [FloatingPopup; MAX_POPUPS],
}

impl FxState {
    pub fn new(rng: &mut Rng32) -> Self {
        let mut stars = [BgStar {
            x: 0.0,
            y: 0.0,
            speed: 8.0,
            size: 1.5,
            phase: 0.0,
        }; MAX_STARS];
        for s in &mut stars {
            s.x = rng.next_f32() * 640.0;
            s.y = rng.next_f32() * 448.0;
            s.speed = 6.0 + rng.next_f32() * 14.0;
            s.size = 1.2 + rng.next_f32() * 1.8;
            s.phase = rng.next_f32() * core::f32::consts::TAU;
        }
        Self {
            stars,
            sparks: [ClickSpark::EMPTY; MAX_SPARKS],
            rings: [ShockRing::EMPTY; MAX_RINGS],
            popups: [FloatingPopup::EMPTY; MAX_POPUPS],
        }
    }

    pub fn spawn_click_burst(&mut self, origin: [f32; 2], gained: f64, is_crit: bool, color: Rgba32, rng: &mut Rng32) {
        let count = if is_crit { 14 } else { 8 };
        let mut spawned = 0;
        for sp in &mut self.sparks {
            if sp.active {
                continue;
            }
            let ang = rng.next_f32() * core::f32::consts::TAU;
            let spd = if is_crit { 85.0 + rng.next_f32() * 135.0 } else { 55.0 + rng.next_f32() * 95.0 };
            let life = 0.42 + rng.next_f32() * 0.25;
            *sp = ClickSpark {
                active: true,
                x: origin[0],
                y: origin[1],
                vx: cos(ang) * spd,
                vy: sin(ang) * spd,
                life,
                max_life: life,
                size: if is_crit { 5.2 } else { 3.8 },
                color: if is_crit { YELLOW } else { color },
            };
            spawned += 1;
            if spawned >= count {
                break;
            }
        }

        self.spawn_ring(origin, if is_crit { 145.0 } else { 105.0 }, if is_crit { YELLOW } else { color });

        let num = fmt_cubos(gained);
        let mut label = StackStr::<20>::new();
        if is_crit {
            let _ = write!(label, "+{} CRIT!", num.as_str());
        } else {
            let _ = write!(label, "+{}", num.as_str());
        }
        self.spawn_popup(
            origin[0] + (rng.next_f32() - 0.5) * 44.0,
            origin[1] - 32.0 + (rng.next_f32() - 0.5) * 16.0,
            label,
            if is_crit { YELLOW } else { WHITE },
            if is_crit { 1.35 } else { 1.05 },
            rng,
        );
    }

    pub fn spawn_celebration_burst(&mut self, origin: [f32; 2], color: Rgba32, rng: &mut Rng32) {
        let mut spawned = 0;
        for sp in &mut self.sparks {
            if sp.active {
                continue;
            }
            let ang = rng.next_f32() * core::f32::consts::TAU;
            let spd = 75.0 + rng.next_f32() * 145.0;
            let life = 0.55 + rng.next_f32() * 0.30;
            *sp = ClickSpark {
                active: true,
                x: origin[0],
                y: origin[1],
                vx: cos(ang) * spd,
                vy: sin(ang) * spd,
                life,
                max_life: life,
                size: 5.5,
                color,
            };
            spawned += 1;
            if spawned >= 16 {
                break;
            }
        }
        self.spawn_ring(origin, 165.0, color);
    }

    pub fn spawn_passive_mote(&mut self, origin: [f32; 2], color: Rgba32, rng: &mut Rng32) {
        for sp in &mut self.sparks {
            if sp.active {
                continue;
            }
            let ang = rng.next_f32() * core::f32::consts::TAU;
            let dist = 42.0 + rng.next_f32() * 48.0;
            let life = 0.85 + rng.next_f32() * 0.35;
            *sp = ClickSpark {
                active: true,
                x: origin[0] + cos(ang) * dist,
                y: origin[1] + sin(ang) * dist * 0.7 + 16.0,
                vx: -cos(ang) * 14.0,
                vy: -26.0 - rng.next_f32() * 16.0,
                life,
                max_life: life,
                size: 2.6,
                color,
            };
            break;
        }
    }

    fn spawn_ring(&mut self, origin: [f32; 2], max_radius: f32, color: Rgba32) {
        for r in &mut self.rings {
            if !r.active {
                *r = ShockRing {
                    active: true,
                    x: origin[0],
                    y: origin[1],
                    radius: 22.0,
                    max_radius,
                    life: 0.45,
                    max_life: 0.45,
                    color,
                };
                break;
            }
        }
    }

    pub fn spawn_banner_popup(&mut self, origin: [f32; 2], msg: &str, color: Rgba32, rng: &mut Rng32) {
        let mut label = StackStr::<20>::new();
        label.set(msg);
        self.spawn_popup(origin[0], origin[1] - 46.0, label, color, 1.35, rng);
    }

    fn spawn_popup(&mut self, x: f32, y: f32, text: StackStr<20>, color: Rgba32, scale: f32, rng: &mut Rng32) {
        let mut idx = self.popups.iter().position(|p| !p.active);
        if idx.is_none() {
            let mut oldest = 0usize;
            for (i, p) in self.popups.iter().enumerate() {
                if p.life < self.popups[oldest].life {
                    oldest = i;
                }
            }
            idx = Some(oldest);
        }
        if let Some(i) = idx {
            self.popups[i] = FloatingPopup {
                active: true,
                x,
                y,
                vx: (rng.next_f32() - 0.5) * 26.0,
                vy: -48.0 - rng.next_f32() * 18.0,
                life: 0.95,
                max_life: 0.95,
                scale,
                color,
                text,
            };
        }
    }

    pub fn step(&mut self, dt: f32, sh: f32) {
        for s in &mut self.stars {
            s.y -= s.speed * dt;
            if s.y < -4.0 {
                s.y = sh + 4.0;
            }
        }
        for sp in &mut self.sparks {
            if !sp.active {
                continue;
            }
            sp.life -= dt;
            if sp.life <= 0.0 {
                sp.active = false;
                continue;
            }
            sp.x += sp.vx * dt;
            sp.y += sp.vy * dt;
            sp.vx *= 1.0 - 2.8 * dt;
            sp.vy *= 1.0 - 2.8 * dt;
        }
        for r in &mut self.rings {
            if !r.active {
                continue;
            }
            r.life -= dt;
            if r.life <= 0.0 {
                r.active = false;
                continue;
            }
            let frac = ease_out_quad(1.0 - (r.life / r.max_life));
            r.radius = 22.0 + (r.max_radius - 22.0) * frac;
        }
        for p in &mut self.popups {
            if !p.active {
                continue;
            }
            p.life -= dt;
            if p.life <= 0.0 {
                p.active = false;
                continue;
            }
            p.x += p.vx * dt;
            p.y += p.vy * dt;
            p.vy *= 1.0 - 1.5 * dt;
        }
    }

    /// Renders PS2 cosmic void gradient, drifting startup nebula haze, and stars BEHIND 3D geometry.
    pub fn draw_backdrop(&self, t: f32, sw: f32, sh: f32, cube_xy: [f32; 2], theme: CrystalTheme, energy: f32) {
        let top = lerp_color(theme.clear, rgb(2, 4, 14), 0.35);
        let bottom = lerp_color(theme.clear, theme.outer, 0.22);
        draw_gradient_rect(0.0, 0.0, sw, sh, top, bottom);

        // Swirling PS2 boot smoke plumes behind the spinning crystal centerpiece.
        ps2::frame(|app| {
            let zero = rgba(0, 0, 0, 0);
            let mut lobe = 0;
            while lobe < 5 {
                let a = t * (0.28 + 0.07 * (lobe as f32)) + (lobe as f32) * 1.256;
                let dist = 26.0 + 18.0 * sin(t * 0.7 + (lobe as f32));
                let cx = cube_xy[0] + cos(a) * dist;
                let cy = cube_xy[1] + sin(a) * dist * 0.75;
                let rx = 105.0 + 35.0 * sin(t * 0.9 + (lobe as f32) * 0.8);
                let ry = 80.0 + 25.0 * cos(t * 0.8 + (lobe as f32));
                let hue = if (lobe & 1) == 0 { theme.outer } else { theme.core };
                let alpha = (14.0 + energy * 14.0) as u8;
                let center_col = with_alpha(hue, alpha);
                draw_radial_diamond(cx, cy, rx, ry, a * 0.5, center_col, zero, |p0, p1, p2, cols| {
                    app.draw_triangle(p0, p1, p2, cols, BlendMode::Additive);
                });
                lobe += 1;
            }

            // Starfield dust motes.
            for s in &self.stars {
                let twinkle = 0.5 + 0.5 * sin(t * 2.4 + s.phase);
                let alpha = (16.0 + twinkle * 42.0) as u8;
                let col = with_alpha(theme.core, alpha);
                app.draw_circle(s.x, s.y, s.size, 6, col, true, BlendMode::Additive);
            }
        });
    }

    /// Renders additive starbursts, golden orb beacon, shockwaves, and floating `+N` popups IN FRONT of 3D cubes.
    pub fn draw_foreground(
        &self,
        t: f32,
        cube_xy: [f32; 2],
        golden_xy: Option<[f32; 2]>,
        flash: f32,
        theme: CrystalTheme,
    ) {
        ps2::frame(|app| {
            // Pulsing golden beacon directly over the active 3D golden anomaly.
            if let Some(gxy) = golden_xy {
                let pulse = 0.65 + 0.35 * sin(t * 8.0);
                let c_in = with_alpha(YELLOW, (38.0 * pulse) as u8);
                let c_out = rgba(0, 0, 0, 0);
                let len = 34.0 + 16.0 * pulse;
                draw_radial_diamond(gxy[0], gxy[1], len, 7.0, t * 1.4, c_in, c_out, |p0, p1, p2, cols| {
                    app.draw_triangle(p0, p1, p2, cols, BlendMode::Additive);
                });
                draw_radial_diamond(gxy[0], gxy[1], 7.0, len, t * 1.4, c_in, c_out, |p0, p1, p2, cols| {
                    app.draw_triangle(p0, p1, p2, cols, BlendMode::Additive);
                });
                app.draw_circle(
                    gxy[0],
                    gxy[1],
                    18.0 + 10.0 * pulse,
                    20,
                    with_alpha(YELLOW, (56.0 * pulse) as u8),
                    false,
                    BlendMode::Additive,
                );
            }

            // Subtle additive optical flare cross pulsing at crystal center on impact.
            if flash > 0.02 {
                let flare_len = 52.0 + 78.0 * flash;
                let thick = 4.0 + 5.0 * flash;
                let c_in = with_alpha(WHITE, (flash * 52.0) as u8);
                let c_out = rgba(0, 0, 0, 0);
                draw_radial_diamond(cube_xy[0], cube_xy[1], flare_len, thick, t * 0.6, c_in, c_out, |p0, p1, p2, cols| {
                    app.draw_triangle(p0, p1, p2, cols, BlendMode::Additive);
                });
                draw_radial_diamond(
                    cube_xy[0],
                    cube_xy[1],
                    thick,
                    flare_len * 0.85,
                    t * 0.6,
                    c_in,
                    c_out,
                    |p0, p1, p2, cols| app.draw_triangle(p0, p1, p2, cols, BlendMode::Additive),
                );
            }

            for r in &self.rings {
                if !r.active {
                    continue;
                }
                let fade = (r.life / r.max_life).clamp(0.0, 1.0);
                let col = with_alpha(r.color, (fade * 74.0) as u8);
                app.draw_circle(r.x, r.y, r.radius, 28, col, false, BlendMode::Additive);
            }

            for sp in &self.sparks {
                if !sp.active {
                    continue;
                }
                let fade = (sp.life / sp.max_life).clamp(0.0, 1.0);
                let sz = sp.size * (0.4 + 0.6 * fade);
                let col = with_alpha(lerp_color(theme.core, sp.color, 0.7), (fade * 96.0) as u8);
                let corners = [
                    [sp.x, sp.y - sz],
                    [sp.x + sz, sp.y],
                    [sp.x, sp.y + sz],
                    [sp.x - sz, sp.y],
                ];
                app.draw_quad(corners, [col; 4], BlendMode::Additive);
            }
        });

        for p in &self.popups {
            if !p.active {
                continue;
            }
            let fade = (p.life / p.max_life).clamp(0.0, 1.0);
            let col = with_alpha(p.color, (fade * 128.0) as u8);
            text_center!(p.x, p.y, p.scale, col, "{}", p.text.as_str());
        }
    }

    /// Smooth PS2 boot-style fade-in overlay.
    pub fn draw_boot_fade(&self, boot_fade: f32, sw: f32, sh: f32) {
        if boot_fade <= 0.005 {
            return;
        }
        let a = (boot_fade.clamp(0.0, 1.0) * 128.0) as u8;
        draw_rect(0.0, 0.0, sw, sh, rgba(2, 4, 14, a));
    }
}

fn draw_radial_diamond(
    cx: f32,
    cy: f32,
    rx: f32,
    ry: f32,
    rot: f32,
    center: Rgba32,
    edge: Rgba32,
    mut emit_tri: impl FnMut([f32; 2], [f32; 2], [f32; 2], [Rgba32; 3]),
) {
    let cr = cos(rot);
    let sr = sin(rot);
    let pt = |lx: f32, ly: f32| -> [f32; 2] { [cx + lx * cr - ly * sr, cy + lx * sr + ly * cr] };
    let c = [cx, cy];
    let n = pt(0.0, -ry);
    let e = pt(rx, 0.0);
    let s = pt(0.0, ry);
    let w = pt(-rx, 0.0);
    let cols = [center, edge, edge];
    emit_tri(c, n, e, cols);
    emit_tri(c, e, s, cols);
    emit_tri(c, s, w, cols);
    emit_tri(c, w, n, cols);
}