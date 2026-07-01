use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use acacia_editor::host::EditorHost;
use acacia_editor::play::PlayModeBackend;
use acacia_editor::state::ConsoleEntry;
use acacia_editor_runtime::RuntimePlayBackend;
use glam::Vec3;
use slint::{ComponentHandle, SharedString};

use crate::viewport_contract::{GizmoTool, TransformValues, ViewportRenderer, ViewportViewMode};

use crate::{EditorBridge, MainWindow};

use super::command_helpers::run_command;
use super::game_view::panel_point_to_buffer_px;
use super::game_view_input::wire_game_view_input;
use super::selection_helpers::{active_after_selection, viewport_selection_toggle};
use super::viewport_surfaces::sync_viewport_view_mode;
use super::{request_viewport_frames, VIEWPORT_SINGLE_FRAME_REQUEST};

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

fn frame_viewport_selection(
    host: &Rc<RefCell<EditorHost>>,
    renderer: &Rc<RefCell<ViewportRenderer>>,
    viewport_frame_requests: &Rc<RefCell<u8>>,
) {
    let framed = renderer.borrow_mut().frame_selected();
    if !framed {
        // The selected node has no transform to frame (a general node). Walk up
        // to its nearest dimensional ancestor and frame that instead; if there is
        // none (a general-rooted file of pure logic), no-op with a status rather
        // than yanking the camera to the origin.
        let selected = renderer.borrow().selected_node_id().map(str::to_string);
        let ancestor = selected
            .as_deref()
            .and_then(|id| host.borrow().service().frameable_node_id(id));
        let framed_ancestor = ancestor
            .as_deref()
            .map(|id| renderer.borrow_mut().frame_node(id))
            .unwrap_or(false);
        if !framed_ancestor && selected.is_some() {
            host.borrow_mut()
                .service_mut()
                .push_console_entry(ConsoleEntry::info(
                    "Nothing to frame: the selected general node has no transform and no \
                     dimensional ancestor to fall back to.",
                    "viewport",
                ));
        } else if !framed_ancestor {
            renderer.borrow_mut().frame_origin();
        }
    }
    request_viewport_frames(viewport_frame_requests, VIEWPORT_SINGLE_FRAME_REQUEST);
}

