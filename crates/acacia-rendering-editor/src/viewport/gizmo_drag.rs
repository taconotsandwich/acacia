use std::cell::Cell;

use acacia_core::{GizmoTool, NodePose2D, NodePose3D, Rect, TransformSpace};
use acacia_gizmos::{
    GizmoAxis, GizmoCameraView, GizmoSnapSpec, TransformGizmoPart, gizmo_basis, gizmo_screen_scale,
    hit_test_transform_gizmo, hit_test_transform_gizmo_2d, project_mouse_onto_axis, project_mouse_onto_plane,
    snap_scalar, wrap_angle_pi,
};
use glam::{Mat4, Quat, Vec2, Vec3};

/// The camera the scene view draws the gizmo with, which is the camera its
/// handles are grabbed and dragged through. `scale_factor` is the window's
/// viewport pixels per logical pixel, which the gizmo's sizes are in.
pub(super) enum GizmoCamera {
    /// The 3D editor camera: eye, look-at target and vertical FOV, the same
    /// no-roll view the renderer draws with.
    Perspective {
        eye: [f64; 3],
        target: [f64; 3],
        fov: f64,
        width: u32,
        height: u32,
        scale_factor: f32,
    },
    /// The 2D editor camera: the world rect the view shows, Y up, looking
    /// down -Z.
    Flat {
        rect: Rect,
        width: u32,
        height: u32,
        scale_factor: f32,
    },
}

impl GizmoCamera {
    /// Convert into [`GizmoCameraView`] matching the viewport's exact projection when provided.
    pub(super) fn to_camera_view(&self, view_proj_3d: Option<Mat4>) -> GizmoCameraView {
        match *self {
            Self::Flat {
                rect,
                width,
                height,
                scale_factor,
            } => GizmoCameraView::orthographic_2d(
                (rect.min() + rect.max()) * 0.5,
                rect.height,
                Vec2::new(width.max(1) as f32, height.max(1) as f32),
            )
            .with_scale_factor(scale_factor),
            Self::Perspective {
                eye,
                target,
                fov,
                width,
                height,
                scale_factor,
            } => {
                let pos = Vec3::from_array(eye.map(|v| v as f32));
                let tgt = Vec3::from_array(target.map(|v| v as f32));
                let size = Vec2::new(width.max(1) as f32, height.max(1) as f32);
                let view = if let Some(vp) = view_proj_3d {
                    let fwd = (tgt - pos).try_normalize().unwrap_or(Vec3::NEG_Z);
                    GizmoCameraView::from_view_proj(pos, fwd, Vec3::Y, vp, size, fov as f32)
                } else {
                    GizmoCameraView::perspective(
                        pos,
                        tgt,
                        Vec3::Y,
                        fov as f32,
                        size,
                        super::camera::EDITOR_CAMERA_NEAR,
                        super::camera::EDITOR_CAMERA_FAR,
                    )
                };
                view.with_scale_factor(scale_factor)
            }
        }
    }

    /// Hit-test the interactive gizmo handle part under viewport pixel `(x, y)`.
    pub(super) fn hit_test_part(
        &self,
        pose: NodePose3D,
        tool: GizmoTool,
        space: TransformSpace,
        view_proj_3d: Option<Mat4>,
        x: f64,
        y: f64,
    ) -> TransformGizmoPart {
        let view = self.to_camera_view(view_proj_3d);
        let cursor = Vec2::new(x as f32, y as f32);
        match *self {
            Self::Flat { .. } => {
                let rot_2d = pose.rotation.to_euler(glam::EulerRot::ZYX).0;
                let pose_2d = NodePose2D::new(pose.position.truncate(), rot_2d, pose.scale.truncate());
                hit_test_transform_gizmo_2d(pose_2d, tool, space, &view, cursor)
            }
            Self::Perspective { .. } => hit_test_transform_gizmo(pose, tool, space, &view, cursor),
        }
    }

    /// The point on the line through `origin` along `axis` closest to the cursor ray at `(x, y)`.
    fn project_onto_axis(&self, x: f64, y: f64, origin: Vec3, axis: Vec3) -> Vec3 {
        match *self {
            Self::Perspective {
                eye,
                target,
                fov,
                width,
                height,
                ..
            } => project_mouse_onto_axis(x, y, width, height, eye, target, fov, origin, axis),
            Self::Flat {
                rect, width, height, ..
            } => {
                let point = flat_point(rect, width, height, x, y, origin.z);
                origin + axis * (point - origin).dot(axis)
            }
        }
    }

