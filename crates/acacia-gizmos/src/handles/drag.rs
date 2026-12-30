use acacia_core::{Aabb3D, GizmoTool, NodePose3D, Rect, TransformSpace};
use glam::{Quat, Vec2, Vec3};

use crate::transform_gizmo::{
    GizmoCameraView, GizmoSnapSpec, TransformGizmoPart, gizmo_basis, hit_test_transform_gizmo, point_segment_distance,
    snap_scalar, wrap_angle_pi,
};

/// Minimum extent kept when dragging a bounds face or radius handle.
const MIN_EXTENT: f32 = 0.01;

/// Logical pixel length of an [`AxisSliderDrag`] arrow handle.
pub(crate) const AXIS_SLIDER_LEN_PX: f32 = 72.0;

/// Logical pixel radius of a [`RotationDiscDrag`] ring handle.
pub(crate) const ROTATION_DISC_RADIUS_PX: f32 = 78.0;

/// Start-anchored 3D transform gizmo drag (move, rotate, scale, universal, rect).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TransformDrag {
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
}

impl TransformDrag {
    /// Capture start state for dragging `part` of a `tool` gizmo anchored at `origin`.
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
        if part == TransformGizmoPart::None {
            return None;
        }
        let basis = gizmo_basis(start.rotation, space);
        let view_forward = camera.forward;
        let view_right = camera.right;
        let view_up = camera.up;
        let scale_dir = (view_right + view_up).try_normalize().unwrap_or(Vec3::Y);
        let (axis_dir, plane_normal) = drag_axis_and_normal(tool, part, basis, view_forward);
        let start_axis_point = if axis_dir != Vec3::ZERO {
            camera.project_onto_axis(cursor_px, origin, axis_dir)
        } else {
            origin
        };
        let start_plane_point = camera.project_onto_plane(cursor_px, origin, plane_normal);
        let start_angle = start_plane_point.map_or(0.0, |pt| angle_in_plane(pt - origin, plane_normal));
        let gizmo_scale = camera.dp_scale_at(origin, 96.0);
        Some(Self {
            tool,
            part,
            basis,
            snap,
            pixel_grid_snap_2d,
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

    /// Evaluate the pose and signed rotation delta angle strictly from start state and `cursor_px`.
    #[must_use]
    pub fn evaluate(&self, cursor_px: Vec2, camera: &GizmoCameraView) -> Option<(NodePose3D, f32)> {
        let mut result = self.start;
        let mut delta_angle = 0.0;
        match (self.tool, self.part) {
            (
                GizmoTool::Move | GizmoTool::Universal,
                TransformGizmoPart::AxisX | TransformGizmoPart::AxisY | TransformGizmoPart::AxisZ,
            ) => {
                let cur = camera.project_onto_axis(cursor_px, self.origin, self.axis_dir);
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
                let cur = camera.project_onto_plane(cursor_px, self.origin, self.plane_normal)?;
                let moved = (cur - start_pt).dot(self.scale_dir);
                let mut factor = (1.0 + moved / self.gizmo_scale.max(1e-3)).max(MIN_EXTENT);
                if self.snap.enabled {
                    factor = snap_scalar(factor, self.snap.scale_step).max(MIN_EXTENT);
                }
                result.scale = (self.start.scale * factor).max(Vec3::splat(MIN_EXTENT));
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
                let cur = camera.project_onto_plane(cursor_px, self.origin, self.plane_normal)?;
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
                let cur = camera.project_onto_axis(cursor_px, self.origin, self.axis_dir);
                let moved = (cur - self.start_axis_point).dot(self.axis_dir);
                let mut factor = (1.0 + moved / self.gizmo_scale.max(1e-3)).max(MIN_EXTENT);
                if self.snap.enabled {
                    factor = snap_scalar(factor, self.snap.scale_step).max(MIN_EXTENT);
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
                let point = camera.project_onto_plane(cursor_px, self.origin, self.plane_normal)?;
                let angle = angle_in_plane(point - self.origin, self.plane_normal);
                let mut delta = wrap_angle_pi(angle - self.start_angle);
                if self.snap.enabled {
                    delta = snap_scalar(delta, self.snap.rotate_rad);
                }
                delta_angle = delta;
                result.rotation = (Quat::from_axis_angle(self.plane_normal, delta) * self.start.rotation).normalize();
            }
            _ => {}
        }
        Some((result, delta_angle))
    }
}

/// Start-anchored drag state for a 3D single-axis linear slider handle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AxisSliderDrag {
    start_pos: Vec3,
    axis: Vec3,
    start_proj: Vec3,
}

impl AxisSliderDrag {
    /// Capture start projection along normalized `direction` from `start_pos`.
    #[must_use]
    pub fn begin(start_pos: Vec3, direction: Vec3, cursor_px: Vec2, camera: &GizmoCameraView) -> Self {
        let axis = direction.try_normalize().unwrap_or(Vec3::Y);
        let start_proj = if camera
            .world_to_screen(start_pos)
            .is_some_and(|sp| sp.distance(cursor_px) <= 1e-4)
        {
            start_pos
        } else {
            camera.project_onto_axis(cursor_px, start_pos, axis)
        };
        Self {
            start_pos,
            axis,
            start_proj,
        }
    }

    /// Evaluate the slider position strictly from `start_pos` and `cursor_px`.
    #[must_use]
    pub fn evaluate(&self, cursor_px: Vec2, camera: &GizmoCameraView, snap: GizmoSnapSpec) -> Vec3 {
        let cur = camera.project_onto_axis(cursor_px, self.start_pos, self.axis);
        if !snap.enabled {
            return cur + (self.start_pos - self.start_proj);
        }
        let delta = snap_scalar((cur - self.start_proj).dot(self.axis), snap.move_step);
        self.start_pos + self.axis * delta
    }
}

/// Start-anchored drag state for a 2D free-move handle on the XY plane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FreeMove2DDrag {
    start_pos: Vec2,
    start_plane: Vec2,
}

impl FreeMove2DDrag {
    /// Capture start plane hit on `Z = 0` for `start_pos`.
    #[must_use]
    pub fn begin(start_pos: Vec2, cursor_px: Vec2, camera: &GizmoCameraView) -> Option<Self> {
        let start_plane = if camera
            .world_to_screen(start_pos.extend(0.0))
            .is_some_and(|sp| sp.distance(cursor_px) <= 1e-4)
        {
            start_pos
        } else {
            camera.project_onto_plane(cursor_px, Vec3::ZERO, Vec3::Z)?.truncate()
        };
        Some(Self { start_pos, start_plane })
    }

