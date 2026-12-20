//! Zero-allocation 3D wireframe debug renderer (`Debug::draw_line_3d`, `draw_box_3d`, `draw_colliders`).

use ps2_formats::{PixelStorageMode, Rgba32};
use ps2_hal::gif::GifPacket;
use ps2_hal::gs_regs::{
    coord_to_gs_fixed4, encode_xyz2, GsPrimConfig, GsPrimType, GsReg, GsTestConfig,
};
use ps2_vu::math::Vec4;

use crate::camera::Camera;
use crate::ecs::World;
use crate::physics::Collider;
use crate::ui::UiContext;
use crate::world_renderer::max_z_for_psm;

#[derive(Clone, Copy, Debug)]
pub struct DebugLine3d {
    pub a: [f32; 3],
    pub b: [f32; 3],
    pub color: Rgba32,
}

impl DebugLine3d {
    const EMPTY: Self = Self {
        a: [0.0; 3],
        b: [0.0; 3],
        color: Rgba32::WHITE,
    };
}

/// Fixed-capacity per-frame 3D debug line queue (`#![no_std]`, zero heap).
pub struct Debug3dQueue<const MAX: usize = 256> {
    lines: [DebugLine3d; MAX],
    len: usize,
    pub show_colliders: bool,
}

impl<const MAX: usize> Debug3dQueue<MAX> {
    pub const fn new() -> Self {
        Self {
            lines: [DebugLine3d::EMPTY; MAX],
            len: 0,
            show_colliders: false,
        }
    }

    /// Safe in-place initialization directly into a `MaybeUninit<Self>` slot (keeps ~7 KB off EE stack).
    pub fn init_in_place_slot(dst: &mut core::mem::MaybeUninit<Self>) -> &mut Self {
        // Safety: `init_in_place` writes every field of `Debug3dQueue<MAX>`.
        unsafe {
            Self::init_in_place(dst.as_mut_ptr());
            dst.assume_init_mut()
        }
    }

    /// Initializes `Debug3dQueue<MAX>` directly in-place at `dst` without a stack temporary.
    ///
    /// # Safety
    /// `dst` must be valid, properly aligned, and writable for `size_of::<Self>()` bytes.
    pub unsafe fn init_in_place(dst: *mut Self) {
        let mut i = 0;
        while i < MAX {
            unsafe { core::ptr::addr_of_mut!((*dst).lines[i]).write(DebugLine3d::EMPTY) };
            i += 1;
        }
        unsafe {
            core::ptr::addr_of_mut!((*dst).len).write(0);
            core::ptr::addr_of_mut!((*dst).show_colliders).write(false);
        }
    }

    #[inline]
    pub fn clear(&mut self) {
        self.len = 0;
    }

    #[inline]
    pub const fn len(&self) -> usize {
        self.len
    }

    #[inline]
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    #[inline]
    pub fn push_line(&mut self, a: [f32; 3], b: [f32; 3], color: Rgba32) {
        if self.len < MAX {
            self.lines[self.len] = DebugLine3d { a, b, color };
            self.len += 1;
        }
    }

    /// Queues the 12 wireframe edges of an axis-aligned 3D box `[min..max]`.
    pub fn push_box(&mut self, min: [f32; 3], max: [f32; 3], color: Rgba32) {
        let c = [
            [min[0], min[1], min[2]],
            [max[0], min[1], min[2]],
            [max[0], min[1], max[2]],
            [min[0], min[1], max[2]],
            [min[0], max[1], min[2]],
            [max[0], max[1], min[2]],
            [max[0], max[1], max[2]],
            [min[0], max[1], max[2]],
        ];
        const EDGES: [(usize, usize); 12] = [
            (0, 1),
            (1, 2),
            (2, 3),
            (3, 0),
            (4, 5),
            (5, 6),
            (6, 7),
            (7, 4),
            (0, 4),
            (1, 5),
            (2, 6),
            (3, 7),
        ];
        for (i, j) in EDGES {
            self.push_line(c[i], c[j], color);
        }
    }

    /// Appends wireframes for every active [`Collider`] in `world` (`Solid`=green, `Trigger`=yellow).
    pub fn push_world_colliders<const W: usize>(&mut self, world: &World<W>) {
        world.for_each_collider(|_, pos, col| {
            let color = match col {
                Collider::Solid { .. } => Rgba32::new(64, 240, 128, 0x80),
                Collider::Trigger { .. } => Rgba32::new(255, 224, 72, 0x80),
                Collider::None => return,
            };
            if let Some(aabb) = col.world_aabb(pos) {
                self.push_box(aabb.min, aabb.max, color);
            }
        });
    }

