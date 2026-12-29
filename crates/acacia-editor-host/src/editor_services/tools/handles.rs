use std::collections::HashSet;
use std::rc::Rc;

use acacia_core::{Aabb3D, GizmoTool, NodePose3D, Rect, TransformSpace};
use acacia_editor::session::AbortableOperationScope;
use acacia_editor_protocol::viewport::{
    ToolHandle, ToolHandleEvent, ToolHandleKind, ToolHandlePhase, ToolHandleValue, ToolModifiers, validate_tool_handles,
};
use acacia_gizmos::handles::{
    AxisSliderDrag, Bounds2DDrag, Bounds3DDrag, FreeMove2DDrag, FreeMove3DDrag, Radius2DDrag, Radius3DDrag,
    RotationDiscDrag, TransformDrag, hit_test_axis_slider, hit_test_bounds_2d, hit_test_bounds_3d, hit_test_button_2d,
    hit_test_button_3d, hit_test_free_move_2d, hit_test_free_move_3d, hit_test_position, hit_test_radius_2d,
    hit_test_radius_3d, hit_test_rotation, hit_test_rotation_disc, hit_test_scale,
};
use acacia_gizmos::{GizmoCameraView, GizmoSnapSpec, TransformGizmoPart};
use glam::{Quat, Vec2, Vec3};

use super::EditorServices;
use crate::render_coordinator::VIEWPORT_SINGLE_FRAME_REQUEST;
use crate::viewport_input::{WorldPointer, WorldPointerPhase};
use crate::world_view::ToolHandleOverlayVisual;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HandleHit {
    Single,
    Transform(TransformGizmoPart),
    BoundsFace(u8),
}