    /// Where the cursor ray at `(x, y)` meets the plane `(origin, normal)`.
    fn project_onto_plane(&self, x: f64, y: f64, origin: Vec3, normal: Vec3) -> Option<Vec3> {
        match *self {
            Self::Perspective {
                eye,
                target,
                fov,
                width,
                height,
                ..
            } => project_mouse_onto_plane(x, y, width, height, eye, target, fov, origin, normal),
            Self::Flat {
                rect, width, height, ..
            } => {
                if normal.z.abs() < 1e-6 {
                    return None;
                }
                let start = flat_point(rect, width, height, x, y, 0.0);
                let t = (origin - start).dot(normal) / normal.z;
                Some(start + Vec3::Z * t)
            }
        }
    }

    fn screen_scale(&self, origin: Vec3) -> f32 {
        match *self {
            Self::Perspective { eye, .. } => gizmo_screen_scale(origin, Vec3::from_array(eye.map(|v| v as f32))),
            Self::Flat {
                rect,
                height,
                scale_factor,
                ..
            } => super::gizmo2d::EDITOR_GIZMO_2D_LENGTH_PX * scale_factor * rect.height / height.max(1) as f32,
        }
    }

    fn view_forward(&self) -> Vec3 {
        match *self {
            Self::Perspective { eye, target, .. } => {
                let pos = Vec3::from_array(eye.map(|v| v as f32));
                let tgt = Vec3::from_array(target.map(|v| v as f32));
                (tgt - pos).try_normalize().unwrap_or(Vec3::Z)
            }
            Self::Flat { .. } => Vec3::NEG_Z,
        }
    }
}

pub(super) fn part_to_axis(part: TransformGizmoPart) -> GizmoAxis {
    match part {
        TransformGizmoPart::AxisX => GizmoAxis::X,
        TransformGizmoPart::AxisY => GizmoAxis::Y,
        TransformGizmoPart::AxisZ => GizmoAxis::Z,
        _ => GizmoAxis::None,
    }
}

pub(super) fn axis_to_part(axis: GizmoAxis) -> TransformGizmoPart {
    match axis {
        GizmoAxis::X => TransformGizmoPart::AxisX,
        GizmoAxis::Y => TransformGizmoPart::AxisY,
        GizmoAxis::Z => TransformGizmoPart::AxisZ,
        GizmoAxis::None => TransformGizmoPart::None,
    }
}

pub(super) struct GizmoDrag {
    tool: GizmoTool,
    part: TransformGizmoPart,
    basis: (Vec3, Vec3, Vec3),
    snap: GizmoSnapSpec,
    pixel_grid_snap_2d: bool,
    axis_dir: Vec3,
    plane_normal: Vec3,
    view_forward: Vec3,
    scale_dir: Vec3,
    origin: Vec3,
    start_axis_point: Vec3,
    start_plane_point: Option<Vec3>,
    start_angle: f32,
    start: NodePose3D,
    gizmo_scale: f32,
    last_delta_angle: Cell<f32>,
}

impl GizmoDrag {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn begin(
        tool: GizmoTool,
        part: TransformGizmoPart,
        space: TransformSpace,
        snap: GizmoSnapSpec,
        x: f64,
        y: f64,
        start: NodePose3D,
        origin: Vec3,
        camera: &GizmoCamera,
    ) -> Option<Self> {
        if part == TransformGizmoPart::None {
            return None;
        }
        let basis = gizmo_basis(start.rotation, space);
        let view_forward = camera.view_forward();
        let view_right = view_forward.cross(Vec3::Y).try_normalize().unwrap_or(Vec3::X);
        let view_up = view_right.cross(view_forward).try_normalize().unwrap_or(Vec3::Y);
        let scale_dir = (view_right + view_up).try_normalize().unwrap_or(Vec3::Y);
        let (axis_dir, plane_normal) = drag_axis_and_normal(tool, part, basis, view_forward);
        let start_axis_point = if axis_dir != Vec3::ZERO {
            camera.project_onto_axis(x, y, origin, axis_dir)
        } else {
            origin
        };
        let start_plane_point = camera.project_onto_plane(x, y, origin, plane_normal);
        let start_angle = start_plane_point.map_or(0.0, |pt| angle_in_plane(pt - origin, plane_normal));
        let gizmo_scale = camera.screen_scale(origin);
        Some(Self {
            tool,
            part,
            basis,
            snap,
            pixel_grid_snap_2d: false,
            axis_dir,
            plane_normal,
            view_forward,
            scale_dir,
            origin,
            start_axis_point,
            start_plane_point,
            start_angle,
            start,
            gizmo_scale,
            last_delta_angle: Cell::new(0.0),
        })
    }

