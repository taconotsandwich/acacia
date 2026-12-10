use super::{BoxPressEnd, BoxSelectMode, DragMode, ViewportInput, selected_transform};
use crate::render_coordinator::{RenderCoordinator, VIEWPORT_SINGLE_FRAME_REQUEST};
use crate::world_view::extensions::{WorldViewPointerOutcome, WorldViewPointerPhase};
use crate::world_view::light_handles::LightEdit;
use acacia_editor::session::{EditorCommandResult, EditorSession};
use acacia_editor::state::{BuiltinTool, ConsoleEntry};

pub struct ViewportPointer<'a> {
    pub button: &'a str,
    pub pressed: bool,
    pub cancelled: bool,
    pub alt: bool,
    pub additive: bool,
    /// How a box selection this release ends changes the selection.
    pub box_select: BoxSelectMode,
    pub position: [f32; 2],
    pub buffer_position: [f32; 2],
}

impl ViewportInput {
    pub fn pointer_event(
        &mut self,
        session: &mut EditorSession,
        render: &RenderCoordinator,
        event: ViewportPointer<'_>,
    ) -> Option<EditorCommandResult> {
        if event.cancelled {
            return self.cancel_interaction(session, render);
        }
        let left_held = self.box_press.is_some()
            || self.light_start.is_some()
            || matches!(self.drag_mode(), Some(DragMode::Extension | DragMode::Anchor));
        if left_held && event.button != "left" {
            return None;
        }
        let [x, y] = event.position;
        let [bx, by] = event.buffer_position;
        if event.pressed {
            let mut result = None;
            if event.button == "left" && !event.alt && !session.play_session_state().is_active() {
                if render.end_frame_preview() {
                    // The displayed sample and authored picking geometry differ.
                    // Restore the authored frame before accepting an edit gesture.
                    return None;
                }
                if let Some(hit) = render.viewport_orientation_at(bx as f64, by as f64) {
                    self.begin_orientation_press(hit, (x, y));
                    render.request_viewport(VIEWPORT_SINGLE_FRAME_REQUEST);
                    return None;
                }
                if let Some(start) = render.begin_light_drag(bx as f64, by as f64) {
                    self.begin_light_drag(start);
                    render.request_viewport(VIEWPORT_SINGLE_FRAME_REQUEST);
                    return None;
                }
                if render.begin_anchor_drag(bx as f64, by as f64) {
                    self.begin_anchor_drag((x, y));
                    render.request_viewport(VIEWPORT_SINGLE_FRAME_REQUEST);
                    return None;
                }
                match render.viewport_extension_pointer(WorldViewPointerPhase::Press, [bx, by]) {
                    WorldViewPointerOutcome::Ignored => {}
                    outcome => {
                        self.begin_extension_drag((x, y));
                        render.request_viewport(VIEWPORT_SINGLE_FRAME_REQUEST);
                        return apply_gesture(session, outcome);
                    }
                }
                let start = selected_transform(&session.snapshot());
                let grabbed = start
                    .as_ref()
                    .is_some_and(|(_, transform)| render.begin_gizmo_drag(bx as f64, by as f64, *transform));
                if grabbed {
                    self.begin_gizmo_drag(start, (x, y));
                    render.request_viewport(VIEWPORT_SINGLE_FRAME_REQUEST);
                    return None;
                }
                let picked = render.pick_viewport_node(bx, by);
                if picked.is_none() || session.active_tool().builtin() == Some(BuiltinTool::Select) {
                    self.begin_box_press(picked, (x, y), [bx, by]);
                } else {
                    result = Some(session.select_viewport_pick(picked.as_deref(), event.additive));
                }
            }
            self.begin_camera_drag(event.button, event.alt);
            result
        } else {
            if self.drag_mode() == Some(DragMode::Extension) {
                let outcome = render.viewport_extension_pointer(WorldViewPointerPhase::Release, [bx, by]);
                self.end_drag();
                render.request_viewport(VIEWPORT_SINGLE_FRAME_REQUEST);
                return apply_gesture(session, outcome);
            }
            if self.drag_mode() == Some(DragMode::Anchor) {
                let outcome = render.end_anchor_drag(true);
                self.end_drag();
                render.request_viewport(VIEWPORT_SINGLE_FRAME_REQUEST);
                return apply_gesture(session, outcome);
            }
            if let Some(axis) = self.orientation_click((x, y)) {
                render.align_viewport(axis);
            }
            if let Some(start) = self.light_start.take() {
                self.end_drag();
                render.request_viewport(VIEWPORT_SINGLE_FRAME_REQUEST);
                return commit_light_edit(session, &start, render.end_light_drag(true)?);
            }
            if let Some(end) = self.end_box_press((x, y), [bx, by]) {
                return match end {
                    BoxPressEnd::Click(picked) => Some(session.select_viewport_pick(picked.as_deref(), event.additive)),
                    BoxPressEnd::Box(rect) => {
                        render.set_viewport_marquee(None);
                        select_box(session, &render.viewport_nodes_in_rect(rect), event.box_select)
                    }
                };
            }
            let start = self.end_drag();
            render.end_gizmo_drag();
            render.request_viewport(VIEWPORT_SINGLE_FRAME_REQUEST);
            start.map(|(id, transform)| {
                session.commit_node_transform(
                    &id,
                    transform.position.to_array(),
                    transform.rotation.to_array(),
                    transform.scale.to_array(),
                )
            })
        }
    }

