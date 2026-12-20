//! 3D lighting, hardware GS fog, grounded shadows, and transparency sorting helpers.

use ps2_engine::light::DirectionalLight;
use ps2_engine::lights_ext::{LightSlot, LightSystem, LightType};
use ps2_engine::material::{FogConfig, ShadowMode, ShadowPlaneConfig};
use ps2_formats::Rgba32;
use ps2_vu::math::Vec4;

use crate::rt;

#[inline]
pub fn set_auto_sort_transparency(enabled: bool) {
    rt::with_app(|app| app.world.auto_sort_transparency = enabled);
}

#[inline]
pub fn set_fog(color: Rgba32, start: f32, end: f32) {
    set_fog_config(FogConfig::new(color, start, end));
}

#[inline]
pub fn set_fog_config(fog: FogConfig) {
    rt::with_app(|app| app.world.fog = fog);
}

#[inline]
pub fn disable_fog() {
    rt::with_app(|app| app.world.fog = FogConfig::DISABLED);
}

#[inline]
pub fn set_shadow_plane(ground_y: f32, opacity: f32, mode: ShadowMode) {
    rt::with_app(|app| {
        app.world.shadow_plane = ShadowPlaneConfig {
            enabled: true,
            ground_y,
            opacity: opacity.clamp(0.0, 1.0),
            mode,
            ..app.world.shadow_plane
        };
    });
}

#[inline]
pub fn set_shadows(config: ShadowPlaneConfig) {
    rt::with_app(|app| app.world.shadow_plane = config);
}

#[inline]
pub fn set_shadow_light_dir(dir: impl Into<[f32; 3]>) {
    let d = dir.into();
    rt::with_app(|app| app.world.shadow_plane.light_dir = d);
}

#[inline]
pub fn disable_shadows() {
    rt::with_app(|app| app.world.shadow_plane = ShadowPlaneConfig::DISABLED);
}

#[inline]
pub fn set_ambient_light(r: f32, g: f32, b: f32) {
    rt::with_app(|app| {
        let amb = [r.clamp(0.0, 1.0), g.clamp(0.0, 1.0), b.clamp(0.0, 1.0)];
        app.world.lights.ambient_rgb = amb;
        app.world.light_system.ambient = amb;
    });
}

#[inline]
pub fn set_directional_light(slot: usize, dir: impl Into<[f32; 3]>, color: Rgba32, intensity: f32) {
    let dir = dir.into();
    rt::with_app(|app| {
        let inten = intensity.max(0.0);
        let d = Vec4::dir(dir[0], dir[1], dir[2]).normalize3();
        app.world
            .lights
            .set_light(slot, DirectionalLight::new(d, color, inten));
        app.world
            .light_system
            .set_light(slot, LightSlot::directional([d.x, d.y, d.z], color, inten));
    });
}

/// Configures a 3D point light in `slot` (`0..4`) and activates the 4-light `LightSystem` pass in `draw_scene()`.
#[inline]
pub fn set_point_light(
    slot: usize,
    pos: impl Into<[f32; 3]>,
    color: Rgba32,
    intensity: f32,
    range: f32,
) {
    let pos = pos.into();
    let inten = intensity.max(0.0);
    let light = LightSlot::point(pos, color, inten, range)
        .with_specular_rgb([0.25 * inten, 0.25 * inten, 0.25 * inten], 18.0);
    set_light_slot(slot, light);
}

/// Installs a configured [`LightSlot`] (directional or point, with optional specular) into `slot` (`0..4`).
#[inline]
pub fn set_light_slot(slot: usize, light: LightSlot) {
    rt::with_app(|app| {
        app.world.use_light_system = true;
        app.world.light_system.set_light(slot, light);
        if matches!(light.kind, LightType::Directional) && !light.enabled {
            app.world.lights.set_light(slot, DirectionalLight::DISABLED);
        }
    });
}

/// Replaces the entire 4-light [`LightSystem`] in a single runtime lock and activates it for `draw_scene()`.
#[inline]
pub fn set_light_system(system: LightSystem) {
    rt::with_app(|app| {
        app.world.light_system = system;
        app.world.lights.ambient_rgb = system.ambient;
        app.world.use_light_system = true;
    });
}

#[inline]
pub fn disable_light(slot: usize) {
    rt::with_app(|app| {
        app.world.lights.set_light(slot, DirectionalLight::DISABLED);
        app.world.light_system.set_light(slot, LightSlot::DISABLED);
    });
}
