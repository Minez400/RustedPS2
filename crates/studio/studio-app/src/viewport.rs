//! Interactive 3D PS2-Fidelity Viewport using exact `ps2-engine`/`ps2-vu` math,
//! Gouraud lighting, optional 16-bit GS RGB555 preview, wireframe, and 3D XYZ gizmos.

use eframe::egui::{self, Color32, Mesh, Pos2, Rect, Sense, Shape, Stroke, Vec2};
use ps2_engine::camera::Camera;
use ps2_engine::light::{DirectionalLight, LightRig};
use ps2_formats::Rgba32;
use ps2_vu::math::{Mat4, Vec4};
use studio_core::project::{EditorEntity, StudioProject};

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GizmoAxis {
    X,
    Y,
    Z,
}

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
            active_gizmo_axis: None,
        }
    }
}

fn project_pt(mvp: &Mat4, p: Vec4, rect: Rect) -> Option<(Pos2, f32)> {
    let clip = mvp.mul_vec4(p);
    if clip.w <= 0.15 {
        return None;
    }
    let inv_w = 1.0 / clip.w;
    let nx = clip.x * inv_w;
    let ny = clip.y * inv_w;
    let nz = clip.z * inv_w;
    let sx = rect.left() + (nx * 0.5 + 0.5) * rect.width();
    let sy = rect.top() + (0.5 - ny * 0.5) * rect.height();
    Some((Pos2::new(sx, sy), nz))
}