    /// Evaluate the 2D position strictly from `start_pos` and `cursor_px`.
    #[must_use]
    pub fn evaluate(
        &self,
        cursor_px: Vec2,
        camera: &GizmoCameraView,
        snap: GizmoSnapSpec,
        pixel_grid_snap_2d: bool,
    ) -> Option<Vec2> {
        let cur = camera.project_onto_plane(cursor_px, Vec3::ZERO, Vec3::Z)?.truncate();
        if !snap.enabled {
            return Some(cur + (self.start_pos - self.start_plane));
        }
        if pixel_grid_snap_2d {
            let candidate = cur + (self.start_pos - self.start_plane);
            return Some(Vec2::new(
                snap_scalar(candidate.x, snap.move_step),
                snap_scalar(candidate.y, snap.move_step),
            ));
        }
        let delta = cur - self.start_plane;
        Some(
            self.start_pos
                + Vec2::new(
                    snap_scalar(delta.x, snap.move_step),
                    snap_scalar(delta.y, snap.move_step),
                ),
        )
    }
}

/// Start-anchored drag state for a 3D screen-plane free-move handle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FreeMove3DDrag {
    start_pos: Vec3,
    plane_normal: Vec3,
    right: Vec3,
    up: Vec3,
    start_plane: Vec3,
}

impl FreeMove3DDrag {
    /// Capture start hit on the camera-facing plane through `start_pos`.
    #[must_use]
    pub fn begin(start_pos: Vec3, cursor_px: Vec2, camera: &GizmoCameraView) -> Option<Self> {
        let plane_normal = camera.forward;
        let start_plane = if camera
            .world_to_screen(start_pos)
            .is_some_and(|sp| sp.distance(cursor_px) <= 1e-4)
        {
            start_pos
        } else {
            camera.project_onto_plane(cursor_px, start_pos, plane_normal)?
        };
        Some(Self {
            start_pos,
            plane_normal,
            right: camera.right,
            up: camera.up,
            start_plane,
        })
    }

