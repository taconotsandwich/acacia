use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{GizmoTool, NodePose3D, TransformSpace, Vector3};
use glam::{Quat, Vec2, Vec3};

use crate::transform_gizmo::rect::{rect_half_extents_2d, rect_half_extents_3d};
use crate::transform_gizmo::{
    GizmoCameraView, GizmoSnapSpec, TransformGizmoPart, gizmo_basis, snap_scalar, wrap_angle_pi,
};

/// Minimum scale magnitude kept when dragging scale or Rect handles.
const MIN_EXTENT: f32 = 0.01;

/// Start-anchored 3D/2D transform gizmo drag (move, rotate, scale, universal, rect).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TransformDrag {
    tool: GizmoTool,
    part: TransformGizmoPart,
    space: TransformSpace,
    pixel_grid_snap_2d: bool,
    world_rotation: Quat,
    parent_rotation: Quat,
    parent_scale: Vec3,
    rect_half: Vec2,
    rect_offset: Vec2,
    snap: GizmoSnapSpec,
    view_forward: Vec3,
    scale_dir: Vec3,
    origin: Vec3,
    start_point: Option<Vec3>,
    start_angle: f32,
    start: NodePose3D,
    gizmo_scale: f32,
}

impl TransformDrag {
    /// Capture start state for dragging `part` of a `tool` gizmo anchored at
    /// `origin` on a root node (identity parent transform and default rect size).
    #[allow(clippy::too_many_arguments)]
    #[must_use]
    pub fn begin(
        tool: GizmoTool,
        part: TransformGizmoPart,
        space: TransformSpace,
        snap: GizmoSnapSpec,
        pixel_grid_snap_2d: bool,
        cursor_px: Vec2,
        start: NodePose3D,
        origin: Vec3,
        camera: &GizmoCameraView,
    ) -> Option<Self> {
        Self::begin_in_world(
            tool,
            part,
            space,
            snap,
            pixel_grid_snap_2d,
            cursor_px,
            start,
            origin,
            start.rotation.to_glam(),
            NodePose3D::IDENTITY,
            None,
            Vec2::ZERO,
            camera,
        )
    }

    /// Capture start state with explicit world orientation, parent world pose,
    /// and optional world-space rect bounds `(rect_size, rect_offset)`.
    #[allow(clippy::too_many_arguments)]
    #[must_use]
    pub fn begin_in_world(
        tool: GizmoTool,
        part: TransformGizmoPart,
        space: TransformSpace,
        snap: GizmoSnapSpec,
        pixel_grid_snap_2d: bool,
        cursor_px: Vec2,
        start: NodePose3D,
        origin: Vec3,
        world_rotation: Quat,
        parent_world: NodePose3D,
        rect_size: Option<Vec2>,
        rect_offset: Vec2,
        camera: &GizmoCameraView,
    ) -> Option<Self> {
        if part == TransformGizmoPart::None {
            return None;
        }
        let world_rot = world_rotation.normalize();
        let basis = gizmo_basis(world_rot, space);
        let rect_basis = gizmo_basis(world_rot, TransformSpace::Local);
        let rect_half = if camera.orthographic {
            rect_half_extents_2d(camera, origin, rect_size)
        } else {
            rect_half_extents_3d(camera, origin, rect_size)
        };
        let view_forward = camera.forward;
        let scale_dir = (camera.right + camera.up).try_normalize().unwrap_or(Vec3::Y);
        let (axis_dir, plane_normal) = drag_axis_and_normal(tool, part, basis, rect_basis, view_forward);
        let start_point = if uses_axis_projection(tool, part) {
            Some(camera.project_onto_axis(cursor_px, origin, axis_dir))
        } else {
            camera.project_onto_plane(cursor_px, origin, plane_normal)
        };
        let start_angle = if uses_axis_projection(tool, part) {
            0.0
        } else {
            start_point.map_or(0.0, |pt| angle_in_plane(pt - origin, plane_normal))
        };
        let gizmo_scale = camera.dp_scale_at(origin, 96.0);
        Some(Self {
            tool,
            part,
            space,
            pixel_grid_snap_2d,
            world_rotation: world_rot,
            parent_rotation: parent_world.rotation.normalize().to_glam(),
            parent_scale: parent_world.scale.to_glam(),
            rect_half,
            rect_offset,
            snap,
            view_forward,
            scale_dir,
            origin,
            start_point,
            start_angle,
            start,
            gizmo_scale,
        })
    }

    /// Override the world-space scale reference used to convert linear drag
    /// distance into a scale factor (defaults to `camera.dp_scale_at(origin, 96.0)`).
    #[must_use]
    pub fn with_gizmo_scale(mut self, gizmo_scale: f32) -> Self {
        self.gizmo_scale = gizmo_scale;
        self
    }