fn quantize_ps2_16bit(c: Rgba32, enabled: bool) -> Color32 {
    if enabled {
        // Simulate GS PSMCT16S 5-bit per channel quantization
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

pub fn show_viewport(
    ui: &mut egui::Ui,
    state: &mut ViewportState,
    project: &mut StudioProject,
    selected_entity: &mut Option<usize>,
) {
    ui.horizontal_wrapped(|ui| {
        ui.toggle_value(&mut state.ps2_16bit_mode, "PS2 16-bit Fidelity");
        ui.toggle_value(&mut state.wireframe, "Wireframe");
        ui.toggle_value(&mut state.show_grid, "Grid");
        ui.toggle_value(&mut state.show_ntsc_safe_frame, "640x448 Guide");
        ui.toggle_value(&mut state.animate_preview, "Animate");
        if ui.button("Reset Cam").clicked() {
            state.yaw = 0.45;
            state.pitch = 0.30;
            state.distance = 7.5;
            state.target = [0.0; 3];
        }
        ui.separator();
        ui.weak("Drag: Orbit | Right-Drag: Pan | Scroll: Zoom | Click: Select");
    });

    if state.animate_preview {
        state.anim_time += ui.input(|i| i.stable_dt).min(0.05);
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

    // Interactive 3D XYZ gizmo drag on selected entity (takes priority over orbit when grabbing an axis tip)
    let mut gizmo_consumed_drag = false;
    if let Some(sel_idx) = *selected_entity {
        if let Some(ent_pos) = project.scene.entities.get(sel_idx).map(|e| e.position) {
            let handles = gizmo_screen_handles(&vp, rect, ent_pos);
            if response.drag_started_by(egui::PointerButton::Primary) {
                if let Some(pointer) = response.interact_pointer_pos() {
                    for &(axis, _, tip) in &handles {
                        if tip.distance(pointer) <= 18.0 {
                            state.active_gizmo_axis = Some(axis);
                            project.push_undo_snapshot();
                            break;
                        }
                    }
                }
            }
            if let Some(axis) = state.active_gizmo_axis {
                if response.dragged_by(egui::PointerButton::Primary) {
                    gizmo_consumed_drag = true;
                    let delta = response.drag_delta();
                    if let Some((_, o_px, tip_px)) = handles.iter().find(|&&(a, _, _)| a == axis) {
                        let screen_dir = *tip_px - *o_px;
                        let len_sq = screen_dir.length_sq().max(16.0);
                        let world_units = (delta.x * screen_dir.x + delta.y * screen_dir.y) / len_sq * 1.4;
                        if let Some(ent) = project.scene.entities.get_mut(sel_idx) {
                            match axis {
                                GizmoAxis::X => ent.position[0] += world_units,
                                GizmoAxis::Y => ent.position[1] += world_units,
                                GizmoAxis::Z => ent.position[2] += world_units,
                            }
                        }
                    }
                } else {
                    state.active_gizmo_axis = None;
                }
            }
        }
    }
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

    // Collect depth-sorted quads across all visible entities
    struct DrawQuad {
        depth: f32,
        pts: [Pos2; 4],
        color: Color32,
        selected: bool,
    }
    let mut quads = Vec::new();
    let mut screen_centers: Vec<(usize, Pos2)> = Vec::new();

    for (idx, ent) in project.scene.entities.iter().enumerate() {
        if !ent.visible {
            continue;
        }
        let spin = if state.animate_preview {
            state.anim_time * (0.4 + 0.15 * (idx as f32))
        } else {
            0.0
        };
        let model = entity_model_matrix(ent, spin);
        let mvp = vp.mul_mat4(&model);

        if let Some((center_px, _)) = project_pt(&vp, Vec4::point(ent.position[0], ent.position[1], ent.position[2]), rect) {
            screen_centers.push((idx, center_px));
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
            // Screen-space CCW backface cull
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

    // Painter sort back-to-front (larger NDC Z is farther)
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

    // Click-to-select entity closest to cursor
    if response.clicked() {
        if let Some(click_pos) = response.interact_pointer_pos() {
            let mut best: Option<(usize, f32)> = None;
            for &(idx, center) in &screen_centers {
                let d = center.distance(click_pos);
                if d < 56.0 && best.is_none_or(|(_, bd)| d < bd) {
                    best = Some((idx, d));
                }
            }
            if let Some((idx, _)) = best {
                *selected_entity = Some(idx);
            }
        }
    }

    // Draw 3D XYZ Transform Gizmo on selected entity
    if let Some(sel_idx) = *selected_entity {
        if let Some(ent) = project.scene.entities.get(sel_idx) {
            draw_xyz_gizmo(&painter, &vp, rect, ent.position, state.active_gizmo_axis);
        }
    }

    // Optional 640x448 NTSC aspect-ratio safe frame overlay
    if state.show_ntsc_safe_frame {
        let target_aspect = 640.0 / 448.0;
        let w = (rect.height() * 0.92 * target_aspect).min(rect.width() * 0.94);
        let h = w / target_aspect;
        let guide = Rect::from_center_size(rect.center(), Vec2::new(w, h));
        painter.rect_stroke(
            guide,
            0.0,
            Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(80, 190, 255, 100)),
            egui::StrokeKind::Inside,
        );
        painter.text(
            guide.left_top() + Vec2::new(6.0, 4.0),
            egui::Align2::LEFT_TOP,
            format!(
                "PS2 NTSC 640x448 | {} Entities | {}",
                project.scene.entities.len(),
                if state.ps2_16bit_mode { "PSMCT16S Preview" } else { "PSMCT32 Preview" }
            ),
            egui::FontId::monospace(11.0),
            Color32::from_rgba_unmultiplied(150, 220, 255, 190),
        );
    }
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

fn gizmo_screen_handles(vp: &Mat4, rect: Rect, origin: [f32; 3]) -> Vec<(GizmoAxis, Pos2, Pos2)> {
    let o = Vec4::point(origin[0], origin[1], origin[2]);
    let Some((o_px, _)) = project_pt(vp, o, rect) else {
        return Vec::new();
    };
    let ends = [
        (GizmoAxis::X, Vec4::point(origin[0] + 1.4, origin[1], origin[2])),
        (GizmoAxis::Y, Vec4::point(origin[0], origin[1] + 1.4, origin[2])),
        (GizmoAxis::Z, Vec4::point(origin[0], origin[1], origin[2] + 1.4)),
    ];
    let mut out = Vec::with_capacity(3);
    for (axis, end) in ends {
        if let Some((e_px, _)) = project_pt(vp, end, rect) {
            out.push((axis, o_px, e_px));
        }
    }
    out
}

fn draw_xyz_gizmo(
    painter: &egui::Painter,
    vp: &Mat4,
    rect: Rect,
    origin: [f32; 3],
    active: Option<GizmoAxis>,
) {
    for (axis, o_px, e_px) in gizmo_screen_handles(vp, rect, origin) {
        let (base_color, label) = match axis {
            GizmoAxis::X => (Color32::from_rgb(255, 80, 80), "X"),
            GizmoAxis::Y => (Color32::from_rgb(80, 235, 110), "Y"),
            GizmoAxis::Z => (Color32::from_rgb(80, 165, 255), "Z"),
        };
        let is_active = active == Some(axis);
        let width = if is_active { 4.0_f32 } else { 2.5_f32 };
        let radius = if is_active { 6.5_f32 } else { 4.5_f32 };
        painter.line_segment([o_px, e_px], Stroke::new(width, base_color));
        painter.circle_filled(e_px, radius, base_color);
        painter.text(
            e_px + Vec2::new(7.0, -7.0),
            egui::Align2::LEFT_CENTER,
            label,
            egui::FontId::monospace(11.0),
            base_color,
        );
    }
}
