use slint::ComponentHandle;

use super::super::action_surface::ActionSurface;
use super::with_dock_save;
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
            with_dock_save(&context, &window, |state| state.toggle_panel(&panel));
        }
    });

    bridge.on_drop_panel({
        let context = context.clone();
        let weak = window.as_weak();
        move |leaf, panel, nx, ny| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            with_dock_save(&context, &window, |state| {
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
            with_dock_save(&context, &window, |state| {
                state.close_floating_window(panel.as_str());
            });
        }
    });
}
