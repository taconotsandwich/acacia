use acacia_core::engine::{ToGlam, ToScript};
mod drag;
mod draw;
mod transform_drag;

use acacia_core::{Aabb3D, Color, GizmoTool, NodePose3D, Rect, TransformSpace, Vector3};
use glam::{Quat, Vec2, Vec3};

pub use drag::{
    AxisSliderDrag, Bounds2DDrag, Bounds3DDrag, FreeMove2DDrag, FreeMove3DDrag, Radius2DDrag, Radius3DDrag,
    RotationDiscDrag, hit_test_axis_slider, hit_test_bounds_2d, hit_test_bounds_3d, hit_test_button_2d,
    hit_test_button_3d, hit_test_free_move_2d, hit_test_free_move_3d, hit_test_position, hit_test_radius_2d,
    hit_test_radius_3d, hit_test_rotation, hit_test_rotation_disc, hit_test_scale,
};
pub use draw::{
    HandleVisual, draw_axis_slider, draw_bounds_2d, draw_bounds_3d, draw_button_2d, draw_button_3d, draw_free_move_2d,
    draw_free_move_3d, draw_position_handle, draw_radius_2d, draw_radius_3d, draw_rotation_disc, draw_rotation_handle,
    draw_scale_handle,
};
pub use transform_drag::TransformDrag;

use crate::gizmos2d::Gizmos2D;
use crate::gizmos3d::Gizmos3D;
use crate::style::GizmoMarkerShape;
use crate::transform_gizmo::{GizmoCameraView, GizmoSnapSpec, TransformGizmoPalette, TransformGizmoPart};

/// Active start-anchored drag session stored inside [`HandleState`].
#[derive(Clone, Copy, Debug, PartialEq)]
enum ImmediateDrag {
    Transform(TransformDrag),
    AxisSlider(AxisSliderDrag),
    FreeMove2D(FreeMove2DDrag),
    FreeMove3D(FreeMove3DDrag),
    Radius2D(Radius2DDrag),
    Radius3D(Radius3DDrag),
    RotationDisc(RotationDiscDrag),
    Bounds2D(Bounds2DDrag),
    Bounds3D(Bounds3DDrag),
}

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
    pub snap: GizmoSnapSpec,
    pub pixel_grid_snap_2d: bool,
    hovered_part: TransformGizmoPart,
    active_part: TransformGizmoPart,
    drag_delta_angle: f32,
    drag: Option<ImmediateDrag>,
}

impl HandleState {
    /// Update frame pointer state ahead of handle evaluation.
    pub fn begin_frame(&mut self, cursor_px: Vec2, is_down: bool) {
        self.just_pressed = is_down && !self.pressed;
        self.just_released = !is_down && self.pressed;
        self.pressed = is_down;
        self.cursor_px = cursor_px;
        self.hovered = None;
        self.hovered_part = TransformGizmoPart::None;
    }