    /// Evaluate the 3D position strictly from `start_pos` and `cursor_px`.
    #[must_use]
    pub fn evaluate(&self, cursor_px: Vec2, camera: &GizmoCameraView, snap: GizmoSnapSpec) -> Option<Vec3> {
        let cur = camera.project_onto_plane(cursor_px, self.start_plane, self.plane_normal)?;
        if !snap.enabled {
            return Some(cur + (self.start_pos - self.start_plane));
        }
        let delta = cur - self.start_plane;
        let dr = snap_scalar(delta.dot(self.right), snap.move_step);
        let du = snap_scalar(delta.dot(self.up), snap.move_step);
        let dn = delta.dot(self.plane_normal);
        Some(self.start_pos + self.right * dr + self.up * du + self.plane_normal * dn)
    }
}

/// Start-anchored drag state for a 2D radial distance handle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Radius2DDrag {
    center: Vec2,
    start_radius: f32,
    start_dist: f32,
}

impl Radius2DDrag {
    /// Capture initial radial distance at `cursor_px` for `center` and `start_radius`.
    #[must_use]
    pub fn begin(center: Vec2, start_radius: f32, cursor_px: Vec2, camera: &GizmoCameraView) -> Option<Self> {
        let hit = camera.project_onto_plane(cursor_px, Vec3::ZERO, Vec3::Z)?.truncate();
        Some(Self {
            center,
            start_radius: start_radius.max(MIN_EXTENT),
            start_dist: hit.distance(center),
        })
    }

    /// Evaluate the radius strictly from `start_radius` and `cursor_px`.
    #[must_use]
    pub fn evaluate(&self, cursor_px: Vec2, camera: &GizmoCameraView, snap: GizmoSnapSpec) -> Option<f32> {
        let hit = camera.project_onto_plane(cursor_px, Vec3::ZERO, Vec3::Z)?.truncate();
        let mut delta = hit.distance(self.center) - self.start_dist;
        if snap.enabled {
            delta = snap_scalar(delta, snap.move_step);
        }
        Some((self.start_radius + delta).max(MIN_EXTENT))
    }
}

/// Start-anchored drag state for a 3D spherical radius handle along `axis`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Radius3DDrag {
    center: Vec3,
    axis: Vec3,
    start_radius: f32,
    start_proj: Vec3,
}

impl Radius3DDrag {
    /// Capture initial axis projection at `cursor_px`.
    #[must_use]
    pub fn begin(center: Vec3, start_radius: f32, axis: Vec3, cursor_px: Vec2, camera: &GizmoCameraView) -> Self {
        let dir = axis.try_normalize().unwrap_or(Vec3::X);
        let start_proj = camera.project_onto_axis(cursor_px, center, dir);
        Self {
            center,
            axis: dir,
            start_radius: start_radius.max(MIN_EXTENT),
            start_proj,
        }
    }

    /// Evaluate the radius strictly from `start_radius` and `cursor_px`.
    #[must_use]
    pub fn evaluate(&self, cursor_px: Vec2, camera: &GizmoCameraView, snap: GizmoSnapSpec) -> f32 {
        let cur = camera.project_onto_axis(cursor_px, self.center, self.axis);
        let mut delta = (cur - self.start_proj).dot(self.axis);
        if snap.enabled {
            delta = snap_scalar(delta, snap.move_step);
        }
        (self.start_radius + delta).max(MIN_EXTENT)
    }
}

/// Start-anchored drag state for a 3D single-axis rotation disc handle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RotationDiscDrag {
    center: Vec3,
    axis: Vec3,
    u: Vec3,
    v: Vec3,
    start_rotation: Quat,
    start_angle: f32,
}

impl RotationDiscDrag {
    /// Capture initial disc angle around `axis` through `center`.
    #[must_use]
    pub fn begin(
        center: Vec3,
        axis: Vec3,
        start_rotation: Quat,
        cursor_px: Vec2,
        camera: &GizmoCameraView,
    ) -> Option<Self> {
        let n = axis.try_normalize().unwrap_or(Vec3::Y);
        let helper = if n.y.abs() < 0.99 { Vec3::Y } else { Vec3::X };
        let u = helper.cross(n).normalize();
        let v = n.cross(u).normalize();
        let p = camera.project_onto_plane(cursor_px, center, n)? - center;
        let start_angle = p.dot(v).atan2(p.dot(u));
        Some(Self {
            center,
            axis: n,
            u,
            v,
            start_rotation: start_rotation.normalize(),
            start_angle,
        })
    }

