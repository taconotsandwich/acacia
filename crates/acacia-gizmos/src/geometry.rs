use glam::Vec3;

use crate::math::{gizmo_screen_scale, GizmoTool};

pub const GIZMO_COLOR_X: [f32; 4] = [1.0, 0.2, 0.2, 1.0];
pub const GIZMO_COLOR_Y: [f32; 4] = [0.2, 1.0, 0.2, 1.0];
pub const GIZMO_COLOR_Z: [f32; 4] = [0.2, 0.4, 1.0, 1.0];

/// Build line vertex data (pos3 + color4) for the gizmo at the given entity position.
pub fn build_gizmo_vertices(entity_pos: Vec3, camera_pos: Vec3, tool: GizmoTool) -> Vec<f32> {
    let scale = gizmo_screen_scale(entity_pos, camera_pos);
    let mut verts = Vec::new();

    match tool {
        GizmoTool::Move => build_move_gizmo(&mut verts, entity_pos, scale),
        GizmoTool::Rotate => build_rotate_gizmo(&mut verts, entity_pos, scale),
        GizmoTool::Scale => build_scale_gizmo(&mut verts, entity_pos, scale),
    }

    verts
}

/// Push a gizmo line (two vertices, each with position + color).
pub fn push_gizmo_line(verts: &mut Vec<f32>, a: Vec3, b: Vec3, color: [f32; 4]) {
    verts.extend_from_slice(&[a.x, a.y, a.z]);
    verts.extend_from_slice(&color);
    verts.extend_from_slice(&[b.x, b.y, b.z]);
    verts.extend_from_slice(&color);
}

/// Move gizmo: 3 axis arrows with arrowhead lines.
pub fn build_move_gizmo(verts: &mut Vec<f32>, origin: Vec3, scale: f32) {
    let axes: [(Vec3, [f32; 4]); 3] = [
        (Vec3::X, GIZMO_COLOR_X),
        (Vec3::Y, GIZMO_COLOR_Y),
        (Vec3::Z, GIZMO_COLOR_Z),
    ];

    let arrow_head_len = scale * 0.15;
    let arrow_head_width = scale * 0.06;

    for (dir, color) in &axes {
        let tip = origin + *dir * scale;

        // Main axis line.
        push_gizmo_line(verts, origin, tip, *color);

        // Arrowhead: two lines forming a V.
        // Pick two perpendicular vectors to `dir`.
        let (perp1, perp2) = perpendiculars(*dir);
        let base = tip - *dir * arrow_head_len;

        push_gizmo_line(verts, tip, base + perp1 * arrow_head_width, *color);
        push_gizmo_line(verts, tip, base - perp1 * arrow_head_width, *color);
        push_gizmo_line(verts, tip, base + perp2 * arrow_head_width, *color);
        push_gizmo_line(verts, tip, base - perp2 * arrow_head_width, *color);
    }
}

/// Rotate gizmo: 3 axis circles with per-axis hit-testing and drag.
pub fn build_rotate_gizmo(verts: &mut Vec<f32>, origin: Vec3, scale: f32) {
    let segments = 48;
    let axes: [(Vec3, Vec3, [f32; 4]); 3] = [
        (Vec3::Y, Vec3::Z, GIZMO_COLOR_X), // X rotation: circle in YZ plane
        (Vec3::Z, Vec3::X, GIZMO_COLOR_Y), // Y rotation: circle in ZX plane
        (Vec3::X, Vec3::Y, GIZMO_COLOR_Z), // Z rotation: circle in XY plane
    ];

    for (u_axis, v_axis, color) in &axes {
        for i in 0..segments {
            let angle0 = 2.0 * std::f32::consts::PI * i as f32 / segments as f32;
            let angle1 = 2.0 * std::f32::consts::PI * (i + 1) as f32 / segments as f32;

            let p0 = origin + (*u_axis * angle0.cos() + *v_axis * angle0.sin()) * scale;
            let p1 = origin + (*u_axis * angle1.cos() + *v_axis * angle1.sin()) * scale;

            push_gizmo_line(verts, p0, p1, *color);
        }
    }
}

/// Scale gizmo: 3 axis lines with small cube-like endpoint markers.
pub fn build_scale_gizmo(verts: &mut Vec<f32>, origin: Vec3, scale: f32) {
    let axes: [(Vec3, [f32; 4]); 3] = [
        (Vec3::X, GIZMO_COLOR_X),
        (Vec3::Y, GIZMO_COLOR_Y),
        (Vec3::Z, GIZMO_COLOR_Z),
    ];

    let cube_half = scale * 0.05;

    for (dir, color) in &axes {
        let tip = origin + *dir * scale;

        // Main axis line.
        push_gizmo_line(verts, origin, tip, *color);

        // Small cube at the tip (12 edges of a cube).
        let (perp1, perp2) = perpendiculars(*dir);
        let c = tip;
        let d = *dir * cube_half;
        let p1 = perp1 * cube_half;
        let p2 = perp2 * cube_half;

        // 8 corners.
        let corners = [
            c - d - p1 - p2,
            c + d - p1 - p2,
            c + d + p1 - p2,
            c - d + p1 - p2,
            c - d - p1 + p2,
            c + d - p1 + p2,
            c + d + p1 + p2,
            c - d + p1 + p2,
        ];

        // 12 edges.
        let edges: [(usize, usize); 12] = [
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

        for (a, b) in &edges {
            push_gizmo_line(verts, corners[*a], corners[*b], *color);
        }
    }
}

/// Return two perpendicular unit vectors to the given direction.
pub fn perpendiculars(dir: Vec3) -> (Vec3, Vec3) {
    let up = if dir.y.abs() > 0.9 { Vec3::X } else { Vec3::Y };
    let perp1 = dir.cross(up).normalize();
    let perp2 = dir.cross(perp1).normalize();
    (perp1, perp2)
}

#[cfg(test)]
#[path = "geometry/tests.rs"]
mod tests;
