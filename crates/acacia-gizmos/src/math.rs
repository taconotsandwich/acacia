use glam::camera::rh::proj::directx::perspective;
use glam::camera::rh::view::look_at_mat4;
use glam::{Mat4, Vec3};

/// Active tool mode for the gizmo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GizmoTool {
    Move,
    Rotate,
    Scale,
}

impl GizmoTool {
    #[allow(clippy::should_implement_trait)]
    pub fn from_str(s: &str) -> Self {
        match s {
            "rotate" => GizmoTool::Rotate,
            "scale" => GizmoTool::Scale,
            _ => GizmoTool::Move,
        }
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
    let aspect = width as f32 / height as f32;
    let view = look_at_mat4(eye, target, Vec3::Y);
    let proj = perspective(camera_fov_y as f32, aspect, 0.1, 1000.0);
    let vp = proj * view;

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

                let p0 =
                    entity_pos + (*u_axis * angle0.cos() + *v_axis * angle0.sin()) * gizmo_scale;
                let p1 =
                    entity_pos + (*u_axis * angle1.cos() + *v_axis * angle1.sin()) * gizmo_scale;

                let s0 = world_to_screen(p0, &vp, width, height);
                let s1 = world_to_screen(p1, &vp, width, height);

                if let (Some(a), Some(b)) = (s0, s1) {
                    let dist = point_to_segment_dist(click_x, click_y, a.0, a.1, b.0, b.1);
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
        let screen_start = world_to_screen(entity_pos, &vp, width, height);
        let screen_end = world_to_screen(tip, &vp, width, height);

        if let (Some(s), Some(e)) = (screen_start, screen_end) {
            let dist = point_to_segment_dist(click_x, click_y, s.0, s.1, e.0, e.1);
            if dist < best_dist {
                best_dist = dist;
                best_axis = *axis;
            }
        }
    }

    best_axis
}

/// Project a world-space point to screen coordinates. Returns None if behind camera.
fn world_to_screen(pos: Vec3, view_proj: &Mat4, width: u32, height: u32) -> Option<(f64, f64)> {
    let clip = *view_proj * pos.extend(1.0);
    if clip.w <= 0.0 {
        return None;
    }
    let ndc = clip.truncate() / clip.w;
    let x = ((ndc.x + 1.0) * 0.5 * width as f32) as f64;
    let y = ((1.0 - ndc.y) * 0.5 * height as f32) as f64;
    Some((x, y))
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

/// Unproject a mouse position into a world-space ray (origin + direction).
#[allow(clippy::too_many_arguments)]
fn unproject_mouse_ray(
    mouse_x: f64,
    mouse_y: f64,
    width: u32,
    height: u32,
    camera_position: [f64; 3],
    camera_target: [f64; 3],
    camera_fov_y: f64,
) -> (Vec3, Vec3) {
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
    let aspect = width as f32 / height as f32;
    let view = look_at_mat4(eye, target, Vec3::Y);
    let proj = perspective(camera_fov_y as f32, aspect, 0.1, 1000.0);
    let inv_vp = (proj * view).inverse();

    let ndc_x = (2.0 * mouse_x as f32 / width as f32) - 1.0;
    let ndc_y = 1.0 - (2.0 * mouse_y as f32 / height as f32);

    let near_clip = inv_vp * glam::Vec4::new(ndc_x, ndc_y, 0.0, 1.0);
    let far_clip = inv_vp * glam::Vec4::new(ndc_x, ndc_y, 1.0, 1.0);

    let near_pt = near_clip.truncate() / near_clip.w;
    let far_pt = far_clip.truncate() / far_clip.w;

    let ray_dir = (far_pt - near_pt).normalize();
    (near_pt, ray_dir)
}

/// Project a mouse position onto a world-space axis through `origin`, returning the
/// world-space point on that axis closest to the mouse ray.
#[allow(clippy::too_many_arguments)]
pub fn project_mouse_onto_axis(
    mouse_x: f64,
    mouse_y: f64,
    width: u32,
    height: u32,
    camera_position: [f64; 3],
    camera_target: [f64; 3],
    camera_fov_y: f64,
    origin: Vec3,
    axis: Vec3,
) -> Vec3 {
    let (ray_origin, ray_dir) = unproject_mouse_ray(
        mouse_x,
        mouse_y,
        width,
        height,
        camera_position,
        camera_target,
        camera_fov_y,
    );
    closest_point_on_axis(ray_origin, ray_dir, origin, axis)
}

/// Project a mouse position onto a plane defined by `plane_origin` and `normal`.
/// Returns `None` when the ray is (nearly) parallel to the plane.
#[allow(clippy::too_many_arguments)]
pub fn project_mouse_onto_plane(
    mouse_x: f64,
    mouse_y: f64,
    width: u32,
    height: u32,
    camera_position: [f64; 3],
    camera_target: [f64; 3],
    camera_fov_y: f64,
    plane_origin: Vec3,
    normal: Vec3,
) -> Option<Vec3> {
    let (ray_origin, ray_dir) = unproject_mouse_ray(
        mouse_x,
        mouse_y,
        width,
        height,
        camera_position,
        camera_target,
        camera_fov_y,
    );
    let denom = ray_dir.dot(normal);
    if denom.abs() < 1e-6 {
        return None;
    }
    let t = (plane_origin - ray_origin).dot(normal) / denom;
    Some(ray_origin + ray_dir * t)
}

/// Find the point on the axis line closest to the given ray.
fn closest_point_on_axis(
    ray_origin: Vec3,
    ray_dir: Vec3,
    line_origin: Vec3,
    line_dir: Vec3,
) -> Vec3 {
    let w0 = ray_origin - line_origin;
    let a = ray_dir.dot(ray_dir);
    let b = ray_dir.dot(line_dir);
    let c = line_dir.dot(line_dir);
    let d = ray_dir.dot(w0);
    let e = line_dir.dot(w0);

    let denom = a * c - b * b;
    if denom.abs() < 1e-10 {
        return line_origin + line_dir * (e / c);
    }

    let s = (a * e - b * d) / denom;
    line_origin + line_dir * s
}

#[cfg(test)]
#[path = "tests/math/mod.rs"]
mod tests;