    /// Return the pre-drag pose captured when this drag began.
    #[must_use]
    pub fn start_pose(&self) -> NodePose3D {
        self.start
    }

    /// Return the grabbed transform gizmo part.
    #[must_use]
    pub fn part(&self) -> TransformGizmoPart {
        self.part
    }

    /// Evaluate the local pose and signed rotation delta angle strictly from start state and `cursor_px`.
    #[must_use]
    pub fn evaluate(&self, cursor_px: Vec2, camera: &GizmoCameraView) -> Option<(NodePose3D, f32)> {
        let mut result = self.start;
        let mut delta_angle = 0.0;
        let basis = gizmo_basis(self.world_rotation, self.space);
        let rect_basis = gizmo_basis(self.world_rotation, TransformSpace::Local);
        let (axis_dir, plane_normal) = drag_axis_and_normal(self.tool, self.part, basis, rect_basis, self.view_forward);
        match (self.tool, self.part) {
            (
                GizmoTool::Move | GizmoTool::Universal,
                TransformGizmoPart::AxisX | TransformGizmoPart::AxisY | TransformGizmoPart::AxisZ,
            ) => {
                let start_axis_point = self.start_point.unwrap_or(self.origin);
                let cur = camera.project_onto_axis(cursor_px, self.origin, axis_dir);
                let mut moved = (cur - start_axis_point).dot(axis_dir);
                if self.snap.enabled && !self.pixel_grid_snap_2d {
                    moved = snap_scalar(moved, self.snap.move_step);
                }
                let mut world_delta = axis_dir * moved;
                if self.pixel_grid_snap_2d && self.snap.enabled {
                    let mut target = self.origin + world_delta;
                    if axis_dir.x.abs() > 1e-6 {
                        target.x = snap_scalar(target.x, self.snap.move_step);
                    }
                    if axis_dir.y.abs() > 1e-6 {
                        target.y = snap_scalar(target.y, self.snap.move_step);
                    }
                    world_delta = target - self.origin;
                }
                result.position = self.start.position
                    + parent_inv_vector(self.parent_rotation, self.parent_scale, world_delta).to_script();
            }
            (GizmoTool::Scale | GizmoTool::Universal, TransformGizmoPart::Uniform) => {
                let start_pt = self.start_point?;
                let cur = camera.project_onto_plane(cursor_px, self.origin, plane_normal)?;
                let moved = (cur - start_pt).dot(self.scale_dir);
                let mut factor = (1.0 + moved / self.gizmo_scale.max(1e-3)).max(MIN_EXTENT);
                if self.snap.enabled {
                    factor = snap_scalar(factor, self.snap.scale_step).max(MIN_EXTENT);
                }
                result.scale = Vector3::new(
                    scale_axis(self.start.scale.x, factor),
                    scale_axis(self.start.scale.y, factor),
                    scale_axis(self.start.scale.z, factor),
                );
            }
            (
                GizmoTool::Move | GizmoTool::Universal,
                TransformGizmoPart::PlaneXY | TransformGizmoPart::PlaneXZ | TransformGizmoPart::PlaneYZ,
            )
            | (GizmoTool::Move, TransformGizmoPart::Uniform)
            | (GizmoTool::Rect, TransformGizmoPart::RectCenter | TransformGizmoPart::Uniform) => {
                let start_pt = self.start_point?;
                let cur = camera.project_onto_plane(cursor_px, self.origin, plane_normal)?;
                let mut world_delta = cur - start_pt;
                if self.pixel_grid_snap_2d && self.snap.enabled {
                    let mut target = self.origin + world_delta;
                    target.x = snap_scalar(target.x, self.snap.move_step);
                    target.y = snap_scalar(target.y, self.snap.move_step);
                    world_delta = target - self.origin;
                } else if self.snap.enabled {
                    let (u, v) = if self.tool == GizmoTool::Rect {
                        (rect_basis.0, rect_basis.1)
                    } else {
                        plane_tangents(self.part, basis, self.view_forward)
                    };
                    let du = snap_scalar(world_delta.dot(u), self.snap.move_step);
                    let dv = snap_scalar(world_delta.dot(v), self.snap.move_step);
                    let normal_off = plane_normal * world_delta.dot(plane_normal);
                    world_delta = u * du + v * dv + normal_off;
                }
                result.position = self.start.position
                    + parent_inv_vector(self.parent_rotation, self.parent_scale, world_delta).to_script();
            }
            (GizmoTool::Rect, TransformGizmoPart::RectCorner(idx) | TransformGizmoPart::RectEdge(idx)) => {
                let start_pt = self.start_point?;
                let cur = camera.project_onto_plane(cursor_px, self.origin, plane_normal)?;
                let raw_delta = cur - start_pt;
                let (u, v, _) = rect_basis;
                let (drag_sx, drag_sy) = rect_handle_signs(self.part, idx);
                let dx = self.snap_rect_axis_delta(raw_delta.dot(u), u, self.rect_offset.x, self.rect_half.x, drag_sx);
                let dy = self.snap_rect_axis_delta(raw_delta.dot(v), v, self.rect_offset.y, self.rect_half.y, drag_sy);
                let (new_sx, shift_x) =
                    resize_rect_axis(self.start.scale.x, self.rect_half.x, self.rect_offset.x, drag_sx, dx);
                let (new_sy, shift_y) =
                    resize_rect_axis(self.start.scale.y, self.rect_half.y, self.rect_offset.y, drag_sy, dy);
                result.scale.x = new_sx;
                result.scale.y = new_sy;
                let world_shift = u * shift_x + v * shift_y;
                result.position = self.start.position
                    + parent_inv_vector(self.parent_rotation, self.parent_scale, world_shift).to_script();
            }
            (GizmoTool::Scale, TransformGizmoPart::AxisX | TransformGizmoPart::AxisY | TransformGizmoPart::AxisZ)
            | (
                GizmoTool::Universal,
                TransformGizmoPart::ScaleX | TransformGizmoPart::ScaleY | TransformGizmoPart::ScaleZ,
            ) => {
                let start_axis_point = self.start_point.unwrap_or(self.origin);
                let cur = camera.project_onto_axis(cursor_px, self.origin, axis_dir);
                let moved = (cur - start_axis_point).dot(axis_dir);
                let mut factor = (1.0 + moved / self.gizmo_scale.max(1e-3)).max(MIN_EXTENT);
                if self.snap.enabled {
                    factor = snap_scalar(factor, self.snap.scale_step).max(MIN_EXTENT);
                }
                match self.part {
                    TransformGizmoPart::AxisX | TransformGizmoPart::ScaleX => {
                        result.scale.x = scale_axis(self.start.scale.x, factor);
                    }
                    TransformGizmoPart::AxisY | TransformGizmoPart::ScaleY => {
                        result.scale.y = scale_axis(self.start.scale.y, factor);
                    }
                    TransformGizmoPart::AxisZ | TransformGizmoPart::ScaleZ => {
                        result.scale.z = scale_axis(self.start.scale.z, factor);
                    }
                    _ => {}
                }
            }
            (
                GizmoTool::Rotate,
                TransformGizmoPart::AxisX
                | TransformGizmoPart::AxisY
                | TransformGizmoPart::AxisZ
                | TransformGizmoPart::ScreenRotate,
            )
            | (
                GizmoTool::Universal,
                TransformGizmoPart::RotateX
                | TransformGizmoPart::RotateY
                | TransformGizmoPart::RotateZ
                | TransformGizmoPart::ScreenRotate,
            ) => {
                let point = camera.project_onto_plane(cursor_px, self.origin, plane_normal)?;
                let angle = angle_in_plane(point - self.origin, plane_normal);
                let mut delta = wrap_angle_pi(angle - self.start_angle);
                if self.snap.enabled {
                    delta = snap_scalar(delta, self.snap.rotate_rad);
                }
                delta_angle = delta;
                let world_delta_rot = Quat::from_axis_angle(plane_normal, delta);
                result.rotation =
                    apply_world_rotation(self.parent_rotation, self.start.rotation.to_glam(), world_delta_rot)
                        .to_script();
            }
            _ => {}
        }
        Some((result, delta_angle))
    }

