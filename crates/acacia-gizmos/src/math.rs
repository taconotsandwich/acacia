use acacia_core::GizmoTool;
use glam::{Vec2, Vec3};

use crate::transform_gizmo::GizmoCameraView;

pub fn gizmo_tool_from_str(s: &str) -> GizmoTool {
    match s {
        "rotate" => GizmoTool::Rotate,
        "scale" => GizmoTool::Scale,
        "universal" => GizmoTool::Universal,
        "rect" => GizmoTool::Rect,
        _ => GizmoTool::Move,
    }
}

/// Which axis a gizmo handle corresponds to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GizmoAxis {
    X,
    Y,
    Z,
    None,
}

impl GizmoAxis {
    #[allow(clippy::should_implement_trait)]
    pub fn from_str(s: &str) -> Self {
        match s {
            "x" | "X" => GizmoAxis::X,
            "y" | "Y" => GizmoAxis::Y,
            "z" | "Z" => GizmoAxis::Z,
            _ => GizmoAxis::None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            GizmoAxis::X => "x",
            GizmoAxis::Y => "y",
            GizmoAxis::Z => "z",
            GizmoAxis::None => "none",
        }
    }
}

/// Compute the scale factor for a gizmo so it appears constant size on screen.
pub fn gizmo_screen_scale(entity_pos: Vec3, camera_pos: Vec3) -> f32 {
    let dist = (entity_pos - camera_pos).length();
    (dist * 0.15).max(0.1)
}

/// Test whether a screen-space click (x, y) is near a gizmo axis.
/// Returns the closest axis if within threshold, or GizmoAxis::None.
#[allow(clippy::too_many_arguments)]
pub fn gizmo_hit_test(
    entity_pos: Vec3,
    camera_position: [f64; 3],
    camera_target: [f64; 3],
    camera_fov_y: f64,
    click_x: f64,
    click_y: f64,
    width: u32,
    height: u32,
    active_tool: GizmoTool,
) -> GizmoAxis {
    let eye = Vec3::new(
        camera_position[0] as f32,
        camera_position[1] as f32,
        camera_position[2] as f32,
    );
    let target = Vec3::new(
        camera_target[0] as f32,
        camera_target[1] as f32,
        camera_target[2] as f32,
    );
    let camera = GizmoCameraView::perspective(
        eye,
        target,
        Vec3::Y,
        camera_fov_y as f32,
        Vec2::new(width as f32, height as f32),
        0.1,
        1000.0,
    );

    let gizmo_scale = gizmo_screen_scale(entity_pos, eye);

    let axis_dirs: [(Vec3, GizmoAxis); 3] = [
        (Vec3::X, GizmoAxis::X),
        (Vec3::Y, GizmoAxis::Y),
        (Vec3::Z, GizmoAxis::Z),
    ];

    let threshold = 12.0_f64;
    let mut best_axis = GizmoAxis::None;
    let mut best_dist = threshold;

    if active_tool == GizmoTool::Rotate {
        let segments = 48;
        let circle_axes: [(Vec3, Vec3, GizmoAxis); 3] = [
            (Vec3::Y, Vec3::Z, GizmoAxis::X),
            (Vec3::Z, Vec3::X, GizmoAxis::Y),
            (Vec3::X, Vec3::Y, GizmoAxis::Z),
        ];

        for (u_axis, v_axis, axis) in &circle_axes {
            for i in 0..segments {
                let angle0 = 2.0 * std::f32::consts::PI * i as f32 / segments as f32;
                let angle1 = 2.0 * std::f32::consts::PI * (i + 1) as f32 / segments as f32;

                let p0 = entity_pos + (*u_axis * angle0.cos() + *v_axis * angle0.sin()) * gizmo_scale;
                let p1 = entity_pos + (*u_axis * angle1.cos() + *v_axis * angle1.sin()) * gizmo_scale;

                let s0 = camera.world_to_screen(p0);
                let s1 = camera.world_to_screen(p1);

                if let (Some(a), Some(b)) = (s0, s1) {
                    let dist = point_to_segment_dist(
                        click_x,
                        click_y,
                        f64::from(a.x),
                        f64::from(a.y),
                        f64::from(b.x),
                        f64::from(b.y),
                    );
                    if dist < best_dist {
                        best_dist = dist;
                        best_axis = *axis;
                    }
                }
            }
        }

        return best_axis;
    }

    for (dir, axis) in &axis_dirs {
        let tip = entity_pos + *dir * gizmo_scale;
        let screen_start = camera.world_to_screen(entity_pos);
        let screen_end = camera.world_to_screen(tip);

        if let (Some(s), Some(e)) = (screen_start, screen_end) {
            let dist = point_to_segment_dist(
                click_x,
                click_y,
                f64::from(s.x),
                f64::from(s.y),
                f64::from(e.x),
                f64::from(e.y),
            );
            if dist < best_dist {
                best_dist = dist;
                best_axis = *axis;
            }
        }
    }

    best_axis
}

/// Distance from point (px, py) to the line segment (ax, ay)-(bx, by).
fn point_to_segment_dist(px: f64, py: f64, ax: f64, ay: f64, bx: f64, by: f64) -> f64 {
    let dx = bx - ax;
    let dy = by - ay;
    let len_sq = dx * dx + dy * dy;
    if len_sq < 1e-12 {
        return ((px - ax).powi(2) + (py - ay).powi(2)).sqrt();
    }
    let t = ((px - ax) * dx + (py - ay) * dy) / len_sq;
    let t = t.clamp(0.0, 1.0);
    let closest_x = ax + t * dx;
    let closest_y = ay + t * dy;
    ((px - closest_x).powi(2) + (py - closest_y).powi(2)).sqrt()
}

#[cfg(test)]
#[path = "tests/math/mod.rs"]
mod tests;
