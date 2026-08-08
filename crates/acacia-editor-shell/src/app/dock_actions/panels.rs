use slint::ComponentHandle;

use super::super::action_surface::ActionSurface;
use super::{rollback_failed_float, with_dock_save, with_dock_save_result};
use crate::app::console::push_console_error;
use crate::app::managed_declarations::is_managed_window_id;
use crate::app::ActionContext;

pub(super) fn wire_dock_panel_actions(surface: ActionSurface<'_>, context: &ActionContext) {
    let window = surface.main_window();
    let bridge = surface.global::<crate::EditorActions>();

    bridge.on_toggle_panel({
        let context = context.clone();
        let weak = window.as_weak();
        move |panel| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let panel = panel.to_string();
            let was_floating = context.dock().borrow().is_floating(&panel);
            let was_mounted = context.dock().borrow().is_panel_mounted(&panel);
            with_dock_save(context.dock(), &window, |state| state.toggle_panel(&panel));
            let is_floating = context.dock().borrow().is_floating(&panel);
            let is_mounted = context.dock().borrow().is_panel_mounted(&panel);
            if was_floating && !is_floating {
                context.ui().floating_windows().remove_panel(&panel);
            }
            if !was_floating && is_floating {
                if let Err(error) =
                    context
                        .ui()
                        .floating_windows()
                        .show_panel(&window, &context, panel.as_str())
                {
                    rollback_failed_float(&window, &context, panel.as_str(), error);
                }
            }
            if is_managed_window_id(&context.managed_editor().borrow(), panel.as_str())
                && was_mounted != is_mounted
            {
                let result = if is_mounted {
                    crate::managed_editor::open_window(panel.as_str())
                } else {
                    crate::managed_editor::close_window(panel.as_str())
                };
                if let Err(err) = result {
                    push_console_error(
                        &window,
                        context.session(),
                        context.ui().floating_windows(),
                        format!("managed window '{panel}' lifecycle failed: {err}"),
                        "managed editor",
                    );
                }
            }
        }
    });

    bridge.on_drop_panel({
        let context = context.clone();
        let weak = window.as_weak();
        move |leaf, panel, nx, ny| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            with_dock_save(context.dock(), &window, |state| {
                state.drop_panel(leaf.max(0) as usize, &panel, nx, ny)
            });
        }
    });

    bridge.on_dock_floating_panel({
        let context = context.clone();
        let weak = window.as_weak();
        move |panel| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let panel = panel.to_string();
            let docked = with_dock_save_result(context.dock(), &window, |state| {
                state.dock_floating_panel(panel.as_str())
            });
            if docked {
                context.ui().floating_windows().remove_panel(panel.as_str());
            }
        }
    });
}
