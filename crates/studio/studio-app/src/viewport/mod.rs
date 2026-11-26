//! Interactive 3D PS2-Fidelity Viewport using `ps2-engine`/`ps2-vu` math, Gouraud shading,
//! 16-bit GS RGB555 preview, `[W]/[E]/[R]` transform gizmos, and live telemetry safe-frame guide.

pub mod gizmo;

use eframe::egui::{self, Color32, Mesh, Pos2, Rect, Sense, Shape, Stroke, Vec2};
use ps2_engine::camera::Camera;
use ps2_engine::light::{DirectionalLight, LightRig};
use ps2_formats::Rgba32;
use ps2_vu::math::{Mat4, Vec4};
use studio_core::project::{EditorEntity, StudioProject};
use studio_core::vram_model::simulate_vram_budget;

use self::gizmo::{handle_and_draw_gizmo, project_pt, GizmoAxis, GizmoContext, TransformTool};

const CUBE_VERTS: [[f32; 3]; 8] = [
    [-1.0, -1.0, 1.0],
    [1.0, -1.0, 1.0],
    [1.0, 1.0, 1.0],
    [-1.0, 1.0, 1.0],
    [-1.0, -1.0, -1.0],
    [1.0, -1.0, -1.0],
    [1.0, 1.0, -1.0],
    [-1.0, 1.0, -1.0],
];

const CUBE_QUADS: [([usize; 4], [f32; 3]); 6] = [
    ([0, 1, 2, 3], [0.0, 0.0, 1.0]),
    ([5, 4, 7, 6], [0.0, 0.0, -1.0]),
    ([1, 5, 6, 2], [1.0, 0.0, 0.0]),
    ([4, 0, 3, 7], [-1.0, 0.0, 0.0]),
    ([3, 2, 6, 7], [0.0, 1.0, 0.0]),
    ([4, 5, 1, 0], [0.0, -1.0, 0.0]),
];

pub struct ViewportState {
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
    pub target: [f32; 3],
    pub ps2_16bit_mode: bool,
    pub wireframe: bool,
    pub show_grid: bool,
    pub show_ntsc_safe_frame: bool,
    pub animate_preview: bool,
    pub anim_time: f32,
    pub tool: TransformTool,
    pub active_gizmo_axis: Option<GizmoAxis>,
}

impl Default for ViewportState {
    fn default() -> Self {
        Self {
            yaw: 0.45,
            pitch: 0.30,
            distance: 7.5,
            target: [0.0, 0.0, 0.0],
            ps2_16bit_mode: true,
            wireframe: false,
            show_grid: true,
            show_ntsc_safe_frame: true,
            animate_preview: true,
            anim_time: 0.0,
            tool: TransformTool::Move,
            active_gizmo_axis: None,
        }
    }
}

fn quantize_ps2_16bit(c: Rgba32, enabled: bool) -> Color32 {
    if enabled {
        Color32::from_rgb(c.r & 0xF8, c.g & 0xF8, c.b & 0xF8)
    } else {
        Color32::from_rgb(c.r, c.g, c.b)
    }
}

fn entity_model_matrix(ent: &EditorEntity, extra_spin_y: f32) -> Mat4 {
    let s = ent.scale;
    let scale = Mat4 {
        cols: [
            Vec4::new(s, 0.0, 0.0, 0.0),
            Vec4::new(0.0, s, 0.0, 0.0),
            Vec4::new(0.0, 0.0, s, 0.0),
            Vec4::new(0.0, 0.0, 0.0, 1.0),
        ],
    };
    let rot = Mat4::rotation_y(ent.rotation_deg[1].to_radians() + extra_spin_y)
        .mul_mat4(&Mat4::rotation_x(ent.rotation_deg[0].to_radians()))
        .mul_mat4(&Mat4::rotation_z(ent.rotation_deg[2].to_radians()));
    Mat4::translation(ent.position[0], ent.position[1], ent.position[2])
        .mul_mat4(&rot)
        .mul_mat4(&scale)
}