/// Wire the viewport's pointer/scroll/key callbacks (declared on the
/// [`EditorBridge`] global) to the editor camera, using the Unity world-view
/// bindings: Alt+LMB orbit, MMB pan, wheel zoom, RMB look, RMB+WASD/QE fly, F
/// frame.
pub(super) fn wire_viewport_input(
    window: &MainWindow,
    host: &Rc<RefCell<EditorHost>>,
    renderer: &Rc<RefCell<ViewportRenderer>>,
    input: &Rc<RefCell<ViewportInput>>,
    playing: &Rc<RefCell<bool>>,
    play_backend: &Rc<RefCell<RuntimePlayBackend>>,
    viewport_frame_requests: &Rc<RefCell<u8>>,
) {
    let bridge = window.global::<EditorBridge>();
    let actions = window.global::<crate::EditorActions>();

    // Toolbar transform-tool segmented group -> renderer gizmo tool + visibility.
    // Normalizes the index and writes it back so the toolbar highlight matches.
    actions.on_set_tool({
        let renderer = Rc::clone(renderer);
        let viewport_frame_requests = Rc::clone(viewport_frame_requests);
        let weak = window.as_weak();
        move |tool| {
            let applied = apply_transform_tool(&renderer, tool);
            request_viewport_frames(&viewport_frame_requests, VIEWPORT_SINGLE_FRAME_REQUEST);
            if let Some(window) = weak.upgrade() {
                window.global::<EditorBridge>().set_active_tool(applied);
            }
        }
    });

    bridge.on_set_viewport_view_mode({
        let renderer = Rc::clone(renderer);
        let viewport_frame_requests = Rc::clone(viewport_frame_requests);
        let weak = window.as_weak();
        move |mode| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let bridge = window.global::<EditorBridge>();
            if !bridge.get_can_use_render_view_mode() {
                bridge.set_viewport_status(SharedString::from(
                    "Viewport view mode failed: project packages do not enable acacia-render.",
                ));
                return;
            }
            let Some(mode) = ViewportViewMode::from_index(mode) else {
                bridge.set_viewport_status(SharedString::from(format!(
                    "Viewport view mode failed: unknown mode {mode}"
                )));
                return;
            };
            renderer.borrow_mut().set_view_mode(mode);
            request_viewport_frames(&viewport_frame_requests, VIEWPORT_SINGLE_FRAME_REQUEST);
            sync_viewport_view_mode(&window, mode);
        }
    });

    bridge.on_set_navigation_overlay_visible({
        let renderer = Rc::clone(renderer);
        let viewport_frame_requests = Rc::clone(viewport_frame_requests);
        let weak = window.as_weak();
        move |visible| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let bridge = window.global::<EditorBridge>();
            let visible = visible && bridge.get_can_use_navigation_overlay();
            renderer
                .borrow_mut()
                .set_navigation_overlay_visible(visible);
            bridge.set_navigation_overlay_visible(visible);
            request_viewport_frames(&viewport_frame_requests, VIEWPORT_SINGLE_FRAME_REQUEST);
        }
    });

    bridge.on_viewport_pointer({
        let input = Rc::clone(input);
        let host = Rc::clone(host);
        let renderer = Rc::clone(renderer);
        let playing = Rc::clone(playing);
        let viewport_frame_requests = Rc::clone(viewport_frame_requests);
        let weak = window.as_weak();
        move |button, kind, alt, shift, control, x, y| {
            // Slint reports pointer positions in panel-logical pixels, but
            // picking, gizmo handles, and the play backend's screen size all
            // live in the render buffer's device-pixel space. Map once here;
            // camera-drag deltas below keep the logical coordinates so drag
            // sensitivity is display-independent.
            let (bx, by) = match weak.upgrade() {
                Some(window) => {
                    let bridge = window.global::<EditorBridge>();
                    let r = renderer.borrow();
                    panel_point_to_buffer_px(
                        bridge.get_viewport_px_width(),
                        bridge.get_viewport_px_height(),
                        window.window().scale_factor(),
                        r.width(),
                        r.height(),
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
                if button.as_str() == "left" && !alt && !*playing.borrow() {
                    let drag_start = selected_transform(&host);
                    let grabbed = match drag_start {
                        Some((_, start)) => renderer
                            .borrow_mut()
                            .try_begin_gizmo_drag(bx as f64, by as f64, start),
                        None => false,
                    };
                    if grabbed {
                        request_viewport_frames(
                            &viewport_frame_requests,
                            VIEWPORT_SINGLE_FRAME_REQUEST,
                        );
                        let mut input = input.borrow_mut();
                        input.active = Some(DragMode::Gizmo);
                        input.gizmo_start = drag_start;
                        input.last = Some((x, y));
                        return;
                    }
                    let picked = renderer.borrow().pick_node_at(bx, by);
                    if let Some(window) = weak.upgrade() {
                        // Cmd maps to `control` on macOS; either modifier means
                        // "add to / remove from the existing multi-selection"
                        // since 3D space has no row order to range-select over.
                        let additive = shift || control;
                        if additive {
                            // The multi-selection set is service-authoritative;
                            // toggle the picked node against the snapshot set.
                            let base = host.borrow().service().snapshot().selected_node_ids;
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
                                run_command(&host, &window, move |service| {
                                    service.select_nodes(&ordered)
                                });
                            }
                        } else if let Some(node_id) = picked {
                            // Plain click replaces the selection with the picked
                            // node; the state layer collapses the multi-set.
                            run_command(&host, &window, move |service| {
                                service.select_node(&node_id)
                            });
                        } else {
                            run_command(&host, &window, |service| service.select_nodes(&[]));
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
                renderer.borrow_mut().end_gizmo_drag();
                request_viewport_frames(&viewport_frame_requests, VIEWPORT_SINGLE_FRAME_REQUEST);
                if let (Some((id, start)), Some(window)) = (commit_transform, weak.upgrade()) {
                    run_command(&host, &window, move |service| {
                        service.commit_node_transform(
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

    bridge.on_viewport_moved({
        let input = Rc::clone(input);
        let renderer = Rc::clone(renderer);
        let host = Rc::clone(host);
        let playing = Rc::clone(playing);
        let play_backend = Rc::clone(play_backend);
        let viewport_frame_requests = Rc::clone(viewport_frame_requests);
        let weak = window.as_weak();
        move |x, y| {
            // Same logical-to-buffer mapping as the pointer handler: absolute
            // positions (gizmo drags, play forwarding) need buffer pixels,
            // while the camera-drag deltas below stay in logical pixels.
            let (bx, by) = match weak.upgrade() {
                Some(window) => {
                    let bridge = window.global::<EditorBridge>();
                    let r = renderer.borrow();
                    panel_point_to_buffer_px(
                        bridge.get_viewport_px_width(),
                        bridge.get_viewport_px_height(),
                        window.window().scale_factor(),
                        r.width(),
                        r.height(),
                        x,
                        y,
                    )
                }
                None => (x, y),
            };
            // While playing, forward cursor motion (with any held buttons) to the
            // running game rather than the editor camera.
            if *playing.borrow() {
                let buttons = input.borrow().play_buttons.clone();
                let _ = play_backend.borrow_mut().send_pointer(bx, by, &buttons);
                return;
            }
            // A gizmo drag uses the absolute cursor position (not a delta) and
            // drives the selected node's transform rather than the camera.
            if input.borrow().active == Some(DragMode::Gizmo) {
                let (transform, id) = {
                    let renderer = renderer.borrow();
                    (
                        renderer.gizmo_drag_to(bx as f64, by as f64),
                        renderer.selected_node_id().map(str::to_string),
                    )
                };
                if let (Some(tv), Some(id), Some(window)) = (transform, id, weak.upgrade()) {
                    run_command(&host, &window, move |service| {
                        service.set_node_transform_preview(&id, tv.position, tv.rotation, tv.scale)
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
                DragMode::Orbit => renderer.borrow_mut().orbit_view(dx, dy),
                DragMode::Pan => renderer.borrow_mut().pan_view(dx, dy),
                DragMode::Look => renderer.borrow_mut().look_view(dx, dy),
                // Gizmo drags are handled above; never reaches the camera.
                DragMode::Gizmo => {}
            }
            request_viewport_frames(&viewport_frame_requests, VIEWPORT_SINGLE_FRAME_REQUEST);
        }
    });

    bridge.on_viewport_scroll({
        let renderer = Rc::clone(renderer);
        let viewport_frame_requests = Rc::clone(viewport_frame_requests);
        move |dy| {
            renderer.borrow_mut().zoom_view(dy);
            request_viewport_frames(&viewport_frame_requests, VIEWPORT_SINGLE_FRAME_REQUEST);
        }
    });

    bridge.on_viewport_frame_selected({
        let host = Rc::clone(host);
        let renderer = Rc::clone(renderer);
        let viewport_frame_requests = Rc::clone(viewport_frame_requests);
        move || {
            frame_viewport_selection(&host, &renderer, &viewport_frame_requests);
        }
    });

    bridge.on_viewport_key({
        let host = Rc::clone(host);
        let input = Rc::clone(input);
        let renderer = Rc::clone(renderer);
        let viewport_frame_requests = Rc::clone(viewport_frame_requests);
        let weak = window.as_weak();
        move |text, pressed| {
            let key = text.to_lowercase();
            if key == "f" {
                if pressed {
                    frame_viewport_selection(&host, &renderer, &viewport_frame_requests);
                }
                return;
            }
            // Unity transform-tool hotkeys (Q/W/E/R), but only when not flying -
            // while the right button is held Q/W/E/R mean fly, not tool switch.
            // Keep the toolbar's segmented highlight in sync by writing the
            // applied tool index back onto the bridge.
            if pressed && !input.borrow().right_down {
                let tool = match key.as_str() {
                    "q" => Some(0),
                    "w" => Some(1),
                    "e" => Some(2),
                    "r" => Some(3),
                    _ => None,
                };
                if let Some(tool) = tool {
                    let applied = apply_transform_tool(&renderer, tool);
                    request_viewport_frames(
                        &viewport_frame_requests,
                        VIEWPORT_SINGLE_FRAME_REQUEST,
                    );
                    if let Some(window) = weak.upgrade() {
                        window.global::<EditorBridge>().set_active_tool(applied);
                    }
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

    wire_game_view_input(window, input, playing, play_backend);
}

/// The selected node's local transform (for seeding a gizmo drag), read from the
/// host snapshot. `None` when nothing is selected.
fn selected_transform(host: &Rc<RefCell<EditorHost>>) -> Option<(String, TransformValues)> {
    let snapshot = host.borrow().service().snapshot();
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

/// Apply a toolbar transform-tool index to the renderer and return the
/// normalized index actually applied (the toolbar highlight binds to it):
/// 0 = Select (gizmo hidden, click picks only), 1 = Move, 2 = Rotate, 3 = Scale.
/// Unknown values clamp to Move so the toolbar and renderer never disagree.
pub(super) fn apply_transform_tool(renderer: &Rc<RefCell<ViewportRenderer>>, tool: i32) -> i32 {
    let mut renderer = renderer.borrow_mut();
    match tool {
        0 => {
            renderer.set_gizmo_visible(false);
            0
        }
        2 => {
            renderer.set_gizmo_visible(true);
            renderer.set_gizmo_tool(GizmoTool::Rotate);
            2
        }
        3 => {
            renderer.set_gizmo_visible(true);
            renderer.set_gizmo_tool(GizmoTool::Scale);
            3
        }
        _ => {
            renderer.set_gizmo_visible(true);
            renderer.set_gizmo_tool(GizmoTool::Move);
            1
        }
    }
}