    pub fn cancel_interaction(
        &mut self,
        session: &mut EditorSession,
        render: &RenderCoordinator,
    ) -> Option<EditorCommandResult> {
        if self.light_start.is_some() {
            render.end_light_drag(false);
        }
        if self.drag_mode() == Some(DragMode::Box) {
            render.set_viewport_marquee(None);
        }
        if self.drag_mode() == Some(DragMode::Extension) {
            render.viewport_extension_pointer(WorldViewPointerPhase::Cancel, [0.0, 0.0]);
        }
        // A cancelled anchor drag applies nothing its extension makes of it.
        if self.drag_mode() == Some(DragMode::Anchor) {
            render.end_anchor_drag(false);
        }
        let start = self.cancel_drag();
        render.end_gizmo_drag();
        render.request_viewport(VIEWPORT_SINGLE_FRAME_REQUEST);
        start.map(|(id, transform)| {
            session.set_node_transform_preview(
                &id,
                transform.position.to_array(),
                transform.rotation.to_array(),
                transform.scale.to_array(),
            )
        })
    }

    pub fn move_pointer(
        &mut self,
        session: &mut EditorSession,
        render: &RenderCoordinator,
        position: [f32; 2],
        buffer_position: [f32; 2],
    ) -> Option<EditorCommandResult> {
        let [bx, by] = buffer_position;
        if let Some(rect) = self.box_drag_to((position[0], position[1]), buffer_position) {
            render.set_viewport_marquee(Some(rect));
            return None;
        }
        if self.drag_mode() == Some(DragMode::Light) {
            if render.light_drag_to(bx as f64, by as f64).is_some() {
                render.request_viewport(VIEWPORT_SINGLE_FRAME_REQUEST);
            }
            return None;
        }
        if self.drag_mode() == Some(DragMode::Extension) {
            let outcome = render.viewport_extension_pointer(WorldViewPointerPhase::Drag, [bx, by]);
            render.request_viewport(VIEWPORT_SINGLE_FRAME_REQUEST);
            return apply_gesture(session, outcome);
        }
        if self.drag_mode() == Some(DragMode::Anchor) {
            let outcome = render.anchor_drag_to(bx as f64, by as f64);
            render.request_viewport(VIEWPORT_SINGLE_FRAME_REQUEST);
            return apply_gesture(session, outcome);
        }
        if self.drag_mode() == Some(DragMode::Gizmo) {
            let (transform, id) = render.update_gizmo_drag(bx as f64, by as f64);
            return transform.zip(id).map(|(transform, id)| {
                session.set_node_transform_preview(
                    &id,
                    transform.position.to_array(),
                    transform.rotation.to_array(),
                    transform.scale.to_array(),
                )
            });
        }
        if self.drag_mode().is_none()
            && !session.play_session_state().is_active()
            && render.hover_gizmo(bx as f64, by as f64)
        {
            render.request_viewport(VIEWPORT_SINGLE_FRAME_REQUEST);
        }
        if let Some((mode, dx, dy)) = self.camera_motion(position[0], position[1]) {
            match mode {
                DragMode::Orbit => render.orbit_viewport(dx, dy),
                DragMode::Pan => render.pan_viewport(dx, dy),
                DragMode::Look => render.look_viewport(dx, dy),
                DragMode::Gizmo | DragMode::Light | DragMode::Box | DragMode::Extension | DragMode::Anchor => {}
            }
            render.request_viewport(VIEWPORT_SINGLE_FRAME_REQUEST);
        }
        None
    }
}