    fn snap_rect_axis_delta(&self, raw: f32, axis: Vec3, offset: f32, half: f32, drag_sign: f32) -> f32 {
        if !self.snap.enabled || drag_sign == 0.0 {
            return raw;
        }
        if self.pixel_grid_snap_2d && axis.z.abs() < 1e-4 {
            let edge_local = offset + drag_sign * half;
            if axis.x.abs() > 1.0 - 1e-4 && axis.y.abs() < 1e-4 {
                let start_world_x = self.origin.x + axis.x * edge_local;
                let snapped_world_x = snap_scalar(start_world_x + axis.x * raw, self.snap.move_step);
                return (snapped_world_x - start_world_x) * axis.x;
            }
            if axis.y.abs() > 1.0 - 1e-4 && axis.x.abs() < 1e-4 {
                let start_world_y = self.origin.y + axis.y * edge_local;
                let snapped_world_y = snap_scalar(start_world_y + axis.y * raw, self.snap.move_step);
                return (snapped_world_y - start_world_y) * axis.y;
            }
        }
        snap_scalar(raw, self.snap.move_step)
    }
}

fn rect_handle_signs(part: TransformGizmoPart, idx: u8) -> (f32, f32) {
    match part {
        TransformGizmoPart::RectCorner(_) => match idx {
            0 => (-1.0, -1.0),
            1 => (1.0, -1.0),
            2 => (1.0, 1.0),
            3 => (-1.0, 1.0),
            _ => (0.0, 0.0),
        },
        TransformGizmoPart::RectEdge(_) => match idx {
            0 => (0.0, -1.0),
            1 => (1.0, 0.0),
            2 => (0.0, 1.0),
            3 => (-1.0, 0.0),
            _ => (0.0, 0.0),
        },
        _ => (0.0, 0.0),
    }
}