    /// Emits all queued 3D debug lines into `pkt` using GS `Line` primitives with near-plane clipping.
    #[allow(clippy::too_many_arguments)]
    pub fn emit_3d<const N: usize>(
        &self,
        pkt: &mut GifPacket<N>,
        cam: &Camera,
        ui: &UiContext,
        screen_w: f32,
        screen_h: f32,
        zb_psm: PixelStorageMode,
        mut flush_if_needed: impl FnMut(&mut GifPacket<N>),
    ) {
        if self.len == 0 {
            return;
        }
        let vp = cam.view_projection();
        let z_max = max_z_for_psm(zb_psm);
        let setup = |p: &mut GifPacket<N>| {
            let z_gequal = GsTestConfig {
                depth_test_enable: true,
                depth_test_method: 2,
                ..GsTestConfig::DEPTH_ALWAYS
            };
            let _ = p.push_ad(GsReg::Test1, z_gequal.encode());
            let _ = p.push_ad(GsReg::Prim, GsPrimConfig::flat(GsPrimType::Line).encode());
        };
        if pkt.remaining() < 8 {
            flush_if_needed(pkt);
        }
        setup(pkt);

        let z_bias = match zb_psm {
            PixelStorageMode::Psmz16s => 32u32,
            _ => 8_192u32,
        };
        for line in &self.lines[..self.len] {
            let raw_a = vp.mul_vec4(Vec4::point(line.a[0], line.a[1], line.a[2]));
            let raw_b = vp.mul_vec4(Vec4::point(line.b[0], line.b[1], line.b[2]));
            let Some((ca, cb)) = clip_line_homogeneous(raw_a, raw_b) else {
                continue;
            };
            if pkt.remaining() < 8 {
                flush_if_needed(pkt);
                setup(pkt);
            }
            emit_line_vert(pkt, ca, line.color, screen_w, screen_h, z_max, z_bias, ui);
            emit_line_vert(pkt, cb, line.color, screen_w, screen_h, z_max, z_bias, ui);
        }
    }
}

impl<const MAX: usize> Default for Debug3dQueue<MAX> {
    fn default() -> Self {
        Self::new()
    }
}

/// Homogeneous 3D Liang-Barsky line clipper against near (`w >= 0.05`), depth (`-w..=w`),
/// and GS guard-band (`|x|, |y| <= 1.75*w`) so GS never drops or bends oversized lines.
pub fn clip_line_homogeneous(a: Vec4, b: Vec4) -> Option<(Vec4, Vec4)> {
    const NEAR_W: f32 = 0.05;
    const GB: f32 = 1.75;
    let planes: [(f32, f32); 7] = [
        (a.w - NEAR_W, b.w - NEAR_W),
        (GB * a.w + a.x, GB * b.w + b.x),
        (GB * a.w - a.x, GB * b.w - b.x),
        (GB * a.w + a.y, GB * b.w + b.y),
        (GB * a.w - a.y, GB * b.w - b.y),
        (a.w + a.z, b.w + b.z),
        (a.w - a.z, b.w - b.z),
    ];
    let mut t0 = 0.0f32;
    let mut t1 = 1.0f32;
    for &(da, db) in &planes {
        if da < 0.0 && db < 0.0 {
            return None;
        }
        let denom = da - db;
        if da < 0.0 {
            if denom.abs() <= 1e-12 {
                return None;
            }
            let t = da / denom;
            if t > t0 {
                t0 = t;
            }
        } else if db < 0.0 {
            if denom.abs() <= 1e-12 {
                return None;
            }
            let t = da / denom;
            if t < t1 {
                t1 = t;
            }
        }
        if t0 > t1 {
            return None;
        }
    }
    Some((lerp_vec4(a, b, t0), lerp_vec4(a, b, t1)))
}

#[inline]
fn lerp_vec4(a: Vec4, b: Vec4, t: f32) -> Vec4 {
    Vec4::new(
        a.x + (b.x - a.x) * t,
        a.y + (b.y - a.y) * t,
        a.z + (b.z - a.z) * t,
        a.w + (b.w - a.w) * t,
    )
}

#[allow(clippy::too_many_arguments)]
#[inline]
fn emit_line_vert<const N: usize>(
    pkt: &mut GifPacket<N>,
    clip: Vec4,
    color: Rgba32,
    screen_w: f32,
    screen_h: f32,
    z_max: f32,
    z_bias: u32,
    ui: &UiContext,
) {
    let q = 1.0 / clip.w.max(1e-5);
    let sx = (clip.x * q * 0.5 + 0.5) * screen_w;
    let sy = (0.5 - clip.y * q * 0.5) * screen_h;
    let z_norm = (1.0 - (clip.z * q * 0.5 + 0.5)).clamp(0.0, 1.0);
    let sz = ((z_norm * z_max) as u32).saturating_add(z_bias).min(z_max as u32);
    let _ = pkt.push_ad(GsReg::Rgbaq, color.to_gs_rgbaq(1.0));
    let _ = pkt.push_ad(
        GsReg::Xyz2,
        encode_xyz2(
            coord_to_gs_fixed4(sx, ui.origin_x),
            coord_to_gs_fixed4(sy, ui.origin_y),
            sz,
        ),
    );
}
