//! 3D Transform Gizmos (`[W] Move`, `[E] Rotate` RGB rings, `[R] Scale`) for Studio Viewport.

use std::f32::consts::TAU;

use eframe::egui::{self, Color32, Pos2, Rect, Response, Stroke, Vec2};
use ps2_vu::math::{Mat4, Vec4};
use studio_core::project::StudioProject;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransformTool {
    Move,
    Rotate,
    Scale,
}

impl TransformTool {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Move => "Move [W]",
            Self::Rotate => "Rotate [E]",
            Self::Scale => "Scale [R]",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GizmoAxis {
    X,
    Y,
    Z,
}

impl GizmoAxis {
    fn color(self) -> (Color32, &'static str) {
        match self {
            Self::X => (Color32::from_rgb(255, 80, 80), "X"),
            Self::Y => (Color32::from_rgb(80, 235, 110), "Y"),
            Self::Z => (Color32::from_rgb(80, 165, 255), "Z"),
        }
    }
}

#[inline]
pub fn project_pt(mvp: &Mat4, p: Vec4, rect: Rect) -> Option<(Pos2, f32)> {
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

fn axis_vec(axis: GizmoAxis, len: f32) -> [f32; 3] {
    match axis {
        GizmoAxis::X => [len, 0.0, 0.0],
        GizmoAxis::Y => [0.0, len, 0.0],
        GizmoAxis::Z => [0.0, 0.0, len],
    }
}

fn gizmo_axis_handles(vp: &Mat4, rect: Rect, origin: [f32; 3], len: f32) -> Vec<(GizmoAxis, Pos2, Pos2)> {
    let Some((o_px, _)) = project_pt(vp, Vec4::point(origin[0], origin[1], origin[2]), rect) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(3);
    for axis in [GizmoAxis::X, GizmoAxis::Y, GizmoAxis::Z] {
        let d = axis_vec(axis, len);
        let tip = Vec4::point(origin[0] + d[0], origin[1] + d[1], origin[2] + d[2]);
        if let Some((e_px, _)) = project_pt(vp, tip, rect) {
            out.push((axis, o_px, e_px));
        }
    }
    out
}

fn ring_point(origin: [f32; 3], axis: GizmoAxis, theta: f32, radius: f32) -> Vec4 {
    let (c, s) = (theta.cos() * radius, theta.sin() * radius);
    match axis {
        GizmoAxis::X => Vec4::point(origin[0], origin[1] + c, origin[2] + s),
        GizmoAxis::Y => Vec4::point(origin[0] + c, origin[1], origin[2] + s),
        GizmoAxis::Z => Vec4::point(origin[0] + c, origin[1] + s, origin[2]),
    }
}

pub struct GizmoContext<'a> {
    pub vp: &'a Mat4,
    pub rect: Rect,
    pub response: &'a Response,
    pub selected_idx: usize,
}

/// Handles drag interaction and draws `Move`, `Rotate` rings, or `Scale` handles; returns `true` when gizmo consumed drag.
pub fn handle_and_draw_gizmo(
    painter: &egui::Painter,
    ctx: GizmoContext<'_>,
    project: &mut StudioProject,
    tool: TransformTool,
    active_axis: &mut Option<GizmoAxis>,
) -> bool {
    let GizmoContext {
        vp,
        rect,
        response,
        selected_idx,
    } = ctx;
    let Some(origin) = project.scene.entities.get(selected_idx).map(|e| e.position) else {
        return false;
    };

    let mut consumed = false;
    let axis_handles = gizmo_axis_handles(vp, rect, origin, 1.45);
    let rotate_pts: Vec<(GizmoAxis, Pos2)> = if tool == TransformTool::Rotate {
        [GizmoAxis::X, GizmoAxis::Y, GizmoAxis::Z]
            .into_iter()
            .filter_map(|ax| {
                project_pt(vp, ring_point(origin, ax, 0.7, 1.35), rect).map(|(p, _)| (ax, p))
            })
            .collect()
    } else {
        Vec::new()
    };

    if response.drag_started_by(egui::PointerButton::Primary) {
        if let Some(ptr) = response.interact_pointer_pos() {
            let candidate = if tool == TransformTool::Rotate {
                rotate_pts
                    .iter()
                    .find(|&&(_, p)| p.distance(ptr) <= 20.0)
                    .map(|&(ax, _)| ax)
                    .or_else(|| {
                        axis_handles
                            .iter()
                            .find(|&&(_, _, tip)| tip.distance(ptr) <= 18.0)
                            .map(|&(ax, _, _)| ax)
                    })
            } else {
                axis_handles
                    .iter()
                    .find(|&&(_, _, tip)| tip.distance(ptr) <= 18.0)
                    .map(|&(ax, _, _)| ax)
            };
            if let Some(ax) = candidate {
                *active_axis = Some(ax);
                project.push_undo_snapshot();
            }
        }
    }

    if let Some(ax) = *active_axis {
        if response.dragged_by(egui::PointerButton::Primary) {
            consumed = true;
            let delta = response.drag_delta();
            if let Some(ent) = project.scene.entities.get_mut(selected_idx) {
                match tool {
                    TransformTool::Move => {
                        if let Some((_, o_px, tip_px)) =
                            axis_handles.iter().find(|&&(a, _, _)| a == ax)
                        {
                            let dir = *tip_px - *o_px;
                            let len_sq = dir.length_sq().max(16.0);
                            let world = (delta.x * dir.x + delta.y * dir.y) / len_sq * 1.45;
                            match ax {
                                GizmoAxis::X => ent.position[0] += world,
                                GizmoAxis::Y => ent.position[1] += world,
                                GizmoAxis::Z => ent.position[2] += world,
                            }
                        }
                    }
                    TransformTool::Rotate => {
                        let deg = (delta.x - delta.y) * 0.65;
                        match ax {
                            GizmoAxis::X => ent.rotation_deg[0] = (ent.rotation_deg[0] + deg) % 360.0,
                            GizmoAxis::Y => ent.rotation_deg[1] = (ent.rotation_deg[1] + deg) % 360.0,
                            GizmoAxis::Z => ent.rotation_deg[2] = (ent.rotation_deg[2] + deg) % 360.0,
                        }
                    }
                    TransformTool::Scale => {
                        let ds = (delta.x - delta.y) * 0.008;
                        ent.scale = (ent.scale + ds).clamp(0.05, 10.0);
                    }
                }
            }
        } else {
            *active_axis = None;
        }
    }

    // Draw visual handles for current transform tool
    match tool {
        TransformTool::Move | TransformTool::Scale => {
            for (axis, o_px, e_px) in &axis_handles {
                let (col, name) = axis.color();
                let is_active = *active_axis == Some(*axis);
                let width = if is_active { 4.0_f32 } else { 2.5_f32 };
                painter.line_segment([*o_px, *e_px], Stroke::new(width, col));
                if tool == TransformTool::Scale {
                    let s = if is_active { 5.5_f32 } else { 4.0_f32 };
                    painter.rect_filled(Rect::from_center_size(*e_px, Vec2::splat(s * 2.0)), 1.0, col);
                } else {
                    painter.circle_filled(*e_px, if is_active { 6.5_f32 } else { 4.5_f32 }, col);
                }
                painter.text(
                    *e_px + Vec2::new(7.0, -7.0),
                    egui::Align2::LEFT_CENTER,
                    name,
                    egui::FontId::monospace(11.0),
                    col,
                );
            }
        }
        TransformTool::Rotate => {
            const SEGMENTS: usize = 28;
            for axis in [GizmoAxis::X, GizmoAxis::Y, GizmoAxis::Z] {
                let (col, name) = axis.color();
                let is_active = *active_axis == Some(axis);
                let stroke = Stroke::new(if is_active { 3.2_f32 } else { 1.8_f32 }, col);
                for s in 0..SEGMENTS {
                    let t0 = (s as f32 / SEGMENTS as f32) * TAU;
                    let t1 = ((s + 1) as f32 / SEGMENTS as f32) * TAU;
                    if let (Some((p0, _)), Some((p1, _))) = (
                        project_pt(vp, ring_point(origin, axis, t0, 1.35), rect),
                        project_pt(vp, ring_point(origin, axis, t1, 1.35), rect),
                    ) {
                        painter.line_segment([p0, p1], stroke);
                    }
                }
                if let Some((handle_px, _)) = project_pt(vp, ring_point(origin, axis, 0.7, 1.35), rect) {
                    painter.circle_filled(handle_px, if is_active { 6.5_f32 } else { 4.5_f32 }, col);
                    painter.text(
                        handle_px + Vec2::new(6.0, -6.0),
                        egui::Align2::LEFT_CENTER,
                        name,
                        egui::FontId::monospace(11.0),
                        col,
                    );
                }
            }
        }
    }

    consumed
}