/// Resize one rect axis while preserving scale sign (for mirrored objects),
/// clamping magnitude to at least `MIN_EXTENT`, and returning the exact
/// world-space origin shift along this axis that keeps the opposite edge fixed.
fn resize_rect_axis(start_scale: f32, half: f32, offset: f32, drag_sign: f32, delta: f32) -> (f32, f32) {
    if drag_sign == 0.0 {
        return (start_scale, 0.0);
    }
    let width = (2.0 * half).max(1e-4);
    let desired_factor = (width + drag_sign * delta) / width;
    let sign = if start_scale < 0.0 { -1.0 } else { 1.0 };
    let start_mag = start_scale.abs();
    let new_mag = if start_mag > 1e-6 {
        (start_mag * desired_factor).max(MIN_EXTENT)
    } else {
        MIN_EXTENT
    };
    let actual_factor = if start_mag > 1e-6 { new_mag / start_mag } else { 1.0 };
    let opp_coord = offset - drag_sign * half;
    let shift = opp_coord * (1.0 - actual_factor);
    (sign * new_mag, shift)
}

fn scale_axis(start: f32, factor: f32) -> f32 {
    let sign = if start < 0.0 { -1.0 } else { 1.0 };
    sign * (start.abs() * factor).max(MIN_EXTENT)
}

fn uses_axis_projection(tool: GizmoTool, part: TransformGizmoPart) -> bool {
    matches!(
        (tool, part),
        (
            GizmoTool::Move | GizmoTool::Scale | GizmoTool::Universal,
            TransformGizmoPart::AxisX | TransformGizmoPart::AxisY | TransformGizmoPart::AxisZ,
        ) | (
            GizmoTool::Universal,
            TransformGizmoPart::ScaleX | TransformGizmoPart::ScaleY | TransformGizmoPart::ScaleZ,
        )
    )
}

fn parent_inv_vector(parent_rotation: Quat, parent_scale: Vec3, world_delta: Vec3) -> Vec3 {
    if parent_rotation == Quat::IDENTITY && parent_scale == Vec3::ONE {
        return world_delta;
    }
    let unrotated = parent_rotation.inverse() * world_delta;
    let divide = |value: f32, divisor: f32| if divisor.abs() < 1e-6 { 0.0 } else { value / divisor };
    Vec3::new(
        divide(unrotated.x, parent_scale.x),
        divide(unrotated.y, parent_scale.y),
        divide(unrotated.z, parent_scale.z),
    )
}

fn apply_world_rotation(parent_rotation: Quat, start_local: Quat, world_delta: Quat) -> Quat {
    if parent_rotation == Quat::IDENTITY {
        return (world_delta * start_local).normalize();
    }
    (parent_rotation.inverse() * world_delta * parent_rotation * start_local).normalize()
}

fn drag_axis_and_normal(
    tool: GizmoTool,
    part: TransformGizmoPart,
    basis: (Vec3, Vec3, Vec3),
    rect_basis: (Vec3, Vec3, Vec3),
    view_forward: Vec3,
) -> (Vec3, Vec3) {
    match part {
        TransformGizmoPart::AxisX | TransformGizmoPart::RotateX | TransformGizmoPart::ScaleX => (basis.0, basis.0),
        TransformGizmoPart::AxisY | TransformGizmoPart::RotateY | TransformGizmoPart::ScaleY => (basis.1, basis.1),
        TransformGizmoPart::AxisZ | TransformGizmoPart::RotateZ | TransformGizmoPart::ScaleZ => (basis.2, basis.2),
        TransformGizmoPart::PlaneXY => (basis.0, basis.2),
        TransformGizmoPart::PlaneXZ => (basis.0, basis.1),
        TransformGizmoPart::PlaneYZ => (basis.1, basis.0),
        TransformGizmoPart::ScreenRotate => (view_forward, view_forward),
        TransformGizmoPart::RectCenter | TransformGizmoPart::RectCorner(_) | TransformGizmoPart::RectEdge(_) => {
            (rect_basis.0, rect_basis.2)
        }
        TransformGizmoPart::Uniform => {
            if tool == GizmoTool::Rect {
                (rect_basis.0, rect_basis.2)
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