    /// Evaluate the rotation and signed delta angle strictly from `start_rotation` and `cursor_px`.
    #[must_use]
    pub fn evaluate(&self, cursor_px: Vec2, camera: &GizmoCameraView, snap: GizmoSnapSpec) -> Option<(Quat, f32)> {
        let p = camera.project_onto_plane(cursor_px, self.center, self.axis)? - self.center;
        let cur = p.dot(self.v).atan2(p.dot(self.u));
        let mut delta = wrap_angle_pi(cur - self.start_angle);
        if snap.enabled {
            delta = snap_scalar(delta, snap.rotate_rad);
        }
        let next = (Quat::from_axis_angle(self.axis, delta) * self.start_rotation).normalize();
        Some((next, delta))
    }
}

/// Start-anchored drag state for one edge of a 2D bounds rectangle (`edge` in `0..4`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds2DDrag {
    start_bounds: Rect,
    edge: u8,
    start_plane: Vec2,
}

impl Bounds2DDrag {
    /// Capture initial XY hit for dragging `edge` (`0=-X, 1=+X, 2=-Y, 3=+Y`).
    #[must_use]
    pub fn begin(start_bounds: Rect, edge: u8, cursor_px: Vec2, camera: &GizmoCameraView) -> Option<Self> {
        if edge >= 4 {
            return None;
        }
        let start_plane = camera.project_onto_plane(cursor_px, Vec3::ZERO, Vec3::Z)?.truncate();
        Some(Self {
            start_bounds,
            edge,
            start_plane,
        })
    }

    /// Evaluate the bounds strictly from `start_bounds` and `cursor_px`.
    #[must_use]
    pub fn evaluate(
        &self,
        cursor_px: Vec2,
        camera: &GizmoCameraView,
        snap: GizmoSnapSpec,
        pixel_grid_snap_2d: bool,
    ) -> Option<Rect> {
        let cur = camera.project_onto_plane(cursor_px, Vec3::ZERO, Vec3::Z)?.truncate();
        let mut min = self.start_bounds.min();
        let mut max = self.start_bounds.max();
        let snap_coord = |start_val: f32, raw_delta: f32| -> f32 {
            if snap.enabled && pixel_grid_snap_2d {
                snap_scalar(start_val + raw_delta, snap.move_step)
            } else if snap.enabled {
                start_val + snap_scalar(raw_delta, snap.move_step)
            } else {
                start_val + raw_delta
            }
        };
        match self.edge {
            0 => min.x = snap_coord(min.x, cur.x - self.start_plane.x).min(max.x - MIN_EXTENT),
            1 => max.x = snap_coord(max.x, cur.x - self.start_plane.x).max(min.x + MIN_EXTENT),
            2 => min.y = snap_coord(min.y, cur.y - self.start_plane.y).min(max.y - MIN_EXTENT),
            _ => max.y = snap_coord(max.y, cur.y - self.start_plane.y).max(min.y + MIN_EXTENT),
        }
        Some(Rect::from_min_max(min, max))
    }
}

/// Start-anchored drag state for one face of a 3D AABB (`face` in `0..6`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds3DDrag {
    start_bounds: Aabb3D,
    face: u8,
    center: Vec3,
    axis: Vec3,
    start_proj: Vec3,
}

impl Bounds3DDrag {
    /// Capture initial axis projection for dragging `face` (`0=-X, 1=+X, 2=-Y, 3=+Y, 4=-Z, 5=+Z`).
    #[must_use]
    pub fn begin(start_bounds: Aabb3D, face: u8, cursor_px: Vec2, camera: &GizmoCameraView) -> Self {
        let center = start_bounds.center();
        let axis = match face {
            0 | 1 => Vec3::X,
            2 | 3 => Vec3::Y,
            _ => Vec3::Z,
        };
        let start_proj = camera.project_onto_axis(cursor_px, center, axis);
        Self {
            start_bounds,
            face: face.min(5),
            center,
            axis,
            start_proj,
        }
    }

    /// Evaluate the AABB strictly from `start_bounds` and `cursor_px`.
    #[must_use]
    pub fn evaluate(&self, cursor_px: Vec2, camera: &GizmoCameraView, snap: GizmoSnapSpec) -> Aabb3D {
        let cur = camera.project_onto_axis(cursor_px, self.center, self.axis);
        let mut delta = (cur - self.start_proj).dot(self.axis);
        if snap.enabled {
            delta = snap_scalar(delta, snap.move_step);
        }
        let mut min = self.start_bounds.min;
        let mut max = self.start_bounds.max;
        match self.face {
            0 => min.x = (min.x + delta).min(max.x - MIN_EXTENT),
            1 => max.x = (max.x + delta).max(min.x + MIN_EXTENT),
            2 => min.y = (min.y + delta).min(max.y - MIN_EXTENT),
            3 => max.y = (max.y + delta).max(min.y + MIN_EXTENT),
            4 => min.z = (min.z + delta).min(max.z - MIN_EXTENT),
            _ => max.z = (max.z + delta).max(min.z + MIN_EXTENT),
        }
        Aabb3D::new(min, max)
    }
}

