use acacia_core::{Aabb3D, Color, Rect};
use glam::{Quat, Vec2, Vec3};

use crate::gizmos2d::Gizmos2D;
use crate::gizmos3d::Gizmos3D;
use crate::style::{GizmoDepthMode, GizmoGroup, GizmoMarkerShape};
use crate::transform_gizmo::{GizmoCameraView, TransformGizmoPalette};

/// Persistent pointer state driving immediate-mode [`Handles2D`] and [`Handles3D`] controls.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HandleState {
    pub hovered: Option<u64>,
    pub active: Option<u64>,
    pub cursor_px: Vec2,
    pub pressed: bool,
    pub just_pressed: bool,
    pub just_released: bool,
    pub drag_start_world: Vec3,
    pub drag_start_scalar: f32,
}

impl HandleState {
    /// Update frame pointer state ahead of handle evaluation.
    pub fn begin_frame(&mut self, cursor_px: Vec2, is_down: bool) {
        self.just_pressed = is_down && !self.pressed;
        self.just_released = !is_down && self.pressed;
        self.pressed = is_down;
        self.cursor_px = cursor_px;
        self.hovered = None;
    }

    /// Release active handle ownership at the end of frame evaluation if pointer was released.
    pub fn end_frame(&mut self) {
        if !self.pressed && self.just_released {
            self.active = None;
        }
    }
}

/// Shared camera + pointer bundle passed into immediate-mode handle helpers.
pub struct HandleInput<'a> {
    pub camera: &'a GizmoCameraView,
    pub state: &'a mut HandleState,
}

/// Output produced by an immediate-mode handle control in the current frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HandleChange<T> {
    pub value: T,
    pub changed: bool,
    pub started: bool,
    pub finished: bool,
}

impl<T> HandleChange<T> {
    /// Construct an unchanged handle output wrapping `value`.
    #[must_use]
    pub fn unchanged(value: T) -> Self {
        Self {
            value,
            changed: false,
            started: false,
            finished: false,
        }
    }
}

/// Immediate-mode interactive 3D editor handles built on [`Gizmos3D`] and [`GizmoCameraView`].
pub struct Handles3D;

impl Handles3D {
    /// Draw and evaluate a 3D single-axis linear slider handle.
    pub fn axis_slider(
        id: u64,
        gizmos: &mut Gizmos3D,
        input: &mut HandleInput<'_>,
        pos: Vec3,
        dir: Vec3,
        color: Color,
    ) -> HandleChange<Vec3> {
        let axis = dir.try_normalize().unwrap_or(Vec3::Y);
        let len = input.camera.dp_scale_at(pos, 72.0);
        let tip = pos + axis * len;
        let hovered = near_world_point(input.camera, input.state.cursor_px, tip, 11.0);
        let (started, is_active, finished) = update_handle_lifecycle(id, input.state, hovered);
        if started {
            input.state.drag_start_world = input.camera.project_onto_axis(input.state.cursor_px, pos, axis) - pos;
        }
        let mut next = pos;
        let mut changed = false;
        if is_active {
            let cur = input.camera.project_onto_axis(input.state.cursor_px, pos, axis);
            let delta_scalar = (cur - pos - input.state.drag_start_world).dot(axis);
            if delta_scalar.abs() > 1e-6 {
                next = pos + axis * delta_scalar;
                changed = true;
            }
        }
        let draw_color = handle_color(color, is_active, input.state.hovered == Some(id));
        let mut gizmos = gizmos.with_group(GizmoGroup::EDITOR_HANDLES);
        let mut gizmos = gizmos.with_depth_mode(GizmoDepthMode::Overlay);
        gizmos.arrow(next, next + axis * len, len * 0.20, draw_color);
        HandleChange {
            value: next,
            changed,
            started,
            finished,
        }
    }

    /// Draw and evaluate a 3D free-move screen-plane point handle.
    pub fn free_move(
        id: u64,
        gizmos: &mut Gizmos3D,
        input: &mut HandleInput<'_>,
        pos: Vec3,
        color: Color,
    ) -> HandleChange<Vec3> {
        let hovered = near_world_point(input.camera, input.state.cursor_px, pos, 11.0);
        let (started, is_active, finished) = update_handle_lifecycle(id, input.state, hovered);
        let plane_n = input.camera.forward;
        if started {
            input.state.drag_start_world = input
                .camera
                .project_onto_plane(input.state.cursor_px, pos, plane_n)
                .unwrap_or(pos);
        }
        let mut next = pos;
        let mut changed = false;
        if is_active
            && let Some(hit) =
                input
                    .camera
                    .project_onto_plane(input.state.cursor_px, input.state.drag_start_world, plane_n)
        {
            let delta = hit - input.state.drag_start_world;
            if delta.length_squared() > 1e-8 {
                next = pos + delta;
                input.state.drag_start_world = hit;
                changed = true;
            }
        }
        let draw_color = handle_color(color, is_active, input.state.hovered == Some(id));
        let mut gizmos = gizmos.with_group(GizmoGroup::EDITOR_HANDLES);
        let mut gizmos = gizmos.with_depth_mode(GizmoDepthMode::Overlay);
        gizmos.marker(next, input.camera.px(10.0), GizmoMarkerShape::Diamond, draw_color);
        HandleChange {
            value: next,
            changed,
            started,
            finished,
        }
    }

