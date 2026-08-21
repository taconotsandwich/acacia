use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use acacia_editor::session::EditorSession;
use acacia_editor::state::{ConsoleEntry, EditorTool};
use glam::Vec3;
use slint::{ComponentHandle, SharedString};

use crate::viewport_contract::{GizmoTool, TransformValues, ViewportRenderer, ViewportViewMode};

use crate::{EditorBridge, MainWindow, ViewportContract};

use super::action_surface::ActionSurface;
use super::command_helpers::run_command;
use super::floating_windows::FloatingWindows;
use super::game_view_input::wire_game_view_input;
use super::game_view_metrics::panel_point_to_buffer_px;
use super::selection_helpers::{active_after_selection, viewport_selection_toggle};
use super::viewport_surfaces::{sync_active_tool_surfaces, sync_viewport_view_mode};
use super::{ActionContext, RenderCoordinator, VIEWPORT_SINGLE_FRAME_REQUEST};

/// Drag interaction the viewport mouse is currently driving.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum DragMode {
    Orbit,
    Pan,
    Look,
    /// Dragging a transform-gizmo axis handle; viewport-moved drives the
    /// selected node's transform instead of the camera.
    Gizmo,
}

/// UI-thread input state for the viewport camera: the active mouse drag, whether
/// the right button is held (which gates WASD/QE freelook, Unity-style), the last
/// cursor position for delta tracking, and the currently held fly keys.
#[derive(Default)]
pub(super) struct ViewportInput {
    pub(super) active: Option<DragMode>,
    pub(super) right_down: bool,
    pub(super) last: Option<(f32, f32)>,
    pub(super) gizmo_start: Option<(String, TransformValues)>,
    pub(super) held_keys: HashSet<String>,
    /// Mouse buttons currently held over the viewport while playing, forwarded to
    /// the running game each pointer event as `Mouse/<name>` control names.
    pub(super) play_buttons: Vec<String>,
    /// Keyboard controls currently held from Game View focus, forwarded to the
    /// runtime backend without sharing the editor camera's WASD/QE fly state.
    pub(super) play_keys: Vec<String>,
}

impl ViewportInput {
    /// Camera-space freelook direction from the held keys, or zero when the right
    /// button is not held. x=right, y=up, z=back (so W = forward = -Z).
    pub(super) fn fly_dir(&self) -> Vec3 {
        if !self.right_down {
            return Vec3::ZERO;
        }
        let mut dir = Vec3::ZERO;
        if self.held_keys.contains("w") {
            dir.z -= 1.0;
        }
        if self.held_keys.contains("s") {
            dir.z += 1.0;
        }
        if self.held_keys.contains("a") {
            dir.x -= 1.0;
        }
        if self.held_keys.contains("d") {
            dir.x += 1.0;
        }
        if self.held_keys.contains("e") {
            dir.y += 1.0;
        }
        if self.held_keys.contains("q") {
            dir.y -= 1.0;
        }
        dir
    }
}

fn frame_viewport_selection(context: &ActionContext) {
    let framed = context.render().frame_viewport_selection();
    if !framed {
        // The selected node has no transform to frame (a general node). Walk up
        // to its nearest dimensional ancestor and frame that instead; if there is
        // none (a general-rooted file of pure logic), no-op with a status rather
        // than yanking the camera to the origin.
        let selected = context.render().selected_viewport_node_id();
        let ancestor = selected
            .as_deref()
            .and_then(|id| context.session().borrow().frameable_node_id(id));
        let framed_ancestor = ancestor
            .as_deref()
            .map(|id| context.render().frame_viewport_node(id))
            .unwrap_or(false);
        if !framed_ancestor && selected.is_some() {
            context
                .session()
                .borrow_mut()
                .push_console_entry(ConsoleEntry::info(
                    "Nothing to frame: the selected general node has no transform and no \
                     dimensional ancestor to fall back to.",
                    "viewport",
                ));
        } else if !framed_ancestor {
            context.render().frame_viewport_origin();
        }
    }
    context
        .render()
        .request_viewport(VIEWPORT_SINGLE_FRAME_REQUEST);
}