/// Hit-test a 3D position triad handle using the transform gizmo hit test.
#[must_use]
pub fn hit_test_position(
    position: Vec3,
    rotation: Quat,
    camera: &GizmoCameraView,
    cursor_px: Vec2,
) -> Option<TransformGizmoPart> {
    let pose = NodePose3D::new(position, rotation.normalize(), Vec3::ONE);
    let part = hit_test_transform_gizmo(pose, GizmoTool::Move, TransformSpace::Local, camera, cursor_px);
    (part != TransformGizmoPart::None).then_some(part)
}

/// Hit-test a 3D rotation triad handle using the transform gizmo hit test.
#[must_use]
pub fn hit_test_rotation(
    position: Vec3,
    rotation: Quat,
    camera: &GizmoCameraView,
    cursor_px: Vec2,
) -> Option<TransformGizmoPart> {
    let pose = NodePose3D::new(position, rotation.normalize(), Vec3::ONE);
    let part = hit_test_transform_gizmo(pose, GizmoTool::Rotate, TransformSpace::Local, camera, cursor_px);
    (part != TransformGizmoPart::None).then_some(part)
}

/// Hit-test a 3D scale triad handle using the transform gizmo hit test.
#[must_use]
pub fn hit_test_scale(
    position: Vec3,
    rotation: Quat,
    camera: &GizmoCameraView,
    cursor_px: Vec2,
) -> Option<TransformGizmoPart> {
    let pose = NodePose3D::new(position, rotation.normalize(), Vec3::ONE);
    let part = hit_test_transform_gizmo(pose, GizmoTool::Scale, TransformSpace::Local, camera, cursor_px);
    (part != TransformGizmoPart::None).then_some(part)
}

/// Hit-test a 3D axis slider along its arrow shaft and tip.
#[must_use]
pub fn hit_test_axis_slider(position: Vec3, direction: Vec3, camera: &GizmoCameraView, cursor_px: Vec2) -> bool {
    let axis = direction.try_normalize().unwrap_or(Vec3::Y);
    let len = camera.dp_scale_at(position, AXIS_SLIDER_LEN_PX);
    let tip = position + axis * len;
    let threshold = camera.px(11.0);
    if let (Some(s0), Some(s1)) = (camera.world_to_screen(position), camera.world_to_screen(tip)) {
        return point_segment_distance(cursor_px, s0, s1) <= threshold;
    }
    near_world_point(camera, cursor_px, tip, 11.0) || near_world_point(camera, cursor_px, position, 11.0)
}

/// Hit-test a 2D free-move marker handle.
#[must_use]
pub fn hit_test_free_move_2d(position: Vec2, size_px: f32, camera: &GizmoCameraView, cursor_px: Vec2) -> bool {
    near_world_point(camera, cursor_px, position.extend(0.0), marker_hit_radius(size_px))
}

/// Hit-test a 3D free-move marker handle.
#[must_use]
pub fn hit_test_free_move_3d(position: Vec3, size_px: f32, camera: &GizmoCameraView, cursor_px: Vec2) -> bool {
    near_world_point(camera, cursor_px, position, marker_hit_radius(size_px))
}

/// Hit-test a 2D radius knob handle.
#[must_use]
pub fn hit_test_radius_2d(center: Vec2, radius: f32, camera: &GizmoCameraView, cursor_px: Vec2) -> bool {
    let knob = center + Vec2::X * radius.max(MIN_EXTENT);
    near_world_point(camera, cursor_px, knob.extend(0.0), 10.0)
}

/// Hit-test a 3D radius knob handle along `axis`.
#[must_use]
pub fn hit_test_radius_3d(center: Vec3, radius: f32, axis: Vec3, camera: &GizmoCameraView, cursor_px: Vec2) -> bool {
    let dir = axis.try_normalize().unwrap_or(Vec3::X);
    let knob = center + dir * radius.max(MIN_EXTENT);
    near_world_point(camera, cursor_px, knob, 10.0)
}