    /// Draw and evaluate a 3D spherical radius handle returning the edited radius (`>= 0.01`).
    pub fn radius_handle(
        id: u64,
        gizmos: &mut Gizmos3D,
        input: &mut HandleInput<'_>,
        center: Vec3,
        radius: f32,
        axis: Vec3,
        color: Color,
    ) -> HandleChange<f32> {
        let dir = axis.try_normalize().unwrap_or(Vec3::X);
        let handle_pt = center + dir * radius.max(0.01);
        let hovered = near_world_point(input.camera, input.state.cursor_px, handle_pt, 10.0);
        let (started, is_active, finished) = update_handle_lifecycle(id, input.state, hovered);
        let mut next = radius.max(0.01);
        let mut changed = false;
        if is_active {
            let proj = input.camera.project_onto_axis(input.state.cursor_px, center, dir);
            let candidate = (proj - center).dot(dir).max(0.01);
            if (candidate - next).abs() > 1e-5 {
                next = candidate;
                changed = true;
            }
        }
        let draw_color = handle_color(color, is_active, input.state.hovered == Some(id));
        let mut gizmos = gizmos.with_group(GizmoGroup::EDITOR_HANDLES);
        gizmos.wire_sphere(center, next, color);
        gizmos.marker(
            center + dir * next,
            input.camera.px(9.0),
            GizmoMarkerShape::Square,
            draw_color,
        );
        HandleChange {
            value: next,
            changed,
            started,
            finished,
        }
    }

    /// Draw and evaluate a 3D rotation disc about `axis`.
    pub fn rotation_disc(
        id: u64,
        gizmos: &mut Gizmos3D,
        input: &mut HandleInput<'_>,
        center: Vec3,
        axis: Vec3,
        rotation: Quat,
        color: Color,
    ) -> HandleChange<Quat> {
        let n = axis.try_normalize().unwrap_or(Vec3::Y);
        let r = input.camera.dp_scale_at(center, 78.0);
        let hovered = near_ring_world(input.camera, input.state.cursor_px, center, n, r, 10.0);
        let (started, is_active, finished) = update_handle_lifecycle(id, input.state, hovered);
        let helper = if n.y.abs() < 0.99 { Vec3::Y } else { Vec3::X };
        let u = helper.cross(n).normalize();
        let v = n.cross(u).normalize();
        let angle_at = |px: Vec2| -> Option<f32> {
            let p = input.camera.project_onto_plane(px, center, n)? - center;
            Some(p.dot(v).atan2(p.dot(u)))
        };
        if started {
            input.state.drag_start_scalar = angle_at(input.state.cursor_px).unwrap_or(0.0);
        }
        let mut next = rotation;
        let mut changed = false;
        if is_active && let Some(cur) = angle_at(input.state.cursor_px) {
            let delta = cur - input.state.drag_start_scalar;
            if delta.abs() > 1e-5 {
                next = (Quat::from_axis_angle(n, delta) * rotation).normalize();
                input.state.drag_start_scalar = cur;
                changed = true;
            }
        }
        let draw_color = handle_color(color, is_active, input.state.hovered == Some(id));
        let mut gizmos = gizmos.with_group(GizmoGroup::EDITOR_HANDLES);
        let mut gizmos = gizmos.with_depth_mode(GizmoDepthMode::Overlay);
        gizmos.circle(center, n, r, draw_color);
        HandleChange {
            value: next,
            changed,
            started,
            finished,
        }
    }