#[derive(Clone, Copy, Debug)]
enum ActiveDragKind {
    Position(TransformDrag),
    Rotation(TransformDrag),
    Scale(TransformDrag),
    AxisSlider(AxisSliderDrag),
    FreeMove2D(FreeMove2DDrag),
    FreeMove3D(FreeMove3DDrag),
    Radius2D(Radius2DDrag),
    Radius3D(Radius3DDrag),
    RotationDisc(RotationDiscDrag),
    Bounds2D(Bounds2DDrag),
    Bounds3D(Bounds3DDrag),
    Button2D { position: Vec2, size_px: f32 },
    Button3D { position: Vec3, size_px: f32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct HoveredHandle {
    id: u64,
    part: TransformGizmoPart,
    face: Option<u8>,
}

struct ActiveHandleDrag {
    tool_id: String,
    id: u64,
    is_2d: bool,
    kind_discriminant: u8,
    snap: bool,
    start_value: ToolHandleValue,
    last_value: ToolHandleValue,
    drag: ActiveDragKind,
    part: TransformGizmoPart,
    face: Option<u8>,
    start_pose: Option<NodePose3D>,
    delta_angle: f32,
    scope: Option<AbortableOperationScope>,
}

impl ActiveHandleDrag {
    fn is_button(&self) -> bool {
        matches!(
            self.drag,
            ActiveDragKind::Button2D { .. } | ActiveDragKind::Button3D { .. }
        )
    }
}

#[derive(Default)]
pub(super) struct ToolHandleState {
    declared: Vec<ToolHandle>,
    drawn_for_active: bool,
    hovered: Option<HoveredHandle>,
    active: Option<ActiveHandleDrag>,
    pending_cancel: Option<(String, ToolHandleEvent)>,
}

impl ToolHandleState {
    pub(super) fn declared(&self) -> &[ToolHandle] {
        &self.declared
    }

    pub(super) fn drawn_for_active(&self) -> bool {
        self.drawn_for_active
    }

    pub(super) fn mark_drawn(&mut self) {
        self.drawn_for_active = true;
    }

    pub(super) fn has_active(&self) -> bool {
        self.active.is_some()
    }

    pub(super) fn visual(&self) -> ToolHandleOverlayVisual {
        if let Some(active) = &self.active {
            ToolHandleOverlayVisual {
                hovered: Some(active.id),
                active: Some(active.id),
                hovered_part: active.part,
                active_part: active.part,
                hovered_face: active.face,
                active_face: active.face,
                drag_start_pose: active.start_pose,
                drag_delta_angle: active.delta_angle,
            }
        } else if let Some(hovered) = self.hovered {
            ToolHandleOverlayVisual {
                hovered: Some(hovered.id),
                active: None,
                hovered_part: hovered.part,
                active_part: TransformGizmoPart::None,
                hovered_face: hovered.face,
                active_face: None,
                drag_start_pose: None,
                drag_delta_angle: 0.0,
            }
        } else {
            ToolHandleOverlayVisual::default()
        }
    }

    pub(super) fn accept_handles(
        &mut self,
        tool_id: &str,
        handles: Vec<ToolHandle>,
        reported: &mut HashSet<String>,
    ) -> (Vec<ToolHandle>, Vec<String>) {
        let mut errors = Vec::new();
        if let Err(error) = validate_tool_handles(&handles) {
            let message = format!("Editor tool '{tool_id}' drew an invalid handle: {error}");
            if reported.insert(message.clone()) {
                errors.push(message);
            }
            let mut seen = HashSet::with_capacity(handles.len());
            let valid: Vec<ToolHandle> = handles
                .into_iter()
                .filter(|handle| handle.validate().is_ok() && seen.insert(handle.id))
                .collect();
            self.declared = valid.clone();
            return (valid, errors);
        }
        self.declared = handles.clone();
        (handles, errors)
    }

    pub(super) fn clear(&mut self) {
        self.declared.clear();
        self.drawn_for_active = false;
        self.hovered = None;
        self.active = None;
        self.pending_cancel = None;
    }
}

impl EditorServices {
    pub(super) fn push_tool_handles_to_viewport(&self) {
        let (handles, visual) = {
            let tool = self.extension_tool.borrow();
            (tool.handles.declared().to_vec(), tool.handles.visual())
        };
        self.render.set_viewport_tool_handles(handles, visual);
    }

    fn effective_handle_snap(&self, snap_enabled: bool) -> (GizmoSnapSpec, bool) {
        if !snap_enabled {
            return (GizmoSnapSpec::default(), false);
        }
        let (settings, pixel_snap_2d) = {
            let session = self.session.borrow();
            (
                session.viewport_snapping(),
                session.snapshot().presentation.pixel_snap_2d,
            )
        };
        let mut spec = GizmoSnapSpec {
            enabled: settings.enabled,
            move_step: settings.move_step,
            rotate_rad: settings.rotate_degrees.to_radians(),
            scale_step: settings.scale_step,
        };
        if let Some(pixel_step) = self.render.viewport_pixel_snap_2d_step(pixel_snap_2d) {
            spec.enabled = true;
            spec.move_step = pixel_step;
            (spec, true)
        } else {
            (spec, false)
        }
    }

    fn handle_undo_label(&self, tool_id: &str, handle_label: Option<&str>) -> String {
        if let Some(label) = handle_label.map(str::trim).filter(|label| !label.is_empty()) {
            return label.to_owned();
        }
        let session = self.session.borrow();
        let snapshot = session.snapshot();
        snapshot
            .tools
            .get(tool_id)
            .map(|tool| tool.display_name.clone())
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| tool_id.to_owned())
    }

    fn abort_drag_scope(&self, scope: Option<AbortableOperationScope>) {
        let Some(scope) = scope else {
            return;
        };
        let result = self.session.borrow_mut().abort_operation_scope(scope);
        self.render
            .refresh_editor(&mut self.session.borrow_mut(), &result.refresh_hints);
        self.render.request_viewport(VIEWPORT_SINGLE_FRAME_REQUEST);
    }

    fn commit_drag_scope(&self, scope: Option<AbortableOperationScope>) {
        let Some(scope) = scope else {
            return;
        };
        let result = self.session.borrow_mut().end_abortable_operation_scope(scope);
        self.render
            .refresh_editor(&mut self.session.borrow_mut(), &result.refresh_hints);
        self.render.request_viewport(VIEWPORT_SINGLE_FRAME_REQUEST);
    }

    /// Offer `pointer` to declarative handles of active tool `tool_id`. Returns
    /// `true` when a handle took the event so `OnPointer` and viewport picking
    /// do not see it.
    pub(crate) fn offer_tool_handle_pointer(self: &Rc<Self>, tool_id: &str, pointer: &WorldPointer<'_>) -> bool {
        self.flush_pending_handle_cancel();
        let camera = self.render.viewport_tool_camera_view();
        let cursor = Vec2::from_array(pointer.buffer_position);

        let has_active = self.extension_tool.borrow().handles.has_active();
        if has_active {
            return self.drive_active_handle_pointer(pointer, &camera, cursor);
        }

        // Refresh declared handles when the tool has not drawn yet or a redraw was requested.
        let needs_draw = {
            let tool = self.extension_tool.borrow();
            !tool.handles.drawn_for_active() || self.render.viewport_frame_requested()
        };
        if needs_draw && self.viewport_input.borrow().drag_mode().is_none() {
            let _ = self.draw_extension_tool_for_handles();
        }

        let hit = {
            let tool = self.extension_tool.borrow();
            hit_test_handles(tool.handles.declared(), &camera, cursor)
                .map(|(idx, hit)| (tool.handles.declared()[idx].clone(), hit))
        };

        match pointer.phase {
            WorldPointerPhase::Move => {
                let next_hover = hit.as_ref().map(|(handle, hit)| hit_to_hovered(handle.id, *hit));
                let changed = {
                    let mut tool = self.extension_tool.borrow_mut();
                    let changed = tool.handles.hovered != next_hover;
                    tool.handles.hovered = next_hover;
                    changed
                };
                if changed {
                    self.push_tool_handles_to_viewport();
                    self.render.request_viewport(VIEWPORT_SINGLE_FRAME_REQUEST);
                }
                false
            }
            WorldPointerPhase::Down => {
                if pointer.button != "left"
                    || pointer.modifiers.alt
                    || self.viewport_input.borrow().drag_mode().is_some()
                {
                    return false;
                }
                let Some((handle, hit)) = hit else {
                    return false;
                };
                self.start_handle_interaction(tool_id, &handle, hit, &camera, cursor, pointer.modifiers);
                true
            }
            WorldPointerPhase::Up => false,
        }
    }

    fn start_handle_interaction(
        self: &Rc<Self>,
        tool_id: &str,
        handle: &ToolHandle,
        hit: HandleHit,
        camera: &GizmoCameraView,
        cursor: Vec2,
        modifiers: ToolModifiers,
    ) {
        let (snap_spec, pixel_grid_snap_2d) = self.effective_handle_snap(handle.snap);
        let Some(mut active) = begin_drag(tool_id, handle, hit, camera, snap_spec, pixel_grid_snap_2d, cursor) else {
            return;
        };
        let is_button = active.is_button();
        if !is_button {
            let label = self.handle_undo_label(tool_id, handle.label.as_deref());
            active.scope = Some(self.session.borrow_mut().begin_abortable_operation_scope(&label));
        }
        let start_event = ToolHandleEvent {
            id: active.id,
            phase: ToolHandlePhase::Started,
            value: active.start_value,
            modifiers,
        };
        self.extension_tool.borrow_mut().handles.active = Some(active);
        self.push_tool_handles_to_viewport();
        self.render.request_viewport(VIEWPORT_SINGLE_FRAME_REQUEST);

        if !is_button {
            self.deliver_handle_event_or_recover(tool_id, &start_event);
        }
    }

    fn drive_active_handle_pointer(
        self: &Rc<Self>,
        pointer: &WorldPointer<'_>,
        camera: &GizmoCameraView,
        cursor: Vec2,
    ) -> bool {
        match pointer.phase {
            WorldPointerPhase::Down => true,
            WorldPointerPhase::Move => {
                let maybe_event = {
                    let mut tool = self.extension_tool.borrow_mut();
                    let Some(active) = tool.handles.active.as_mut() else {
                        return false;
                    };
                    if active.is_button() {
                        return true;
                    }
                    let snap_enabled = active.snap;
                    drop(tool);
                    let (snap_spec, pixel_grid_snap_2d) = self.effective_handle_snap(snap_enabled);
                    let mut tool = self.extension_tool.borrow_mut();
                    let Some(active) = tool.handles.active.as_mut() else {
                        return false;
                    };
                    let next = evaluate_drag(active, camera, snap_spec, pixel_grid_snap_2d, cursor);
                    next.and_then(|value| {
                        if value == active.last_value {
                            return None;
                        }
                        active.last_value = value;
                        Some((
                            active.tool_id.clone(),
                            ToolHandleEvent {
                                id: active.id,
                                phase: ToolHandlePhase::Changed,
                                value,
                                modifiers: pointer.modifiers,
                            },
                        ))
                    })
                };
                if let Some((tool_id, event)) = maybe_event {
                    self.push_tool_handles_to_viewport();
                    self.render.request_viewport(VIEWPORT_SINGLE_FRAME_REQUEST);
                    self.deliver_handle_event_or_recover(&tool_id, &event);
                }
                true
            }
            WorldPointerPhase::Up => {
                if pointer.button != "left" {
                    return true;
                }
                let Some(active) = self.extension_tool.borrow_mut().handles.active.take() else {
                    return false;
                };
                self.extension_tool.borrow_mut().handles.hovered = None;
                self.push_tool_handles_to_viewport();
                self.render.request_viewport(VIEWPORT_SINGLE_FRAME_REQUEST);

                if active.is_button() {
                    let released_inside = match active.drag {
                        ActiveDragKind::Button2D { position, size_px } => {
                            hit_test_button_2d(position, size_px, camera, cursor)
                        }
                        ActiveDragKind::Button3D { position, size_px } => {
                            hit_test_button_3d(position, size_px, camera, cursor)
                        }
                        _ => false,
                    };
                    if released_inside {
                        let event = ToolHandleEvent {
                            id: active.id,
                            phase: ToolHandlePhase::Clicked,
                            value: ToolHandleValue::Button,
                            modifiers: pointer.modifiers,
                        };
                        let res = {
                            let _scope = self.extension_scope();
                            self.invoke_tool_handle(&active.tool_id, &event)
                        };
                        if let Err(error) = res {
                            self.report_tool_error(format!(
                                "Editor tool '{}' failed in OnHandle: {error}",
                                active.tool_id
                            ));
                        }
                    }
                    return true;
                }

                let end_event = ToolHandleEvent {
                    id: active.id,
                    phase: ToolHandlePhase::Ended,
                    value: active.last_value,
                    modifiers: pointer.modifiers,
                };
                let res = {
                    let _scope = self.extension_scope();
                    self.invoke_tool_handle(&active.tool_id, &end_event)
                };
                match res {
                    Ok(()) => self.commit_drag_scope(active.scope),
                    Err(error) => {
                        self.abort_drag_scope(active.scope);
                        self.report_tool_error(format!("Editor tool '{}' failed in OnHandle: {error}", active.tool_id));
                    }
                }
                true
            }
        }
    }

    fn deliver_handle_event_or_recover(self: &Rc<Self>, tool_id: &str, event: &ToolHandleEvent) {
        let res = {
            let _scope = self.extension_scope();
            self.invoke_tool_handle(tool_id, event)
        };
        if let Err(error) = res {
            let scope = self
                .extension_tool
                .borrow_mut()
                .handles
                .active
                .take()
                .and_then(|active| active.scope);
            self.extension_tool.borrow_mut().handles.hovered = None;
            self.abort_drag_scope(scope);
            self.push_tool_handles_to_viewport();
            self.report_tool_error(format!("Editor tool '{tool_id}' failed in OnHandle: {error}"));
        }
    }

    /// Cancel an active handle drag (Escape, tool switch, or disappearing handle),
    /// undoing all scene edits and delivering `ToolHandlePhase::Cancelled` with
    /// the pre-drag start value. Returns whether an active handle was cancelled.
    pub(crate) fn cancel_active_handle_drag(self: &Rc<Self>) -> bool {
        let Some(active) = self.extension_tool.borrow_mut().handles.active.take() else {
            return false;
        };
        self.extension_tool.borrow_mut().handles.hovered = None;
        let is_button = active.is_button();
        self.abort_drag_scope(active.scope);
        self.push_tool_handles_to_viewport();
        self.render.request_viewport(VIEWPORT_SINGLE_FRAME_REQUEST);
        if is_button {
            return true;
        }
        let event = ToolHandleEvent {
            id: active.id,
            phase: ToolHandlePhase::Cancelled,
            value: active.start_value,
            modifiers: ToolModifiers::default(),
        };
        let res = {
            let _scope = self.extension_scope();
            self.invoke_tool_handle(&active.tool_id, &event)
        };
        if let Err(error) = res {
            self.report_tool_error(format!("Editor tool '{}' failed in OnHandle: {error}", active.tool_id));
        }
        true
    }

    /// Abort an active handle drag immediately on focus loss or tool switch,
    /// rolling back scene edits right away and queueing `Cancelled` to fire
    /// before `OnWillBeDeactivated`.
    pub(crate) fn abort_active_handle_drag_deferred(&self) {
        let Some(active) = self.extension_tool.borrow_mut().handles.active.take() else {
            return;
        };
        self.extension_tool.borrow_mut().handles.hovered = None;
        let is_button = active.is_button();
        self.abort_drag_scope(active.scope);
        if !is_button {
            self.extension_tool.borrow_mut().handles.pending_cancel = Some((
                active.tool_id,
                ToolHandleEvent {
                    id: active.id,
                    phase: ToolHandlePhase::Cancelled,
                    value: active.start_value,
                    modifiers: ToolModifiers::default(),
                },
            ));
        }
        self.push_tool_handles_to_viewport();
        self.render.request_viewport(VIEWPORT_SINGLE_FRAME_REQUEST);
    }

    /// Deliver a `Cancelled` event queued by focus loss before any deactivation
    /// or later tool callback runs.
    pub(super) fn flush_pending_handle_cancel(self: &Rc<Self>) {
        let Some((tool_id, event)) = self.extension_tool.borrow_mut().handles.pending_cancel.take() else {
            return;
        };
        let res = {
            let _scope = self.extension_scope();
            self.invoke_tool_handle(&tool_id, &event)
        };
        if let Err(error) = res {
            self.report_tool_error(format!("Editor tool '{tool_id}' failed in OnHandle: {error}"));
        }
    }

    /// Abort any active handle drag scope on script reload or shutdown without
    /// calling the gone tool.
    pub(crate) fn abort_active_handle_drag_without_delivery(&self) {
        let scope = {
            let mut tool = self.extension_tool.borrow_mut();
            tool.handles.pending_cancel = None;
            tool.handles.hovered = None;
            tool.handles.active.take().and_then(|active| active.scope)
        };
        self.abort_drag_scope(scope);
        self.push_tool_handles_to_viewport();
    }

    /// If the active dragged handle disappeared from `OnDraw` or changed kind or
    /// view dimension, abort its drag and deliver `Cancelled` with its start value.
    pub(super) fn reconcile_active_handle_after_draw(self: &Rc<Self>) {
        let camera_is_2d = self.render.viewport_tool_camera_view().orthographic;
        let still_valid = {
            let tool = self.extension_tool.borrow();
            match &tool.handles.active {
                None => true,
                Some(active) => {
                    active.is_2d == camera_is_2d
                        && tool
                            .handles
                            .declared()
                            .iter()
                            .any(|h| h.id == active.id && handle_kind_tag(&h.spec) == active.kind_discriminant)
                }
            }
        };
        if !still_valid {
            self.cancel_active_handle_drag();
        }
    }
}

fn hit_to_hovered(id: u64, hit: HandleHit) -> HoveredHandle {
    match hit {
        HandleHit::Single => HoveredHandle {
            id,
            part: TransformGizmoPart::None,
            face: None,
        },
        HandleHit::Transform(part) => HoveredHandle { id, part, face: None },
        HandleHit::BoundsFace(face) => HoveredHandle {
            id,
            part: TransformGizmoPart::None,
            face: Some(face),
        },
    }
}

fn hit_test_handles(handles: &[ToolHandle], camera: &GizmoCameraView, cursor: Vec2) -> Option<(usize, HandleHit)> {
    let view_is_2d = camera.orthographic;
    for (index, handle) in handles.iter().enumerate() {
        if handle.is_2d() != view_is_2d {
            continue;
        }
        let hit = match handle.spec {
            ToolHandleKind::Position { position, rotation } => {
                hit_test_position(Vec3::from_array(position), Quat::from_array(rotation), camera, cursor)
                    .map(HandleHit::Transform)
            }
            ToolHandleKind::Rotation { position, rotation } => {
                hit_test_rotation(Vec3::from_array(position), Quat::from_array(rotation), camera, cursor)
                    .map(HandleHit::Transform)
            }
            ToolHandleKind::Scale { position, rotation, .. } => {
                hit_test_scale(Vec3::from_array(position), Quat::from_array(rotation), camera, cursor)
                    .map(HandleHit::Transform)
            }
            ToolHandleKind::AxisSlider {
                position, direction, ..
            } => hit_test_axis_slider(Vec3::from_array(position), Vec3::from_array(direction), camera, cursor)
                .then_some(HandleHit::Single),
            ToolHandleKind::FreeMove2D { position, size_px, .. } => {
                hit_test_free_move_2d(Vec2::from_array(position), size_px, camera, cursor).then_some(HandleHit::Single)
            }
            ToolHandleKind::FreeMove3D { position, size_px, .. } => {
                hit_test_free_move_3d(Vec3::from_array(position), size_px, camera, cursor).then_some(HandleHit::Single)
            }
            ToolHandleKind::Radius2D { center, radius, .. } => {
                hit_test_radius_2d(Vec2::from_array(center), radius, camera, cursor).then_some(HandleHit::Single)
            }
            ToolHandleKind::Radius3D {
                center, radius, axis, ..
            } => hit_test_radius_3d(Vec3::from_array(center), radius, Vec3::from_array(axis), camera, cursor)
                .then_some(HandleHit::Single),
            ToolHandleKind::RotationDisc { center, axis, .. } => {
                hit_test_rotation_disc(Vec3::from_array(center), Vec3::from_array(axis), camera, cursor)
                    .then_some(HandleHit::Single)
            }
            ToolHandleKind::Bounds2D { min, max, .. } => hit_test_bounds_2d(
                Rect::from_min_max(Vec2::from_array(min), Vec2::from_array(max)),
                camera,
                cursor,
            )
            .map(HandleHit::BoundsFace),
            ToolHandleKind::Bounds3D { min, max, .. } => hit_test_bounds_3d(
                Aabb3D::new(Vec3::from_array(min), Vec3::from_array(max)),
                camera,
                cursor,
            )
            .map(HandleHit::BoundsFace),
            ToolHandleKind::Button2D { position, size_px, .. } => {
                hit_test_button_2d(Vec2::from_array(position), size_px, camera, cursor).then_some(HandleHit::Single)
            }
            ToolHandleKind::Button3D { position, size_px, .. } => {
                hit_test_button_3d(Vec3::from_array(position), size_px, camera, cursor).then_some(HandleHit::Single)
            }
        };
        if let Some(hit) = hit {
            return Some((index, hit));
        }
    }
    None
}

fn begin_drag(
    tool_id: &str,
    handle: &ToolHandle,
    hit: HandleHit,
    camera: &GizmoCameraView,
    snap: GizmoSnapSpec,
    pixel_grid_snap_2d: bool,
    cursor: Vec2,
) -> Option<ActiveHandleDrag> {
    let (start_value, drag, part, face, start_pose) = match (handle.spec.clone(), hit) {
        (ToolHandleKind::Position { position, rotation }, HandleHit::Transform(part)) => {
            let pose = NodePose3D::new(
                Vec3::from_array(position),
                Quat::from_array(rotation).normalize(),
                Vec3::ONE,
            );
            let drag = TransformDrag::begin(
                GizmoTool::Move,
                part,
                TransformSpace::Local,
                snap,
                false,
                cursor,
                pose,
                pose.position,
                camera,
            )?;
            (
                ToolHandleValue::Position3D { value: position },
                ActiveDragKind::Position(drag),
                part,
                None,
                Some(pose),
            )
        }
        (ToolHandleKind::Rotation { position, rotation }, HandleHit::Transform(part)) => {
            let rot = Quat::from_array(rotation).normalize();
            let pose = NodePose3D::new(Vec3::from_array(position), rot, Vec3::ONE);
            let drag = TransformDrag::begin(
                GizmoTool::Rotate,
                part,
                TransformSpace::Local,
                snap,
                false,
                cursor,
                pose,
                pose.position,
                camera,
            )?;
            (
                ToolHandleValue::Rotation { value: rot.to_array() },
                ActiveDragKind::Rotation(drag),
                part,
                None,
                Some(pose),
            )
        }
        (
            ToolHandleKind::Scale {
                position,
                rotation,
                scale,
            },
            HandleHit::Transform(part),
        ) => {
            let pose = NodePose3D::new(
                Vec3::from_array(position),
                Quat::from_array(rotation).normalize(),
                Vec3::from_array(scale),
            );
            let drag = TransformDrag::begin(
                GizmoTool::Scale,
                part,
                TransformSpace::Local,
                snap,
                false,
                cursor,
                pose,
                pose.position,
                camera,
            )?;
            (
                ToolHandleValue::Scale { value: scale },
                ActiveDragKind::Scale(drag),
                part,
                None,
                Some(pose),
            )
        }
        (
            ToolHandleKind::AxisSlider {
                position, direction, ..
            },
            _,
        ) => (
            ToolHandleValue::Position3D { value: position },
            ActiveDragKind::AxisSlider(AxisSliderDrag::begin(
                Vec3::from_array(position),
                Vec3::from_array(direction),
                cursor,
                camera,
            )),
            TransformGizmoPart::None,
            None,
            None,
        ),
        (ToolHandleKind::FreeMove2D { position, .. }, _) => (
            ToolHandleValue::Position2D { value: position },
            ActiveDragKind::FreeMove2D(FreeMove2DDrag::begin(Vec2::from_array(position), cursor, camera)?),
            TransformGizmoPart::None,
            None,
            None,
        ),
        (ToolHandleKind::FreeMove3D { position, .. }, _) => (
            ToolHandleValue::Position3D { value: position },
            ActiveDragKind::FreeMove3D(FreeMove3DDrag::begin(Vec3::from_array(position), cursor, camera)?),
            TransformGizmoPart::None,
            None,
            None,
        ),
        (ToolHandleKind::Radius2D { center, radius, .. }, _) => (
            ToolHandleValue::Scalar { value: radius },
            ActiveDragKind::Radius2D(Radius2DDrag::begin(Vec2::from_array(center), radius, cursor, camera)?),
            TransformGizmoPart::None,
            None,
            None,
        ),
        (
            ToolHandleKind::Radius3D {
                center, radius, axis, ..
            },
            _,
        ) => (
            ToolHandleValue::Scalar { value: radius },
            ActiveDragKind::Radius3D(Radius3DDrag::begin(
                Vec3::from_array(center),
                radius,
                Vec3::from_array(axis),
                cursor,
                camera,
            )),
            TransformGizmoPart::None,
            None,
            None,
        ),
        (
            ToolHandleKind::RotationDisc {
                center, axis, rotation, ..
            },
            _,
        ) => {
            let rot = Quat::from_array(rotation).normalize();
            (
                ToolHandleValue::Rotation { value: rot.to_array() },
                ActiveDragKind::RotationDisc(RotationDiscDrag::begin(
                    Vec3::from_array(center),
                    Vec3::from_array(axis),
                    rot,
                    cursor,
                    camera,
                )?),
                TransformGizmoPart::None,
                None,
                None,
            )
        }
        (ToolHandleKind::Bounds2D { min, max, .. }, HandleHit::BoundsFace(edge)) => {
            let rect = Rect::from_min_max(Vec2::from_array(min), Vec2::from_array(max));
            (
                ToolHandleValue::Bounds2D { min, max },
                ActiveDragKind::Bounds2D(Bounds2DDrag::begin(rect, edge, cursor, camera)?),
                TransformGizmoPart::None,
                Some(edge),
                None,
            )
        }
        (ToolHandleKind::Bounds3D { min, max, .. }, HandleHit::BoundsFace(face)) => {
            let bounds = Aabb3D::new(Vec3::from_array(min), Vec3::from_array(max));
            (
                ToolHandleValue::Bounds3D { min, max },
                ActiveDragKind::Bounds3D(Bounds3DDrag::begin(bounds, face, cursor, camera)),
                TransformGizmoPart::None,
                Some(face),
                None,
            )
        }
        (ToolHandleKind::Button2D { position, size_px, .. }, _) => (
            ToolHandleValue::Button,
            ActiveDragKind::Button2D {
                position: Vec2::from_array(position),
                size_px,
            },
            TransformGizmoPart::None,
            None,
            None,
        ),
        (ToolHandleKind::Button3D { position, size_px, .. }, _) => (
            ToolHandleValue::Button,
            ActiveDragKind::Button3D {
                position: Vec3::from_array(position),
                size_px,
            },
            TransformGizmoPart::None,
            None,
            None,
        ),
        _ => return None,
    };
    let _ = pixel_grid_snap_2d;
    Some(ActiveHandleDrag {
        tool_id: tool_id.to_owned(),
        id: handle.id,
        is_2d: handle.is_2d(),
        kind_discriminant: handle_kind_tag(&handle.spec),
        snap: handle.snap,
        start_value,
        last_value: start_value,
        drag,
        part,
        face,
        start_pose,
        delta_angle: 0.0,
        scope: None,
    })
}

fn evaluate_drag(
    active: &mut ActiveHandleDrag,
    camera: &GizmoCameraView,
    snap: GizmoSnapSpec,
    pixel_grid_snap_2d: bool,
    cursor: Vec2,
) -> Option<ToolHandleValue> {
    match active.drag {
        ActiveDragKind::Position(drag) => {
            let (pose, _) = drag.evaluate(cursor, camera)?;
            Some(ToolHandleValue::Position3D {
                value: pose.position.to_array(),
            })
        }
        ActiveDragKind::Rotation(drag) => {
            let (pose, angle) = drag.evaluate(cursor, camera)?;
            active.delta_angle = angle;
            Some(ToolHandleValue::Rotation {
                value: pose.rotation.to_array(),
            })
        }
        ActiveDragKind::Scale(drag) => {
            let (pose, _) = drag.evaluate(cursor, camera)?;
            Some(ToolHandleValue::Scale {
                value: pose.scale.to_array(),
            })
        }
        ActiveDragKind::AxisSlider(drag) => Some(ToolHandleValue::Position3D {
            value: drag.evaluate(cursor, camera, snap).to_array(),
        }),
        ActiveDragKind::FreeMove2D(drag) => Some(ToolHandleValue::Position2D {
            value: drag.evaluate(cursor, camera, snap, pixel_grid_snap_2d)?.to_array(),
        }),
        ActiveDragKind::FreeMove3D(drag) => Some(ToolHandleValue::Position3D {
            value: drag.evaluate(cursor, camera, snap)?.to_array(),
        }),
        ActiveDragKind::Radius2D(drag) => Some(ToolHandleValue::Scalar {
            value: drag.evaluate(cursor, camera, snap)?,
        }),
        ActiveDragKind::Radius3D(drag) => Some(ToolHandleValue::Scalar {
            value: drag.evaluate(cursor, camera, snap),
        }),
        ActiveDragKind::RotationDisc(drag) => {
            let (rot, angle) = drag.evaluate(cursor, camera, snap)?;
            active.delta_angle = angle;
            Some(ToolHandleValue::Rotation { value: rot.to_array() })
        }
        ActiveDragKind::Bounds2D(drag) => {
            let rect = drag.evaluate(cursor, camera, snap, pixel_grid_snap_2d)?;
            Some(ToolHandleValue::Bounds2D {
                min: rect.min().to_array(),
                max: rect.max().to_array(),
            })
        }
        ActiveDragKind::Bounds3D(drag) => {
            let bounds = drag.evaluate(cursor, camera, snap);
            Some(ToolHandleValue::Bounds3D {
                min: bounds.min.to_array(),
                max: bounds.max.to_array(),
            })
        }
        ActiveDragKind::Button2D { .. } | ActiveDragKind::Button3D { .. } => None,
    }
}

fn handle_kind_tag(kind: &ToolHandleKind) -> u8 {
    match kind {
        ToolHandleKind::Position { .. } => 0,
        ToolHandleKind::Rotation { .. } => 1,
        ToolHandleKind::Scale { .. } => 2,
        ToolHandleKind::AxisSlider { .. } => 3,
        ToolHandleKind::FreeMove2D { .. } => 4,
        ToolHandleKind::FreeMove3D { .. } => 5,
        ToolHandleKind::Radius2D { .. } => 6,
        ToolHandleKind::Radius3D { .. } => 7,
        ToolHandleKind::RotationDisc { .. } => 8,
        ToolHandleKind::Bounds2D { .. } => 9,
        ToolHandleKind::Bounds3D { .. } => 10,
        ToolHandleKind::Button2D { .. } => 11,
        ToolHandleKind::Button3D { .. } => 12,
    }
}
