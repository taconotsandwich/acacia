use std::cell::RefCell;
use std::rc::Rc;

use acacia_editor::session::EditorSession;
use slint::{ComponentHandle, SharedString};

use crate::viewport_contract::ViewportViewMode;
use acacia_editor_host::viewport_input::{
    active_tool_index, frame_selection, ViewportKeyAction, ViewportPointer,
};

use crate::{EditorBridge, MainWindow, ViewportContract};

use super::action_surface::ActionSurface;
use super::command_helpers::run_command;
use super::floating_windows::FloatingWindows;
use super::game_view_input::wire_game_view_input;
use super::viewport_surfaces::{sync_active_tool_surfaces, sync_viewport_view_mode};
use super::{apply_refresh, ActionContext, RenderCoordinator, VIEWPORT_SINGLE_FRAME_REQUEST};
use acacia_editor_host::game_view_metrics::panel_point_to_buffer_px;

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
            context.ui().floating_windows().for_each(|floating| {
                floating
                    .global::<ViewportContract>()
                    .set_navigation_overlay_visible(visible)
            });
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
            let Some(window) = weak.upgrade() else {
                return;
            };
            // Slint reports pointer positions in panel-logical pixels, but
            // picking, gizmo handles, and the play backend's screen size all
            // live in the render buffer's device-pixel space. Map once here;
            // camera-drag deltas below keep the logical coordinates so drag
            // sensitivity is display-independent.
            let (bx, by) = {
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
            };
            let result = input.borrow_mut().pointer_event(
                &mut context.session().borrow_mut(),
                context.render(),
                ViewportPointer {
                    button: button.as_str(),
                    pressed: kind.as_str() == "down",
                    alt,
                    additive: shift || control,
                    position: [x, y],
                    buffer_position: [bx, by],
                },
            );
            if let Some(result) = result {
                apply_refresh(&window, &context, &result.refresh_hints);
            }
        }
    });

    viewport.on_viewport_moved({
        let input = Rc::clone(input);
        let context = context.clone();
        let weak = window.as_weak();
        move |x, y| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            // Same logical-to-buffer mapping as the pointer handler: absolute
            // positions (gizmo drags, play forwarding) need buffer pixels,
            // while the camera-drag deltas below stay in logical pixels.
            let (bx, by) = {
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
            };
            let result = input.borrow_mut().move_pointer(
                &mut context.session().borrow_mut(),
                context.render(),
                [x, y],
                [bx, by],
            );
            if let Some(result) = result {
                apply_refresh(&window, &context, &result.refresh_hints);
            }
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
            frame_selection(&mut context.session().borrow_mut(), context.render());
        }
    });

    viewport.on_viewport_key({
        let context = context.clone();
        let input = Rc::clone(input);
        let weak = window.as_weak();
        move |text, pressed| {
            let action = input.borrow_mut().key(text.as_str(), pressed);
            match action {
                ViewportKeyAction::Frame => {
                    frame_selection(&mut context.session().borrow_mut(), context.render())
                }
                ViewportKeyAction::Tool(tool) => {
                    let Some(window) = weak.upgrade() else {
                        return;
                    };
                    activate_transform_tool(&context, &window, active_tool_index(&tool));
                    context
                        .render()
                        .request_viewport(VIEWPORT_SINGLE_FRAME_REQUEST);
                }
                ViewportKeyAction::None => {}
            }
        }
    });

    wire_game_view_input(surface, context, input);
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