    /// Draw and evaluate a 3D AABB bounds face-handle box (uses base `id..id+6`).
    pub fn bounds_handle(
        id: u64,
        gizmos: &mut Gizmos3D,
        input: &mut HandleInput<'_>,
        bounds: Aabb3D,
        color: Color,
    ) -> HandleChange<Aabb3D> {
        let mut gizmos = gizmos.with_group(GizmoGroup::EDITOR_HANDLES);
        gizmos.aabb(bounds, color);
        let center = bounds.center();
        let mut min = bounds.min;
        let mut max = bounds.max;
        let mut changed = false;
        let mut started = false;
        let mut finished = false;
        let faces = [
            (0_u64, Vec3::NEG_X, Vec3::new(min.x, center.y, center.z)),
            (1, Vec3::X, Vec3::new(max.x, center.y, center.z)),
            (2, Vec3::NEG_Y, Vec3::new(center.x, min.y, center.z)),
            (3, Vec3::Y, Vec3::new(center.x, max.y, center.z)),
            (4, Vec3::NEG_Z, Vec3::new(center.x, center.y, min.z)),
            (5, Vec3::Z, Vec3::new(center.x, center.y, max.z)),
        ];
        for (idx, normal, pt) in faces {
            let sub_id = id.wrapping_add(idx);
            let hovered = near_world_point(input.camera, input.state.cursor_px, pt, 9.0);
            let (s, act, fin) = update_handle_lifecycle(sub_id, input.state, hovered);
            started |= s;
            finished |= fin;
            let dc = handle_color(color, act, input.state.hovered == Some(sub_id));
            gizmos.marker(pt, input.camera.px(8.0), GizmoMarkerShape::Square, dc);
            if act {
                let proj = input.camera.project_onto_axis(input.state.cursor_px, center, normal);
                let val = (proj - center).dot(normal.abs());
                match idx {
                    0 => min.x = val.min(max.x - 0.01),
                    1 => max.x = val.max(min.x + 0.01),
                    2 => min.y = val.min(max.y - 0.01),
                    3 => max.y = val.max(min.y + 0.01),
                    4 => min.z = val.min(max.z - 0.01),
                    _ => max.z = val.max(min.z + 0.01),
                }
                changed = true;
            }
        }
        HandleChange {
            value: Aabb3D::new(min, max),
            changed,
            started,
            finished,
        }
    }

    /// Clickable 3D marker button returning `true` when clicked.
    pub fn button(
        id: u64,
        gizmos: &mut Gizmos3D,
        input: &mut HandleInput<'_>,
        pos: Vec3,
        size_px: f32,
        shape: GizmoMarkerShape,
        color: Color,
    ) -> bool {
        let hovered = near_world_point(input.camera, input.state.cursor_px, pos, (size_px * 0.6).max(8.0));
        let (_, is_active, finished) = update_handle_lifecycle(id, input.state, hovered);
        let draw_color = handle_color(color, is_active, input.state.hovered == Some(id));
        let mut gizmos = gizmos.with_group(GizmoGroup::EDITOR_HANDLES);
        let mut gizmos = gizmos.with_depth_mode(GizmoDepthMode::Overlay);
        gizmos.marker(pos, input.camera.px(size_px), shape, draw_color);
        finished && hovered
    }
}

/// Immediate-mode interactive 2D editor handles built on [`Gizmos2D`] and [`GizmoCameraView`].
pub struct Handles2D;

impl Handles2D {
    /// Draw and evaluate a 2D free-move point handle.
    pub fn free_move(
        id: u64,
        gizmos: &mut Gizmos2D,
        input: &mut HandleInput<'_>,
        pos: Vec2,
        color: Color,
    ) -> HandleChange<Vec2> {
        let hovered = near_world_point(input.camera, input.state.cursor_px, pos.extend(0.0), 11.0);
        let (started, is_active, finished) = update_handle_lifecycle(id, input.state, hovered);
        let mut next = pos;
        let mut changed = false;
        if is_active
            && let Some(hit) = input
                .camera
                .project_onto_plane(input.state.cursor_px, Vec3::ZERO, Vec3::Z)
        {
            let p2 = hit.truncate();
            if p2.distance_squared(next) > 1e-8 {
                next = p2;
                changed = true;
            }
        }
        let draw_color = handle_color(color, is_active, input.state.hovered == Some(id));
        let mut gizmos = gizmos.with_group(GizmoGroup::EDITOR_HANDLES);
        gizmos.marker(next, input.camera.px(10.0), GizmoMarkerShape::Diamond, draw_color);
        HandleChange {
            value: next,
            changed,
            started,
            finished,
        }
    }