    pub(super) fn with_pixel_grid_snap_2d(mut self, enabled: bool) -> Self {
        self.pixel_grid_snap_2d = enabled;
        self
    }

    pub(super) fn start_pose(&self) -> NodePose3D {
        self.start
    }

    pub(super) fn last_delta_angle(&self) -> f32 {
        self.last_delta_angle.get()
    }

    pub(super) fn transform_at(&self, x: f64, y: f64, camera: &GizmoCamera) -> Option<NodePose3D> {
        let mut result = self.start;
        match (self.tool, self.part) {
            (
                GizmoTool::Move | GizmoTool::Universal,
                TransformGizmoPart::AxisX | TransformGizmoPart::AxisY | TransformGizmoPart::AxisZ,
            ) => {
                let cur = camera.project_onto_axis(x, y, self.origin, self.axis_dir);
                let mut moved = (cur - self.start_axis_point).dot(self.axis_dir);
                if self.snap.enabled && !self.pixel_grid_snap_2d {
                    moved = snap_scalar(moved, self.snap.move_step);
                }
                result.position += self.axis_dir * moved;
                if self.pixel_grid_snap_2d && self.snap.enabled {
                    if self.axis_dir.x.abs() > 1e-6 {
                        result.position.x = snap_scalar(result.position.x, self.snap.move_step);
                    }
                    if self.axis_dir.y.abs() > 1e-6 {
                        result.position.y = snap_scalar(result.position.y, self.snap.move_step);
                    }
                }
            }
            (GizmoTool::Scale | GizmoTool::Universal, TransformGizmoPart::Uniform) => {
                let start_pt = self.start_plane_point?;
                let cur = camera.project_onto_plane(x, y, self.origin, self.plane_normal)?;
                let moved = (cur - start_pt).dot(self.scale_dir);
                let mut factor = (1.0 + moved / self.gizmo_scale.max(1e-3)).max(0.01);
                if self.snap.enabled {
                    factor = snap_scalar(factor, self.snap.scale_step).max(0.01);
                }
                result.scale = (self.start.scale * factor).max(Vec3::splat(0.01));
            }
            (
                GizmoTool::Move | GizmoTool::Universal | GizmoTool::Rect,
                TransformGizmoPart::PlaneXY
                | TransformGizmoPart::PlaneXZ
                | TransformGizmoPart::PlaneYZ
                | TransformGizmoPart::RectCenter
                | TransformGizmoPart::RectCorner(_)
                | TransformGizmoPart::RectEdge(_),
            )
            | (GizmoTool::Move | GizmoTool::Rect, TransformGizmoPart::Uniform) => {
                let start_pt = self.start_plane_point?;
                let cur = camera.project_onto_plane(x, y, self.origin, self.plane_normal)?;
                let mut delta = cur - start_pt;
                if self.pixel_grid_snap_2d && self.snap.enabled {
                    result.position += delta;
                    result.position.x = snap_scalar(result.position.x, self.snap.move_step);
                    result.position.y = snap_scalar(result.position.y, self.snap.move_step);
                } else {
                    if self.snap.enabled {
                        let (u, v) = plane_tangents(self.part, self.basis, self.view_forward);
                        let du = snap_scalar(delta.dot(u), self.snap.move_step);
                        let dv = snap_scalar(delta.dot(v), self.snap.move_step);
                        let normal_off = self.plane_normal * delta.dot(self.plane_normal);
                        delta = u * du + v * dv + normal_off;
                    }
                    result.position += delta;
                }
            }
            (GizmoTool::Scale, TransformGizmoPart::AxisX | TransformGizmoPart::AxisY | TransformGizmoPart::AxisZ) => {
                let cur = camera.project_onto_axis(x, y, self.origin, self.axis_dir);
                let moved = (cur - self.start_axis_point).dot(self.axis_dir);
                let mut factor = (1.0 + moved / self.gizmo_scale.max(1e-3)).max(0.01);
                if self.snap.enabled {
                    factor = snap_scalar(factor, self.snap.scale_step).max(0.01);
                }
                match self.part {
                    TransformGizmoPart::AxisX => result.scale.x *= factor,
                    TransformGizmoPart::AxisY => result.scale.y *= factor,
                    TransformGizmoPart::AxisZ => result.scale.z *= factor,
                    _ => {}
                }
            }
            (
                GizmoTool::Rotate | GizmoTool::Universal,
                TransformGizmoPart::AxisX
                | TransformGizmoPart::AxisY
                | TransformGizmoPart::AxisZ
                | TransformGizmoPart::ScreenRotate,
            ) => {
                let point = camera.project_onto_plane(x, y, self.origin, self.plane_normal)?;
                let angle = angle_in_plane(point - self.origin, self.plane_normal);
                let mut delta = wrap_angle_pi(angle - self.start_angle);
                if self.snap.enabled {
                    delta = snap_scalar(delta, self.snap.rotate_rad);
                }
                self.last_delta_angle.set(delta);
                result.rotation = (Quat::from_axis_angle(self.plane_normal, delta) * self.start.rotation).normalize();
            }
            _ => {}
        }
        Some(result)
    }
}