/// Hit-test a 3D rotation disc ring.
#[must_use]
pub fn hit_test_rotation_disc(center: Vec3, axis: Vec3, camera: &GizmoCameraView, cursor_px: Vec2) -> bool {
    let n = axis.try_normalize().unwrap_or(Vec3::Y);
    let r = camera.dp_scale_at(center, ROTATION_DISC_RADIUS_PX);
    near_ring_world(camera, cursor_px, center, n, r, 10.0)
}

/// Hit-test the 4 edge midpoint knobs of a 2D bounds rectangle (`0=-X, 1=+X, 2=-Y, 3=+Y`).
#[must_use]
pub fn hit_test_bounds_2d(bounds: Rect, camera: &GizmoCameraView, cursor_px: Vec2) -> Option<u8> {
    let c = bounds.center();
    let min = bounds.min();
    let max = bounds.max();
    let edges = [
        (0_u8, Vec2::new(min.x, c.y)),
        (1, Vec2::new(max.x, c.y)),
        (2, Vec2::new(c.x, min.y)),
        (3, Vec2::new(c.x, max.y)),
    ];
    let mut best: Option<(u8, f32)> = None;
    let threshold = camera.px(9.0);
    for (idx, pt) in edges {
        if let Some(sp) = camera.world_to_screen(pt.extend(0.0)) {
            let d = sp.distance(cursor_px);
            if d <= threshold && best.is_none_or(|(_, bd)| d < bd) {
                best = Some((idx, d));
            }
        }
    }
    best.map(|(idx, _)| idx)
}

/// Hit-test the 6 face midpoint knobs of a 3D AABB (`0=-X, 1=+X, 2=-Y, 3=+Y, 4=-Z, 5=+Z`).
#[must_use]
pub fn hit_test_bounds_3d(bounds: Aabb3D, camera: &GizmoCameraView, cursor_px: Vec2) -> Option<u8> {
    let c = bounds.center();
    let min = bounds.min;
    let max = bounds.max;
    let faces = [
        (0_u8, Vec3::new(min.x, c.y, c.z)),
        (1, Vec3::new(max.x, c.y, c.z)),
        (2, Vec3::new(c.x, min.y, c.z)),
        (3, Vec3::new(c.x, max.y, c.z)),
        (4, Vec3::new(c.x, c.y, min.z)),
        (5, Vec3::new(c.x, c.y, max.z)),
    ];
    let mut best: Option<(u8, f32)> = None;
    let threshold = camera.px(9.0);
    for (idx, pt) in faces {
        if let Some(sp) = camera.world_to_screen(pt) {
            let d = sp.distance(cursor_px);
            if d <= threshold && best.is_none_or(|(_, bd)| d < bd) {
                best = Some((idx, d));
            }
        }
    }
    best.map(|(idx, _)| idx)
}

/// Hit-test a 2D marker button.
#[must_use]
pub fn hit_test_button_2d(position: Vec2, size_px: f32, camera: &GizmoCameraView, cursor_px: Vec2) -> bool {
    near_world_point(camera, cursor_px, position.extend(0.0), marker_hit_radius(size_px))
}

/// Hit-test a 3D marker button.
#[must_use]
pub fn hit_test_button_3d(position: Vec3, size_px: f32, camera: &GizmoCameraView, cursor_px: Vec2) -> bool {
    near_world_point(camera, cursor_px, position, marker_hit_radius(size_px))
}

pub(crate) fn near_world_point(camera: &GizmoCameraView, cursor_px: Vec2, pos: Vec3, threshold_px: f32) -> bool {
    camera
        .world_to_screen(pos)
        .is_some_and(|sp| sp.distance(cursor_px) <= camera.px(threshold_px))
}

pub(crate) fn near_ring_world(
    camera: &GizmoCameraView,
    cursor_px: Vec2,
    center: Vec3,
    normal: Vec3,
    radius: f32,
    threshold_px: f32,
) -> bool {
    let Some(hit) = camera.project_onto_plane(cursor_px, center, normal) else {
        return false;
    };
    let ring_pt = center + (hit - center).try_normalize().unwrap_or(Vec3::X) * radius;
    near_world_point(camera, cursor_px, ring_pt, threshold_px)
}

fn marker_hit_radius(size_px: f32) -> f32 {
    (size_px * 0.6).max(8.0)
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