/// Wire the viewport's pointer/scroll/key callbacks (declared on the
/// [`ViewportContract`] global) to the editor camera, using the Unity world-view
/// bindings: Alt+LMB orbit, MMB pan, wheel zoom, RMB look, RMB+WASD/QE fly, F
/// frame.
pub(super) fn wire_viewport_input(surface: ActionSurface<'_>, context: &ActionContext) {
    let window = surface.main_window();
    let input = context.viewport_input();
    let bridge = surface.global::<EditorBridge>();
    let viewport = surface.global::<ViewportContract>();

    // Toolbar transform-tool segmented group -> the session command model. The
    // renderer and all toolbar surfaces are projections of the resulting
    // snapshot, so undo/redo and shortcuts share one source of truth.
    viewport.on_set_tool({
        let context = context.clone();
        let weak = window.as_weak();
        move |tool| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            activate_transform_tool(&context, &window, tool);
            context
                .render()
                .request_viewport(VIEWPORT_SINGLE_FRAME_REQUEST);
        }
    });

    viewport.on_set_viewport_view_mode({
        let context = context.clone();
        let weak = window.as_weak();
        move |mode| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let bridge = window.global::<EditorBridge>();
            let viewport = window.global::<ViewportContract>();
            if !viewport.get_can_use_render_view_mode() {
                bridge.set_viewport_status(SharedString::from(
                    "Viewport view mode failed: project packages do not enable acacia-rendering.",
                ));
                return;
            }
            let Some(mode) = ViewportViewMode::from_index(mode) else {
                bridge.set_viewport_status(SharedString::from(format!(
                    "Viewport view mode failed: unknown mode {mode}"
                )));
                return;
            };
            context.render().set_viewport_view_mode(mode);
            context
                .render()
                .request_viewport(VIEWPORT_SINGLE_FRAME_REQUEST);
            sync_viewport_view_mode(&window, context.ui().floating_windows(), mode);
        }
    });

    viewport.on_set_navigation_overlay_visible({
        let context = context.clone();
        let weak = window.as_weak();
        move |visible| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let viewport = window.global::<ViewportContract>();
            let visible = visible && viewport.get_can_use_navigation_overlay();
            context.render().set_navigation_overlay_visible(visible);
            viewport.set_navigation_overlay_visible(visible);
            context
                .render()
                .request_viewport(VIEWPORT_SINGLE_FRAME_REQUEST);
        }
    });

    viewport.on_viewport_pointer({
        let input = Rc::clone(input);
        let context = context.clone();
        let weak = window.as_weak();
        move |button, kind, alt, shift, control, x, y| {
            // Slint reports pointer positions in panel-logical pixels, but
            // picking, gizmo handles, and the play backend's screen size all
            // live in the render buffer's device-pixel space. Map once here;
            // camera-drag deltas below keep the logical coordinates so drag
            // sensitivity is display-independent.
            let (bx, by) = match weak.upgrade() {
                Some(window) => {
                    let viewport = window.global::<ViewportContract>();
                    let (width, height) = context.render().viewport_size();
                    panel_point_to_buffer_px(
                        viewport.get_viewport_px_width(),
                        viewport.get_viewport_px_height(),
                        window.window().scale_factor(),
                        width,
                        height,
                        x,
                        y,
                    )
                }
                None => (x, y),
            };
            if kind.as_str() == "down" {
                // Plain left-click (no Alt, edit mode): first try to grab a
                // transform-gizmo handle; if none is under the cursor, select the
                // node there instead. A grabbed handle starts a Gizmo drag and
                // suppresses the camera-drag bookkeeping below.
                if button.as_str() == "left"
                    && !alt
                    && !context.session().borrow().play_session_state().is_active()
                {
                    let drag_start = selected_transform(context.session());
                    let grabbed = match drag_start {
                        Some((_, start)) => context
                            .render()
                            .begin_gizmo_drag(bx as f64, by as f64, start),
                        None => false,
                    };
                    if grabbed {
                        context
                            .render()
                            .request_viewport(VIEWPORT_SINGLE_FRAME_REQUEST);
                        let mut input = input.borrow_mut();
                        input.active = Some(DragMode::Gizmo);
                        input.gizmo_start = drag_start;
                        input.last = Some((x, y));
                        return;
                    }
                    let picked = context.render().pick_viewport_node(bx, by);
                    if let Some(window) = weak.upgrade() {
                        // Cmd maps to `control` on macOS; either modifier means
                        // "add to / remove from the existing multi-selection"
                        // since 3D space has no row order to range-select over.
                        let additive = shift || control;
                        if additive {
                            // The multi-selection set is session-authoritative;
                            // toggle the picked node against the snapshot set.
                            let base = context.session().borrow().snapshot().selected_node_ids;
                            let next = viewport_selection_toggle(picked.as_deref(), &base, true);
                            // An additive click on empty space keeps the current
                            // selection; only update when membership changed.
                            if next != base {
                                let next_active =
                                    active_after_selection(&next, picked.as_deref().unwrap_or(""));
                                let mut ordered = vec![next_active.clone()];
                                ordered.extend(
                                    next.into_iter().filter(|node_id| node_id != &next_active),
                                );
                                run_command(&context, &window, move |session| {
                                    session.select_nodes(&ordered)
                                });
                            }
                        } else if let Some(node_id) = picked {
                            // Plain click replaces the selection with the picked
                            // node; the state layer collapses the multi-set.
                            run_command(&context, &window, move |session| {
                                session.select_node(&node_id)
                            });
                        } else {
                            run_command(&context, &window, |session| session.select_nodes(&[]));
                        }
                    }
                }
                let mut input = input.borrow_mut();
                input.active = match button.as_str() {
                    "right" => {
                        input.right_down = true;
                        Some(DragMode::Look)
                    }
                    "middle" => Some(DragMode::Pan),
                    "left" if alt => Some(DragMode::Orbit),
                    _ => None,
                };
                input.last = None;
            } else {
                // up / cancel: end any drag (including a gizmo drag).
                let commit_transform = {
                    let mut input = input.borrow_mut();
                    let commit_transform = if input.active == Some(DragMode::Gizmo) {
                        input.gizmo_start.take()
                    } else {
                        None
                    };
                    input.active = None;
                    input.right_down = false;
                    input.last = None;
                    commit_transform
                };
                context.render().end_gizmo_drag();
                context
                    .render()
                    .request_viewport(VIEWPORT_SINGLE_FRAME_REQUEST);
                if let (Some((id, start)), Some(window)) = (commit_transform, weak.upgrade()) {
                    run_command(&context, &window, move |session| {
                        session.commit_node_transform(
                            &id,
                            start.position,
                            start.rotation,
                            start.scale,
                        )
                    });
                }
            }
        }
    });

    viewport.on_viewport_moved({
        let input = Rc::clone(input);
        let context = context.clone();
        let weak = window.as_weak();
        move |x, y| {
            // Same logical-to-buffer mapping as the pointer handler: absolute
            // positions (gizmo drags, play forwarding) need buffer pixels,
            // while the camera-drag deltas below stay in logical pixels.
            let (bx, by) = match weak.upgrade() {
                Some(window) => {
                    let viewport = window.global::<ViewportContract>();
                    let (width, height) = context.render().viewport_size();
                    panel_point_to_buffer_px(
                        viewport.get_viewport_px_width(),
                        viewport.get_viewport_px_height(),
                        window.window().scale_factor(),
                        width,
                        height,
                        x,
                        y,
                    )
                }
                None => (x, y),
            };
            // While playing, forward cursor motion (with any held buttons) to the
            // running game rather than the editor camera.
            if context.session().borrow().play_session_state().is_active() {
                let buttons = input.borrow().play_buttons.clone();
                let _ = context
                    .session()
                    .borrow_mut()
                    .send_play_pointer(bx, by, &buttons);
                return;
            }
            // A gizmo drag uses the absolute cursor position (not a delta) and
            // drives the selected node's transform rather than the camera.
            if input.borrow().active == Some(DragMode::Gizmo) {
                let (transform, id) = context.render().update_gizmo_drag(bx as f64, by as f64);
                if let (Some(tv), Some(id), Some(window)) = (transform, id, weak.upgrade()) {
                    run_command(&context, &window, move |session| {
                        session.set_node_transform_preview(&id, tv.position, tv.rotation, tv.scale)
                    });
                }
                input.borrow_mut().last = Some((x, y));
                return;
            }

            let (mode, dx, dy) = {
                let mut input = input.borrow_mut();
                let Some(mode) = input.active else {
                    return;
                };
                let (dx, dy) = match input.last {
                    Some((lx, ly)) => (x - lx, y - ly),
                    None => (0.0, 0.0),
                };
                input.last = Some((x, y));
                (mode, dx, dy)
            };
            if dx == 0.0 && dy == 0.0 {
                return;
            }
            match mode {
                DragMode::Orbit => context.render().orbit_viewport(dx, dy),
                DragMode::Pan => context.render().pan_viewport(dx, dy),
                DragMode::Look => context.render().look_viewport(dx, dy),
                // Gizmo drags are handled above; never reaches the camera.
                DragMode::Gizmo => {}
            }
            context
                .render()
                .request_viewport(VIEWPORT_SINGLE_FRAME_REQUEST);
        }
    });

    viewport.on_viewport_scroll({
        let context = context.clone();
        move |dy| {
            context.render().zoom_viewport(dy);
            context
                .render()
                .request_viewport(VIEWPORT_SINGLE_FRAME_REQUEST);
        }
    });

    bridge.on_viewport_frame_selected({
        let context = context.clone();
        move || {
            frame_viewport_selection(&context);
        }
    });

    viewport.on_viewport_key({
        let context = context.clone();
        let input = Rc::clone(input);
        let weak = window.as_weak();
        move |text, pressed| {
            let key = text.to_lowercase();
            if key == "f" {
                if pressed {
                    frame_viewport_selection(&context);
                }
                return;
            }
            // Unity transform-tool hotkeys (Q/W/E/R), but only when not flying -
            // while the right button is held Q/W/E/R mean fly, not tool switch.
            // The command lands in the session first; renderer and toolbar state
            // are then projected from its snapshot.
            if pressed && !input.borrow().right_down {
                let tool = match key.as_str() {
                    "q" => Some(0),
                    "w" => Some(1),
                    "e" => Some(2),
                    "r" => Some(3),
                    _ => None,
                };
                if let Some(tool) = tool {
                    let Some(window) = weak.upgrade() else {
                        return;
                    };
                    activate_transform_tool(&context, &window, tool);
                    context
                        .render()
                        .request_viewport(VIEWPORT_SINGLE_FRAME_REQUEST);
                }
            }
            let mut input = input.borrow_mut();
            if pressed {
                input.held_keys.insert(key);
            } else {
                input.held_keys.remove(&key);
            }
        }
    });

    wire_game_view_input(surface, context, input);
}