fn drag_axis_and_normal(
    tool: GizmoTool,
    part: TransformGizmoPart,
    basis: (Vec3, Vec3, Vec3),
    view_forward: Vec3,
) -> (Vec3, Vec3) {
    match part {
        TransformGizmoPart::AxisX => (basis.0, basis.0),
        TransformGizmoPart::AxisY => (basis.1, basis.1),
        TransformGizmoPart::AxisZ => (basis.2, basis.2),
        TransformGizmoPart::PlaneXY => (basis.0, basis.2),
        TransformGizmoPart::PlaneXZ => (basis.0, basis.1),
        TransformGizmoPart::PlaneYZ => (basis.1, basis.0),
        TransformGizmoPart::ScreenRotate => (view_forward, view_forward),
        TransformGizmoPart::Uniform
        | TransformGizmoPart::RectCenter
        | TransformGizmoPart::RectCorner(_)
        | TransformGizmoPart::RectEdge(_) => {
            if tool == GizmoTool::Rect {
                (basis.0, basis.2)
            } else {
                (view_forward, view_forward)
            }
        }
        TransformGizmoPart::None => (Vec3::ZERO, Vec3::Z),
    }
}

fn plane_tangents(part: TransformGizmoPart, basis: (Vec3, Vec3, Vec3), view_forward: Vec3) -> (Vec3, Vec3) {
    match part {
        TransformGizmoPart::PlaneXY => (basis.0, basis.1),
        TransformGizmoPart::PlaneXZ => (basis.0, basis.2),
        TransformGizmoPart::PlaneYZ => (basis.1, basis.2),
        _ => {
            let right = view_forward.cross(Vec3::Y).try_normalize().unwrap_or(basis.0);
            let up = right.cross(view_forward).try_normalize().unwrap_or(basis.1);
            (right, up)
        }
    }
}

fn angle_in_plane(v: Vec3, axis: Vec3) -> f32 {
    let reference = if axis.x.abs() < 0.9 { Vec3::X } else { Vec3::Y };
    let u = (reference - axis * reference.dot(axis)).normalize_or_zero();
    let w = axis.cross(u);
    v.dot(w).atan2(v.dot(u))
}

/// The world point under viewport pixel `(x, y)` at depth `z` in a 2D view
/// of `rect`.
fn flat_point(rect: Rect, width: u32, height: u32, x: f64, y: f64, z: f32) -> Vec3 {
    Vec3::new(
        rect.min().x + x as f32 / width.max(1) as f32 * rect.width,
        rect.max().y - y as f32 / height.max(1) as f32 * rect.height,
        z,
    )
}

#[cfg(test)]
#[path = "../tests/viewport/gizmo_drag.rs"]
mod tests;