pub fn compute_entity_pick_radius_px(scale: f32) -> f32 {
    (48.0 * scale).clamp(24.0, 96.0)
}

pub fn effective_animate_step(
    animate_preview: bool,
    active_axis: Option<GizmoAxis>,
    stable_dt: f32,
) -> f32 {
    if animate_preview && active_axis.is_none() {
        stable_dt.min(0.05)
    } else {
        0.0
    }
}

pub fn pick_entity_at_cursor(
    candidates: &[(usize, Pos2, f32)],
    click_pos: Pos2,
) -> Option<usize> {
    let mut best: Option<(usize, f32)> = None;
    for &(idx, center, radius) in candidates {
        let d = center.distance(click_pos);
        if d < radius && best.is_none_or(|(_, bd)| d < bd) {
            best = Some((idx, d));
        }
    }
    best.map(|(idx, _)| idx)
}

/// Projects world `+X`, `+Y`, `+Z` unit axes into normalized viewport screen 2D `(dx, dy)` vectors
/// for the Pyrite64-style top-right camera orientation gizmo.
pub fn compute_axis_indicator_endpoints(yaw: f32, pitch: f32) -> [(f32, f32); 3] {
    let cam_dir = Vec4::new(
        pitch.cos() * yaw.sin(),
        pitch.sin(),
        pitch.cos() * yaw.cos(),
        0.0,
    );
    let forward = Vec4::new(-cam_dir.x, -cam_dir.y, -cam_dir.z, 0.0).normalize3();
    let world_up = Vec4::dir(0.0, 1.0, 0.0);
    let right = forward.cross3(world_up).normalize3();
    let up = right.cross3(forward).normalize3();

    let project_axis = |ax: Vec4| (ax.dot3(right), -ax.dot3(up));
    [
        project_axis(Vec4::dir(1.0, 0.0, 0.0)),
        project_axis(Vec4::dir(0.0, 1.0, 0.0)),
        project_axis(Vec4::dir(0.0, 0.0, 1.0)),
    ]
}

fn draw_orientation_axis_gizmo(
    ui: &egui::Ui,
    painter: &egui::Painter,
    rect: Rect,
    state: &mut ViewportState,
) -> bool {
    let center = rect.right_top() + Vec2::new(-44.0, 44.0);
    let radius = 24.0;
    let endpoints = compute_axis_indicator_endpoints(state.yaw, state.pitch);
    let specs = [
        ("X", Color32::from_rgb(235, 86, 86), 1.570_796_4_f32, 0.0_f32),
        ("Y", Color32::from_rgb(92, 218, 118), 0.0_f32, 1.32_f32),
        ("Z", Color32::from_rgb(86, 158, 245), 0.0_f32, 0.0_f32),
    ];

    painter.circle_filled(
        center,
        34.0,
        Color32::from_rgba_unmultiplied(24, 27, 34, 175),
    );

    let mut snapped = false;
    for (i, ((dx, dy), (label, col, snap_yaw, snap_pitch))) in
        endpoints.iter().zip(specs.iter()).enumerate()
    {
        let tip = center + Vec2::new(dx * radius, dy * radius);
        painter.line_segment([center, tip], Stroke::new(2.0_f32, *col));
        painter.circle_filled(tip, 8.5, *col);
        painter.text(
            tip,
            egui::Align2::CENTER_CENTER,
            *label,
            egui::FontId::proportional(10.0),
            Color32::BLACK,
        );

        let hit_rect = Rect::from_center_size(tip, Vec2::splat(18.0));
        let resp = ui.interact(hit_rect, ui.id().with(("axis_gizmo", i)), Sense::click());
        if resp.clicked() {
            state.yaw = *snap_yaw;
            state.pitch = *snap_pitch;
            snapped = true;
        }
    }
    snapped
}