    /// Draw and evaluate a 2D radial distance handle.
    pub fn radius_handle(
        id: u64,
        gizmos: &mut Gizmos2D,
        input: &mut HandleInput<'_>,
        center: Vec2,
        radius: f32,
        color: Color,
    ) -> HandleChange<f32> {
        let knob = center + Vec2::X * radius.max(0.01);
        let hovered = near_world_point(input.camera, input.state.cursor_px, knob.extend(0.0), 10.0);
        let (started, is_active, finished) = update_handle_lifecycle(id, input.state, hovered);
        let mut next = radius.max(0.01);
        let mut changed = false;
        if is_active
            && let Some(hit) = input
                .camera
                .project_onto_plane(input.state.cursor_px, Vec3::ZERO, Vec3::Z)
        {
            let candidate = hit.truncate().distance(center).max(0.01);
            if (candidate - next).abs() > 1e-5 {
                next = candidate;
                changed = true;
            }
        }
        let draw_color = handle_color(color, is_active, input.state.hovered == Some(id));
        let mut gizmos = gizmos.with_group(GizmoGroup::EDITOR_HANDLES);
        gizmos.circle(center, next, color);
        gizmos.marker(
            center + Vec2::X * next,
            input.camera.px(9.0),
            GizmoMarkerShape::Square,
            draw_color,
        );
        HandleChange {
            value: next,
            changed,
            started,
            finished,
        }
    }

    /// Draw and evaluate a 2D AABB bounds rectangle with 4 edge midpoint handles (`id..id+4`).
    pub fn bounds_handle(
        id: u64,
        gizmos: &mut Gizmos2D,
        input: &mut HandleInput<'_>,
        bounds: Rect,
        color: Color,
    ) -> HandleChange<Rect> {
        let mut gizmos = gizmos.with_group(GizmoGroup::EDITOR_HANDLES);
        gizmos.aabb(bounds, color);
        let c = bounds.center();
        let mut min = bounds.min();
        let mut max = bounds.max();
        let mut changed = false;
        let mut started = false;
        let mut finished = false;
        let edges = [
            (0_u64, Vec2::new(min.x, c.y)),
            (1, Vec2::new(max.x, c.y)),
            (2, Vec2::new(c.x, min.y)),
            (3, Vec2::new(c.x, max.y)),
        ];
        for (idx, pt) in edges {
            let sub_id = id.wrapping_add(idx);
            let hovered = near_world_point(input.camera, input.state.cursor_px, pt.extend(0.0), 9.0);
            let (s, act, fin) = update_handle_lifecycle(sub_id, input.state, hovered);
            started |= s;
            finished |= fin;
            let dc = handle_color(color, act, input.state.hovered == Some(sub_id));
            gizmos.marker(pt, input.camera.px(8.0), GizmoMarkerShape::Square, dc);
            if act
                && let Some(hit) = input
                    .camera
                    .project_onto_plane(input.state.cursor_px, Vec3::ZERO, Vec3::Z)
            {
                match idx {
                    0 => min.x = hit.x.min(max.x - 0.01),
                    1 => max.x = hit.x.max(min.x + 0.01),
                    2 => min.y = hit.y.min(max.y - 0.01),
                    _ => max.y = hit.y.max(min.y + 0.01),
                }
                changed = true;
            }
        }
        HandleChange {
            value: Rect::from_min_max(min, max),
            changed,
            started,
            finished,
        }
    }

    /// Clickable 2D marker button returning `true` when clicked.
    pub fn button(
        id: u64,
        gizmos: &mut Gizmos2D,
        input: &mut HandleInput<'_>,
        pos: Vec2,
        size_px: f32,
        shape: GizmoMarkerShape,
        color: Color,
    ) -> bool {
        let hovered = near_world_point(
            input.camera,
            input.state.cursor_px,
            pos.extend(0.0),
            (size_px * 0.6).max(8.0),
        );
        let (_, is_active, finished) = update_handle_lifecycle(id, input.state, hovered);
        let draw_color = handle_color(color, is_active, input.state.hovered == Some(id));
        let mut gizmos = gizmos.with_group(GizmoGroup::EDITOR_HANDLES);
        gizmos.marker(pos, input.camera.px(size_px), shape, draw_color);
        finished && hovered
    }
}

fn near_world_point(camera: &GizmoCameraView, cursor_px: Vec2, pos: Vec3, threshold_px: f32) -> bool {
    camera
        .world_to_screen(pos)
        .is_some_and(|sp| sp.distance(cursor_px) <= camera.px(threshold_px))
}

fn near_ring_world(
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

fn update_handle_lifecycle(id: u64, state: &mut HandleState, hovered: bool) -> (bool, bool, bool) {
    if hovered && state.active.is_none() {
        state.hovered = Some(id);
    }
    let mut started = false;
    if hovered && state.just_pressed && state.active.is_none() {
        state.active = Some(id);
        started = true;
    }
    let is_active = state.active == Some(id);
    let finished = is_active && state.just_released;
    (started, is_active, finished)
}

/// A handle's color: the palette's active color while dragged, `base` as
/// the palette hovers it under the pointer, otherwise `base`.
fn handle_color(base: Color, active: bool, hovered: bool) -> Color {
    let palette = TransformGizmoPalette::default();
    if active {
        palette.active
    } else if hovered {
        palette.hovered(base)
    } else {
        base
    }
}
