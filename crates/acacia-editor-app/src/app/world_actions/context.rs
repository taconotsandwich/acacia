use slint::ComponentHandle;

use crate::EditorBridge;

use super::super::action_surface::ActionSurface;
use super::super::console::push_console_error;
use super::super::surface_sync::sync_hierarchies_surfaces;
use super::super::viewport_surfaces::{
    is_known_viewport_context_kind, set_viewport_context_kind_surfaces,
};
use super::super::{ActionContext, VIEWPORT_SETTLE_FRAME_REQUESTS};

pub(super) fn wire_world_context_actions(surface: ActionSurface<'_>, context: &ActionContext) {
    let window = surface.main_window();
    let bridge = surface.global::<EditorBridge>();
    let actions = surface.global::<crate::EditorActions>();

    actions.on_run_managed_command({
        let context = context.clone();
        let weak = window.as_weak();
        move |command_id| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let command_id = command_id.to_string();
            if let Err(err) = context
                .services()
                .execute_extension_command(command_id.as_str())
            {
                push_console_error(
                    &window,
                    context.session(),
                    context.ui().floating_windows(),
                    format!("managed command '{command_id}' failed: {err}"),
                    "managed editor",
                );
            }
        }
    });

    bridge.on_set_viewport_context({
        let context = context.clone();
        let weak = window.as_weak();
        move |kind| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let kind = kind.to_string();
            if !is_known_viewport_context_kind(kind.as_str()) {
                return;
            }
            set_viewport_context_kind_surfaces(
                &window,
                context.ui().floating_windows(),
                kind.as_str(),
            );
            let snapshot = context.session().borrow().snapshot();
            sync_hierarchies_surfaces(&window, context.ui().floating_windows(), &snapshot);
            context
                .render()
                .request_viewport(VIEWPORT_SETTLE_FRAME_REQUESTS);
        }
    });
}