pub fn show_viewport(
    ui: &mut egui::Ui,
    state: &mut ViewportState,
    project: &mut StudioProject,
    selected_entity: &mut Option<usize>,
    clear_asset_preview: &mut bool,
) {
    if !ui.ctx().wants_keyboard_input() {
        ui.ctx().input(|i| {
            if i.key_pressed(egui::Key::W) {
                state.tool = TransformTool::Move;
            } else if i.key_pressed(egui::Key::E) {
                state.tool = TransformTool::Rotate;
            } else if i.key_pressed(egui::Key::R) {
                state.tool = TransformTool::Scale;
            }
        });
    }

    ui.horizontal_wrapped(|ui| {
        for tool in [TransformTool::Move, TransformTool::Rotate, TransformTool::Scale] {
            if ui.selectable_label(state.tool == tool, tool.label()).clicked() {
                state.tool = tool;
            }
        }
        ui.separator();
        ui.toggle_value(&mut state.ps2_16bit_mode, "PS2 16-bit");
        ui.toggle_value(&mut state.wireframe, "Wireframe");
        ui.toggle_value(&mut state.show_grid, "Grid");
        ui.toggle_value(&mut state.show_ntsc_safe_frame, "Safe Frame");
        ui.toggle_value(&mut state.animate_preview, "Animate");
        if ui.button("Reset Cam").clicked() {
            state.yaw = 0.45;
            state.pitch = 0.30;
            state.distance = 7.5;
            state.target = [0.0; 3];
        }
        ui.separator();
        ui.label("Layers:");
        for bit in 0u8..8 {
            let mut vis = project.is_layer_visible(bit);
            if ui
                .toggle_value(&mut vis, format!("L{bit}"))
                .on_hover_text(&project.settings.collision_layers[bit as usize])
                .changed()
            {
                project.set_layer_visible(bit, vis);
            }
        }
        if project.layer_visibility_mask != 0xFF && ui.small_button("All").clicked() {
            project.layer_visibility_mask = 0xFF;
        }
    });

    let anim_step = effective_animate_step(
        state.animate_preview,
        state.active_gizmo_axis,
        ui.input(|i| i.stable_dt),
    );
    if anim_step > 0.0 {
        state.anim_time += anim_step;
        ui.ctx().request_repaint();
    }

    let avail = ui.available_size().max(Vec2::new(200.0, 200.0));
    let (rect, response) = ui.allocate_exact_size(avail, Sense::click_and_drag());

    let cam_pos = Vec4::point(
        state.target[0] + state.distance * state.pitch.cos() * state.yaw.sin(),
        state.target[1] + state.distance * state.pitch.sin(),
        state.target[2] + state.distance * state.pitch.cos() * state.yaw.cos(),
    );
    let cam = Camera::new(
        cam_pos,
        Vec4::point(state.target[0], state.target[1], state.target[2]),
        (rect.width() / rect.height().max(1.0)).max(0.2),
    );
    let vp = cam.view_projection();

    let bg = project.scene.clear_color;
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 4.0, Color32::from_rgb(bg[0], bg[1], bg[2]));

    if state.show_grid {
        draw_floor_grid(&painter, &vp, rect);
    }

    let mut light_rig = LightRig {
        ambient_rgb: project.scene.ambient_rgb,
        lights: [DirectionalLight::DISABLED; 3],
    };
    for (slot, l) in project.scene.lights.iter().filter(|l| l.enabled).take(3).enumerate() {
        light_rig.set_light(
            slot,
            DirectionalLight::new(
                Vec4::dir(l.direction[0], l.direction[1], l.direction[2]),
                Rgba32::new(l.color[0], l.color[1], l.color[2], 0x80),
                l.intensity,
            ),
        );
    }

    struct DrawQuad {
        depth: f32,
        pts: [Pos2; 4],
        color: Color32,
        selected: bool,
    }
    let mut quads = Vec::new();
    let mut screen_centers: Vec<(usize, Pos2, f32)> = Vec::new();

    for (idx, ent) in project.scene.entities.iter().enumerate() {
        if !project.is_entity_viewport_visible(ent) {
            continue;
        }
        let spin = if state.animate_preview && state.active_gizmo_axis.is_none() {
            state.anim_time * (0.4 + 0.15 * (idx as f32))
        } else {
            0.0
        };
        let model = entity_model_matrix(ent, spin);
        let mvp = vp.mul_mat4(&model);

        if let Some((center_px, _)) =
            project_pt(&vp, Vec4::point(ent.position[0], ent.position[1], ent.position[2]), rect)
        {
            screen_centers.push((idx, center_px, compute_entity_pick_radius_px(ent.scale)));
        }

        let is_sel = *selected_entity == Some(idx);
        let base_tint = Rgba32::new(ent.tint[0], ent.tint[1], ent.tint[2], 0x80);

        for (indices, normal) in CUBE_QUADS {
            let mut pts = [Pos2::ZERO; 4];
            let mut sum_z = 0.0f32;
            let mut valid = true;
            for (k, &vi) in indices.iter().enumerate() {
                let v = CUBE_VERTS[vi];
                if let Some((p, z)) = project_pt(&mvp, Vec4::point(v[0], v[1], v[2]), rect) {
                    pts[k] = p;
                    sum_z += z;
                } else {
                    valid = false;
                    break;
                }
            }
            if !valid {
                continue;
            }
            let cross = (pts[1].x - pts[0].x) * (pts[2].y - pts[0].y)
                - (pts[1].y - pts[0].y) * (pts[2].x - pts[0].x);
            if cross > 0.0 {
                continue;
            }
            let world_n = model
                .mul_vec4(Vec4::dir(normal[0], normal[1], normal[2]))
                .normalize3();
            let lit = light_rig.shade_gouraud(world_n, base_tint);
            quads.push(DrawQuad {
                depth: sum_z * 0.25,
                pts,
                color: quantize_ps2_16bit(lit, state.ps2_16bit_mode),
                selected: is_sel,
            });
        }
    }

    quads.sort_by(|a, b| b.depth.total_cmp(&a.depth));
    for q in &quads {
        if !state.wireframe {
            let mut mesh = Mesh::default();
            for p in q.pts {
                mesh.colored_vertex(p, q.color);
            }
            mesh.add_triangle(0, 1, 2);
            mesh.add_triangle(0, 2, 3);
            painter.add(Shape::mesh(mesh));
        }
        let edge_color = if q.selected {
            Color32::from_rgb(90, 215, 255)
        } else if state.wireframe {
            Color32::from_rgb(130, 195, 255)
        } else {
            Color32::from_rgba_unmultiplied(15, 25, 40, 110)
        };
        let stroke = Stroke::new(if q.selected { 1.8_f32 } else { 1.0_f32 }, edge_color);
        for i in 0..4 {
            painter.line_segment([q.pts[i], q.pts[(i + 1) % 4]], stroke);
        }
    }

    let gizmo_consumed_drag = if let Some(sel_idx) = *selected_entity {
        if project
            .scene
            .entities
            .get(sel_idx)
            .is_some_and(|e| project.is_entity_viewport_visible(e))
        {
            handle_and_draw_gizmo(
                &painter,
                GizmoContext {
                    vp: &vp,
                    rect,
                    response: &response,
                    selected_idx: sel_idx,
                },
                project,
                state.tool,
                &mut state.active_gizmo_axis,
            )
        } else {
            false
        }
    } else {
        false
    };
    if response.drag_stopped() {
        state.active_gizmo_axis = None;
    }

    if !gizmo_consumed_drag && response.dragged_by(egui::PointerButton::Primary) {
        let d = response.drag_delta();
        state.yaw -= d.x * 0.008;
        state.pitch = (state.pitch + d.y * 0.008).clamp(-1.35, 1.35);
    }
    if response.dragged_by(egui::PointerButton::Secondary) {
        let d = response.drag_delta();
        let right = [state.yaw.cos(), 0.0, -state.yaw.sin()];
        state.target[0] -= right[0] * d.x * 0.012;
        state.target[2] -= right[2] * d.x * 0.012;
        state.target[1] += d.y * 0.012;
    }
    if response.hovered() {
        let scroll = ui.input(|i| i.raw_scroll_delta.y);
        if scroll.abs() > 0.01 {
            state.distance = (state.distance - scroll * 0.01).clamp(2.2, 24.0);
        }
    }

    if response.clicked() && !gizmo_consumed_drag {
        if let Some(click_pos) = response.interact_pointer_pos() {
            if let Some(idx) = pick_entity_at_cursor(&screen_centers, click_pos) {
                *selected_entity = Some(idx);
                *clear_asset_preview = true;
            } else {
                *selected_entity = None;
            }
        }
    }

    if state.show_ntsc_safe_frame {
        let (res_w, res_h) = project.settings.default_resolution.dimensions();
        let target_aspect = (res_w as f32) / (res_h.max(1) as f32);
        let w = (rect.height() * 0.92 * target_aspect).min(rect.width() * 0.94);
        let h = w / target_aspect;
        let guide = Rect::from_center_size(rect.center(), Vec2::new(w, h));
        painter.rect_stroke(
            guide,
            0.0,
            Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(80, 190, 255, 100)),
            egui::StrokeKind::Inside,
        );
        let vram_rep = simulate_vram_budget(res_w, res_h, project.framebuffer_16bit, &project.vram_textures);
        painter.text(
            guide.left_top() + Vec2::new(6.0, 4.0),
            egui::Align2::LEFT_TOP,
            format!(
                "PS2 {}x{} | {} | Tool: {} | VRAM Free: {} KB | Entities: {}",
                res_w,
                res_h,
                if state.ps2_16bit_mode { "PSMCT16S" } else { "PSMCT32" },
                state.tool.label(),
                vram_rep.free_bytes / 1024,
                project.scene.entities.len()
            ),
            egui::FontId::monospace(11.0),
            Color32::from_rgba_unmultiplied(155, 225, 255, 200),
        );
    }

    draw_orientation_axis_gizmo(ui, &painter, rect, state);
}