/// Write the light field a handle drag left at `end` through the
/// property-edit path, as one undoable edit; nothing when the drag left it
/// where `start` grabbed it.
fn commit_light_edit(session: &mut EditorSession, start: &LightEdit, end: LightEdit) -> Option<EditorCommandResult> {
    (end.value != start.value)
        .then(|| session.set_node_component_field(&end.node, end.component, end.field, &end.value.to_string()))
}

/// Change the selection by the box selection of `hits` in `mode`, through
/// the host selection as a hierarchy multi-select does. The active node
/// stays active while it stays selected; otherwise the last node of the new
/// selection is. Nothing when the selection would stay as it is.
fn select_box(session: &mut EditorSession, hits: &[String], mode: BoxSelectMode) -> Option<EditorCommandResult> {
    let snapshot = session.snapshot();
    let current = snapshot.selected_node_ids;
    let next: Vec<String> = match mode {
        BoxSelectMode::Replace => hits.to_vec(),
        BoxSelectMode::Add => current
            .iter()
            .chain(hits.iter().filter(|hit| !current.contains(hit)))
            .cloned()
            .collect(),
        BoxSelectMode::Remove => current.iter().filter(|node| !hits.contains(node)).cloned().collect(),
    };
    let current_active = snapshot.selected_node_id;
    let active = Some(current_active.clone())
        .filter(|active| next.contains(active))
        .or_else(|| next.last().cloned());
    let unchanged = next.len() == current.len()
        && next.iter().all(|node| current.contains(node))
        && active.as_deref().unwrap_or_default() == current_active;
    if unchanged {
        return None;
    }
    let ordered: Vec<String> = active
        .iter()
        .cloned()
        .chain(next.into_iter().filter(|node| Some(node) != active.as_ref()))
        .collect();
    Some(session.select_nodes(&ordered))
}

/// Frame the selected node: by the bounds one of its component editors
/// gives, else by its own, else by its dimensional ancestor; with nothing
/// selected, frame the origin.
pub fn frame_selection(session: &mut EditorSession, render: &RenderCoordinator) {
    if !frame_by_component_editor(session, render) && !render.frame_viewport_selection() {
        let selected = render.selected_viewport_node_id();
        let ancestor = selected.as_deref().and_then(|id| session.frameable_node_id(id));
        let framed_ancestor = ancestor.as_deref().is_some_and(|id| render.frame_viewport_node(id));
        if !framed_ancestor && selected.is_some() {
            session.push_console_entry(ConsoleEntry::info(
                "Nothing to frame: the selected general node has no transform and no dimensional ancestor to fall back to.",
                "viewport",
            ));
        } else if !framed_ancestor {
            render.frame_viewport_origin();
        }
    }
    render.request_viewport(VIEWPORT_SINGLE_FRAME_REQUEST);
}

/// Frame the selected node by the bounds the first of its component editors
/// with frame bounds gives, when one does.
fn frame_by_component_editor(session: &mut EditorSession, render: &RenderCoordinator) -> bool {
    let Some(node_id) = render.selected_viewport_node_id() else {
        return false;
    };
    session
        .component_editor_frame_bounds(&node_id)
        .is_some_and(|bounds| render.frame_viewport_node_bounds(&node_id, bounds))
}

/// Apply the gesture an extension finished, through its package's session
/// code; nothing for an extension that only holds the pointer.
fn apply_gesture(session: &mut EditorSession, outcome: WorldViewPointerOutcome) -> Option<EditorCommandResult> {
    let WorldViewPointerOutcome::Gesture(gesture) = outcome else {
        return None;
    };
    let provider = acacia_editor::package::viewport_gesture(gesture.package)?;
    Some((provider.apply)(session, &gesture.payload))
}