/// The selected node's local transform (for seeding a gizmo drag), read from the
/// session snapshot. `None` when nothing is selected.
fn selected_transform(session: &Rc<RefCell<EditorSession>>) -> Option<(String, TransformValues)> {
    let snapshot = session.borrow().snapshot();
    let id = snapshot.selected_node_id.clone();
    if id.is_empty() {
        return None;
    }
    snapshot
        .nodes
        .iter()
        .find(|node| node.id == id)
        .and_then(|node| {
            node.transform_3d_shape()
                .map(|(position, rotation, scale)| {
                    (
                        id,
                        TransformValues {
                            position,
                            rotation,
                            scale,
                        },
                    )
                })
        })
}

fn activate_transform_tool(context: &ActionContext, window: &MainWindow, requested: i32) {
    let id = match requested {
        0 => "select",
        2 => "rotate",
        3 => "scale",
        _ => "move",
    };
    run_command(context, window, |session| session.activate_tool(id));
    sync_active_tool_projection(
        context.session(),
        window,
        context.render(),
        context.ui().floating_windows(),
    );
}

pub(super) fn sync_active_tool_projection(
    session: &Rc<RefCell<EditorSession>>,
    window: &MainWindow,
    render: &RenderCoordinator,
    floating_windows: &FloatingWindows,
) {
    let active_tool = session.borrow().snapshot().active_tool;
    let index = render.set_viewport_tool(&active_tool);
    sync_active_tool_surfaces(window, floating_windows, index);
}

pub(super) fn active_tool_index(tool: &EditorTool) -> i32 {
    match tool {
        EditorTool::Select => 0,
        EditorTool::Move => 1,
        EditorTool::Rotate => 2,
        EditorTool::Scale => 3,
    }
}

pub(super) fn apply_active_tool(renderer: &mut ViewportRenderer, tool: &EditorTool) -> i32 {
    match tool {
        EditorTool::Select => {
            renderer.set_gizmo_visible(false);
            0
        }
        EditorTool::Rotate => {
            renderer.set_gizmo_visible(true);
            renderer.set_gizmo_tool(GizmoTool::Rotate);
            2
        }
        EditorTool::Scale => {
            renderer.set_gizmo_visible(true);
            renderer.set_gizmo_tool(GizmoTool::Scale);
            3
        }
        EditorTool::Move => {
            renderer.set_gizmo_visible(true);
            renderer.set_gizmo_tool(GizmoTool::Move);
            1
        }
    }
}