fn draw_floor_grid(painter: &egui::Painter, vp: &Mat4, rect: Rect) {
    let grid_stroke = Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(65, 85, 120, 90));
    for i in -6..=6 {
        let f = i as f32;
        if let (Some((a, _)), Some((b, _))) = (
            project_pt(vp, Vec4::point(f, -1.5, -6.0), rect),
            project_pt(vp, Vec4::point(f, -1.5, 6.0), rect),
        ) {
            painter.line_segment([a, b], grid_stroke);
        }
        if let (Some((a, _)), Some((b, _))) = (
            project_pt(vp, Vec4::point(-6.0, -1.5, f), rect),
            project_pt(vp, Vec4::point(6.0, -1.5, f), rect),
        ) {
            painter.line_segment([a, b], grid_stroke);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{compute_entity_pick_radius_px, effective_animate_step, pick_entity_at_cursor, GizmoAxis};
    use eframe::egui::Pos2;

    #[test]
    fn viewport_picking_and_gizmo_freeze_behave_accurately() {
        assert!(compute_entity_pick_radius_px(2.0) > compute_entity_pick_radius_px(0.5));
        assert_eq!(effective_animate_step(true, Some(GizmoAxis::X), 0.016), 0.0);
        assert_eq!(effective_animate_step(true, None, 0.016), 0.016);

        let candidates = vec![(0, Pos2::new(100.0, 100.0), 44.0)];
        assert_eq!(pick_entity_at_cursor(&candidates, Pos2::new(110.0, 110.0)), Some(0));
        assert_eq!(pick_entity_at_cursor(&candidates, Pos2::new(400.0, 400.0)), None);
    }
}