    /// Release active handle ownership at the end of frame evaluation if pointer was released.
    pub fn end_frame(&mut self) {
        if !self.pressed && self.just_released {
            self.active = None;
            self.active_part = TransformGizmoPart::None;
            self.drag_delta_angle = 0.0;
            self.drag = None;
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
    /// Draw and evaluate a 3D translation triad handle reusing the transform gizmo math.
    pub fn position_handle(
        id: u64,
        gizmos: &mut Gizmos3D,
        input: &mut HandleInput<'_>,
        pos: Vec3,
        rotation: Quat,
    ) -> HandleChange<Vec3> {
        let hit = hit_test_position(pos, rotation, input.camera, input.state.cursor_px);
        let (started, is_active, finished) = update_transform_lifecycle(id, input.state, hit);
        if started && let Some(part) = hit {
            let start_pose = NodePose3D::new(pos.to_script(), rotation.normalize().to_script(), Vector3::ONE);
            input.state.drag = TransformDrag::begin(
                GizmoTool::Move,
                part,
                TransformSpace::Local,
                input.state.snap,
                input.state.pixel_grid_snap_2d,
                input.state.cursor_px,
                start_pose,
                pos,
                input.camera,
            )
            .map(ImmediateDrag::Transform);
        }
        let mut next = pos;
        let mut changed = false;
        let mut start_pose = None;
        if is_active && let Some(ImmediateDrag::Transform(drag)) = input.state.drag {
            start_pose = Some(drag.start_pose());
            if let Some((pose, _)) = drag.evaluate(input.state.cursor_px, input.camera)
                && !pose.position.to_glam().abs_diff_eq(pos, 1e-6)
            {
                next = pose.position.to_glam();
                changed = true;
            }
        }
        let visual = transform_visual(id, input.state, is_active, start_pose, 0.0);
        draw_position_handle(
            gizmos,
            next,
            rotation,
            input.camera,
            &TransformGizmoPalette::default(),
            visual,
        );
        HandleChange {
            value: next,
            changed,
            started,
            finished,
        }
    }

    /// Draw and evaluate a 3D rotation triad handle reusing the transform gizmo math.
    pub fn rotation_handle(
        id: u64,
        gizmos: &mut Gizmos3D,
        input: &mut HandleInput<'_>,
        pos: Vec3,
        rotation: Quat,
    ) -> HandleChange<Quat> {
        let hit = hit_test_rotation(pos, rotation, input.camera, input.state.cursor_px);
        let (started, is_active, finished) = update_transform_lifecycle(id, input.state, hit);
        if started && let Some(part) = hit {
            let start_pose = NodePose3D::new(pos.to_script(), rotation.normalize().to_script(), Vector3::ONE);
            input.state.drag = TransformDrag::begin(
                GizmoTool::Rotate,
                part,
                TransformSpace::Local,
                input.state.snap,
                false,
                input.state.cursor_px,
                start_pose,
                pos,
                input.camera,
            )
            .map(ImmediateDrag::Transform);
        }
        let mut next = rotation.normalize();
        let mut changed = false;
        let mut start_pose = None;
        let mut delta_angle = 0.0;
        if is_active && let Some(ImmediateDrag::Transform(drag)) = input.state.drag {
            start_pose = Some(drag.start_pose());
            if let Some((pose, angle)) = drag.evaluate(input.state.cursor_px, input.camera) {
                delta_angle = angle;
                input.state.drag_delta_angle = angle;
                if !pose.rotation.to_glam().abs_diff_eq(next, 1e-6) {
                    next = pose.rotation.to_glam();
                    changed = true;
                }
            }
        }
        let visual = transform_visual(id, input.state, is_active, start_pose, delta_angle);
        draw_rotation_handle(
            gizmos,
            pos,
            next,
            input.camera,
            &TransformGizmoPalette::default(),
            visual,
        );
        HandleChange {
            value: next,
            changed,
            started,
            finished,
        }
    }

    /// Draw and evaluate a 3D scale triad handle reusing the transform gizmo math.
    pub fn scale_handle(
        id: u64,
        gizmos: &mut Gizmos3D,
        input: &mut HandleInput<'_>,
        pos: Vec3,
        rotation: Quat,
        scale: Vec3,
    ) -> HandleChange<Vec3> {
        let hit = hit_test_scale(pos, rotation, input.camera, input.state.cursor_px);
        let (started, is_active, finished) = update_transform_lifecycle(id, input.state, hit);
        if started && let Some(part) = hit {
            let start_pose = NodePose3D::new(pos.to_script(), rotation.normalize().to_script(), scale.to_script());
            input.state.drag = TransformDrag::begin(
                GizmoTool::Scale,
                part,
                TransformSpace::Local,
                input.state.snap,
                false,
                input.state.cursor_px,
                start_pose,
                pos,
                input.camera,
            )
            .map(ImmediateDrag::Transform);
        }
        let mut next = scale;
        let mut changed = false;
        let mut start_pose = None;
        if is_active && let Some(ImmediateDrag::Transform(drag)) = input.state.drag {
            start_pose = Some(drag.start_pose());
            if let Some((pose, _)) = drag.evaluate(input.state.cursor_px, input.camera)
                && !pose.scale.to_glam().abs_diff_eq(scale, 1e-6)
            {
                next = pose.scale.to_glam();
                changed = true;
            }
        }
        let visual = transform_visual(id, input.state, is_active, start_pose, 0.0);
        draw_scale_handle(
            gizmos,
            pos,
            rotation,
            next,
            input.camera,
            &TransformGizmoPalette::default(),
            visual,
        );
        HandleChange {
            value: next,
            changed,
            started,
            finished,
        }
    }

    /// Draw and evaluate a 3D single-axis linear slider handle.
    pub fn axis_slider(
        id: u64,
        gizmos: &mut Gizmos3D,
        input: &mut HandleInput<'_>,
        pos: Vec3,
        dir: Vec3,
        color: Color,
    ) -> HandleChange<Vec3> {
        let hovered = hit_test_axis_slider(pos, dir, input.camera, input.state.cursor_px);
        let (started, is_active, finished) = update_handle_lifecycle(id, input.state, hovered);
        if started {
            let drag = AxisSliderDrag::begin(pos, dir, input.state.cursor_px, input.camera);
            input.state.drag = Some(ImmediateDrag::AxisSlider(drag));
        }
        let mut next = pos;
        let mut changed = false;
        if is_active && let Some(ImmediateDrag::AxisSlider(drag)) = input.state.drag {
            let candidate = drag.evaluate(input.state.cursor_px, input.camera, input.state.snap);
            if !candidate.abs_diff_eq(pos, 1e-6) {
                next = candidate;
                changed = true;
            }
        }
        let visual = single_visual(id, input.state, is_active);
        draw_axis_slider(
            gizmos,
            next,
            dir,
            Some(color),
            input.camera,
            &TransformGizmoPalette::default(),
            visual,
        );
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
        let hovered = hit_test_free_move_3d(pos, 10.0, input.camera, input.state.cursor_px);
        let (started, is_active, finished) = update_handle_lifecycle(id, input.state, hovered);
        if started {
            input.state.drag =
                FreeMove3DDrag::begin(pos, input.state.cursor_px, input.camera).map(ImmediateDrag::FreeMove3D);
        }
        let mut next = pos;
        let mut changed = false;
        if is_active
            && let Some(ImmediateDrag::FreeMove3D(drag)) = input.state.drag
            && let Some(candidate) = drag.evaluate(input.state.cursor_px, input.camera, input.state.snap)
            && candidate.distance_squared(pos) > 1e-8
        {
            next = candidate;
            changed = true;
        }
        let visual = single_visual(id, input.state, is_active);
        draw_free_move_3d(
            gizmos,
            next,
            10.0,
            GizmoMarkerShape::Diamond,
            Some(color),
            input.camera,
            &TransformGizmoPalette::default(),
            visual,
        );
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
        let hovered = hit_test_radius_3d(center, radius, axis, input.camera, input.state.cursor_px);
        let (started, is_active, finished) = update_handle_lifecycle(id, input.state, hovered);
        if started {
            let drag = Radius3DDrag::begin(center, radius, axis, input.state.cursor_px, input.camera);
            input.state.drag = Some(ImmediateDrag::Radius3D(drag));
        }
        let mut next = radius.max(0.01);
        let mut changed = false;
        if is_active && let Some(ImmediateDrag::Radius3D(drag)) = input.state.drag {
            let candidate = drag.evaluate(input.state.cursor_px, input.camera, input.state.snap);
            if (candidate - next).abs() > 1e-5 {
                next = candidate;
                changed = true;
            }
        }
        let visual = single_visual(id, input.state, is_active);
        draw_radius_3d(
            gizmos,
            center,
            next,
            axis,
            Some(color),
            input.camera,
            &TransformGizmoPalette::default(),
            visual,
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
        let hovered = hit_test_rotation_disc(center, axis, input.camera, input.state.cursor_px);
        let (started, is_active, finished) = update_handle_lifecycle(id, input.state, hovered);
        if started {
            input.state.drag = RotationDiscDrag::begin(center, axis, rotation, input.state.cursor_px, input.camera)
                .map(ImmediateDrag::RotationDisc);
        }
        let mut next = rotation;
        let mut changed = false;
        if is_active
            && let Some(ImmediateDrag::RotationDisc(drag)) = input.state.drag
            && let Some((candidate, delta)) = drag.evaluate(input.state.cursor_px, input.camera, input.state.snap)
            && delta.abs() > 1e-5
        {
            next = candidate;
            changed = true;
        }
        let visual = single_visual(id, input.state, is_active);
        draw_rotation_disc(
            gizmos,
            center,
            axis,
            Some(color),
            input.camera,
            &TransformGizmoPalette::default(),
            visual,
        );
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
        let hit_face = hit_test_bounds_3d(bounds, input.camera, input.state.cursor_px);
        let mut next = bounds;
        let mut changed = false;
        let mut started = false;
        let mut finished = false;
        let mut active_face = None;
        let mut hovered_face = None;
        for idx in 0_u8..6 {
            let sub_id = id.wrapping_add(u64::from(idx));
            let hovered = hit_face == Some(idx);
            let (s, act, fin) = update_handle_lifecycle(sub_id, input.state, hovered);
            started |= s;
            finished |= fin;
            if s {
                let drag = Bounds3DDrag::begin(bounds, idx, input.state.cursor_px, input.camera);
                input.state.drag = Some(ImmediateDrag::Bounds3D(drag));
            }
            if input.state.hovered == Some(sub_id) {
                hovered_face = Some(idx);
            }
            if act {
                active_face = Some(idx);
                if let Some(ImmediateDrag::Bounds3D(drag)) = input.state.drag {
                    next = drag.evaluate(input.state.cursor_px, input.camera, input.state.snap);
                    changed = true;
                }
            }
        }
        let visual = HandleVisual {
            hovered: hovered_face.is_some(),
            active: active_face.is_some(),
            hovered_face,
            active_face,
            ..Default::default()
        };
        draw_bounds_3d(
            gizmos,
            next,
            Some(color),
            input.camera,
            &TransformGizmoPalette::default(),
            visual,
        );
        HandleChange {
            value: next,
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
        let hovered = hit_test_button_3d(pos, size_px, input.camera, input.state.cursor_px);
        let (_, is_active, finished) = update_handle_lifecycle(id, input.state, hovered);
        let visual = single_visual(id, input.state, is_active);
        draw_button_3d(
            gizmos,
            pos,
            size_px,
            shape,
            Some(color),
            input.camera,
            &TransformGizmoPalette::default(),
            visual,
        );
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
        let hovered = hit_test_free_move_2d(pos, 10.0, input.camera, input.state.cursor_px);
        let (started, is_active, finished) = update_handle_lifecycle(id, input.state, hovered);
        if started {
            input.state.drag =
                FreeMove2DDrag::begin(pos, input.state.cursor_px, input.camera).map(ImmediateDrag::FreeMove2D);
        }
        let mut next = pos;
        let mut changed = false;
        if is_active
            && let Some(ImmediateDrag::FreeMove2D(drag)) = input.state.drag
            && let Some(candidate) = drag.evaluate(
                input.state.cursor_px,
                input.camera,
                input.state.snap,
                input.state.pixel_grid_snap_2d,
            )
            && candidate.distance_squared(pos) > 1e-8
        {
            next = candidate;
            changed = true;
        }
        let visual = single_visual(id, input.state, is_active);
        draw_free_move_2d(
            gizmos,
            next,
            10.0,
            GizmoMarkerShape::Diamond,
            Some(color),
            input.camera,
            &TransformGizmoPalette::default(),
            visual,
        );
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
        let hovered = hit_test_radius_2d(center, radius, input.camera, input.state.cursor_px);
        let (started, is_active, finished) = update_handle_lifecycle(id, input.state, hovered);
        if started {
            input.state.drag =
                Radius2DDrag::begin(center, radius, input.state.cursor_px, input.camera).map(ImmediateDrag::Radius2D);
        }
        let mut next = radius.max(0.01);
        let mut changed = false;
        if is_active
            && let Some(ImmediateDrag::Radius2D(drag)) = input.state.drag
            && let Some(candidate) = drag.evaluate(input.state.cursor_px, input.camera, input.state.snap)
            && (candidate - next).abs() > 1e-5
        {
            next = candidate;
            changed = true;
        }
        let visual = single_visual(id, input.state, is_active);
        draw_radius_2d(
            gizmos,
            center,
            next,
            Some(color),
            input.camera,
            &TransformGizmoPalette::default(),
            visual,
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
        let hit_edge = hit_test_bounds_2d(bounds, input.camera, input.state.cursor_px);
        let mut next = bounds;
        let mut changed = false;
        let mut started = false;
        let mut finished = false;
        let mut active_face = None;
        let mut hovered_face = None;
        for idx in 0_u8..4 {
            let sub_id = id.wrapping_add(u64::from(idx));
            let hovered = hit_edge == Some(idx);
            let (s, act, fin) = update_handle_lifecycle(sub_id, input.state, hovered);
            started |= s;
            finished |= fin;
            if s {
                input.state.drag =
                    Bounds2DDrag::begin(bounds, idx, input.state.cursor_px, input.camera).map(ImmediateDrag::Bounds2D);
            }
            if input.state.hovered == Some(sub_id) {
                hovered_face = Some(idx);
            }
            if act {
                active_face = Some(idx);
                if let Some(ImmediateDrag::Bounds2D(drag)) = input.state.drag
                    && let Some(candidate) = drag.evaluate(
                        input.state.cursor_px,
                        input.camera,
                        input.state.snap,
                        input.state.pixel_grid_snap_2d,
                    )
                {
                    next = candidate;
                    changed = true;
                }
            }
        }
        let visual = HandleVisual {
            hovered: hovered_face.is_some(),
            active: active_face.is_some(),
            hovered_face,
            active_face,
            ..Default::default()
        };
        draw_bounds_2d(
            gizmos,
            next,
            Some(color),
            input.camera,
            &TransformGizmoPalette::default(),
            visual,
        );
        HandleChange {
            value: next,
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
        let hovered = hit_test_button_2d(pos, size_px, input.camera, input.state.cursor_px);
        let (_, is_active, finished) = update_handle_lifecycle(id, input.state, hovered);
        let visual = single_visual(id, input.state, is_active);
        draw_button_2d(
            gizmos,
            pos,
            size_px,
            shape,
            Some(color),
            input.camera,
            &TransformGizmoPalette::default(),
            visual,
        );
        finished && hovered
    }
}

fn update_handle_lifecycle(id: u64, state: &mut HandleState, hovered: bool) -> (bool, bool, bool) {
    if hovered && state.active.is_none() {
        state.hovered = Some(id);
    }
    let mut started = false;
    if hovered && state.just_pressed && state.active.is_none() {
        state.active = Some(id);
        state.hovered = Some(id);
        started = true;
    }
    let is_active = state.active == Some(id);
    let finished = is_active && state.just_released;
    (started, is_active, finished)
}

fn update_transform_lifecycle(id: u64, state: &mut HandleState, hit: Option<TransformGizmoPart>) -> (bool, bool, bool) {
    if let Some(part) = hit
        && state.active.is_none()
    {
        state.hovered = Some(id);
        state.hovered_part = part;
    }
    let mut started = false;
    if let Some(part) = hit
        && state.just_pressed
        && state.active.is_none()
    {
        state.active = Some(id);
        state.active_part = part;
        state.hovered = Some(id);
        state.hovered_part = part;
        started = true;
    }
    let is_active = state.active == Some(id);
    let finished = is_active && state.just_released;
    (started, is_active, finished)
}

fn single_visual(id: u64, state: &HandleState, is_active: bool) -> HandleVisual {
    HandleVisual {
        hovered: state.hovered == Some(id),
        active: is_active,
        ..Default::default()
    }
}

fn transform_visual(
    id: u64,
    state: &HandleState,
    is_active: bool,
    drag_start_pose: Option<NodePose3D>,
    drag_delta_angle: f32,
) -> HandleVisual {
    HandleVisual {
        hovered: state.hovered == Some(id),
        active: is_active,
        hovered_part: if state.hovered == Some(id) {
            state.hovered_part
        } else {
            TransformGizmoPart::None
        },
        active_part: if is_active {
            state.active_part
        } else {
            TransformGizmoPart::None
        },
        drag_start_pose,
        drag_delta_angle,
        ..Default::default()
    }
}
