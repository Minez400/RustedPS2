//! Single-import prelude (`use ps2::prelude::*;`).

pub use crate::api::{
    camera_pos, camera_target, clear_world, compact_vram, cos, cpu_usage, current_layer, despawn,
    disable_fog, disable_light, disable_shadows, draw_billboard_3d, draw_gradient_rect, draw_image,
    draw_line, draw_model, draw_nine_slice, draw_panel, draw_progress_bar, draw_rect,
    draw_rect_outline, draw_scene, draw_sprite_ex, dropped_layer_cmds, dt, elapsed_secs,
    enable_layers, entities_collide_layers, entities_collide_layers_mutual, entities_overlap,
    entity_at, entity_count, entity_layer, fps, fps_snapshot, frame_time_ms, free_ram_bytes,
    free_ram_kb, free_ram_mb, free_spu2_kb, free_vram_bytes, free_vram_kb, get_pos, get_rot,
    get_scale_xyz, is_alive, is_layer_visible, layers_enabled, lerp_color, load_font, load_image,
    load_model, load_scene, load_sound, measure_text, memory_stats, move_by, next_frame, on_layer,
    pad, play_sound, play_sound_ex, project_to_screen, resolution, resolution_name, rgb, rgba,
    rgba8, rotate, screen_center, screen_rect, screen_size, screen_size_f32, set_16bit_color,
    set_ambient_light, set_auto_sort_transparency,
    set_camera, set_camera_fov, set_camera_orbit, set_cast_shadow, set_clear_color,
    set_collision_mask, set_directional_light, set_entity_layer, set_flicker_filter, set_fog,
    set_fog_config, set_layer, set_layer_visible, set_light_slot, set_light_system, set_material,
    set_point_light, set_pos, set_resolution, set_rot, set_scale, set_scale_xyz,
    set_shadow_light_dir, set_shadow_plane, set_shadows, set_tex_function, set_text_filter,
    set_tint, set_visible, show_debug, sin, spawn_box, spawn_colored_cube, spawn_cube,
    spawn_cylinder, spawn_plane, spawn_primitive, spawn_sphere, tint_hex, tint_rgb,
    total_ram_bytes, total_ram_kb, total_ram_mb, try_compact_vram, try_create_rgb5551_texture,
    try_create_rgba_texture, try_load_font, try_load_font_pinned, try_load_image, try_load_model,
    try_load_sound, try_set_resolution, try_spawn_box, try_spawn_cube, try_spawn_cylinder,
    try_spawn_plane, try_spawn_primitive, try_spawn_sphere, try_update_rgb5551_texture,
    try_update_rgba_texture, update_menu, Btn, Entity, EntityEdit, EntityExt, PadHandle, Res,
    BLACK, BLUE, CYAN, GRAY, GREEN, MAGENTA, ORANGE, RED, TRANSPARENT, WHITE, YELLOW,
};
pub use crate::{
    debug_line, text, text_center, text_center_shadow, text_outline, text_right,
    text_right_scaled, text_right_shadow, text_scaled, text_shadow, text_styled, StaticCell,
    StaticSlot,
};
pub use crate::config::{parse_ini_lines, IniConfig, IniEntry};
pub use crate::debug::Debug;
pub use crate::draw::{Color, Draw, DrawBatch, Sprite, SpriteAnim, SpriteSheet, UvRect};
pub use crate::math::{
    abs, analog_curve, atan2, damp, exp_neg, lerp, lerp_angle, rsqrt, sqrt, tan, Frustum, Mat4,
    Quat, Vec2, Vec3, Vec4,
};
pub use crate::mc::{
    load_slot, probe_mc_status, save_slot, SaveBackend, SaveError, SaveSlot, SaveSlotStatus,
};
pub use crate::physics::{
    collider_of, move_and_slide, raycast_world, raycast_world_ignoring, set_collider, Collider,
    RayHit, SlideResult,
};
pub use crate::render3d::{FollowCamera, Render3d};
pub use crate::screen::{BlendMode, RenderTarget, Screen, TexFilter, TexFunction};
pub use crate::sound::{Music, MusicError, Synth, SynthPreset};
pub use crate::ui::{
    clip_utf8_prefix, clip_utf8_suffix, draw_scrollbar, RepeatNav, UiEvent, UiItem, UiItemKind,
    UiMenu, UiTheme,
};
pub use ps2_engine::fmt_stack::{fmt_time_mmss, fmt_time_tenths, StackStr, StackWriter};
pub use ps2_engine::lights_ext::{LightSlot, LightSystem, LightType};
pub use ps2_engine::material::{FogConfig, Material, ShadowMode, ShadowPlaneConfig};
pub use ps2_engine::primitives3d::PrimitiveKind;
pub use ps2_engine::ui::Rect;
pub use ps2_engine::utils2d::{ease_out_quad, smoothstep, Rng32};
pub use ps2_engine::app::{AppConfig, EngineError, GameApp, Ps2App, ResolutionReport};
pub use ps2_engine::audio::SoundHandle;
pub use ps2_engine::custom_font::{FontHandle, TextAlign, TextStyle};
pub use ps2_engine::ecs::{EntityId, SceneError};
pub use ps2_engine::layers::Layer;
pub use ps2_engine::mesh_loader::MeshHandle;
pub use ps2_engine::sprite::SpriteParams;
pub use ps2_engine::telemetry::MemoryStats;
pub use ps2_engine::texture::TextureHandle;
pub use ps2_engine::ui::{MenuAction, MenuState};
pub use ps2_formats::Rgba32;
pub use ps2_hal::gs_priv::{FramebufferDepth, Resolution};
pub use ps2_hal::timer::FpsSnapshot;
pub use ps2_io::pad::PadButtons;
pub use ps2_macros::{
    embed_audio_irx, embed_core_irx, embed_hdd_irx, embed_native_net_irx, embed_net_irx,
    embed_usb_irx, main,
};