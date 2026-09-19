use slint::ComponentHandle;

use super::super::action_surface::ActionSurface;
use super::{with_dock, with_dock_save};
use crate::app::viewport_context::sync_viewport_context_from_dock;
use crate::app::ActionContext;

pub(super) fn wire_dock_layout_actions(surface: ActionSurface<'_>, context: &ActionContext) {
    let window = surface.main_window();
    let bridge = surface.global::<crate::EditorActions>();

    bridge.on_dock_area_resized({
        let context = context.clone();
        let weak = window.as_weak();
        move |w, h| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            with_dock(&context, &window, |state| state.set_area(w, h));
        }
    });

    bridge.on_dock_area_origin({
        let context = context.clone();
        move |x, y| {
            context.dock().borrow_mut().set_area_origin(x, y);
        }
    });

    bridge.on_select_tab({
        let context = context.clone();
        let weak = window.as_weak();
        move |leaf, tab| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            with_dock_save(&context, &window, |state| {
                state.select_tab(leaf.max(0) as usize, tab.max(0) as usize)
            });
            sync_viewport_context_from_dock(
                &window,
                context.dock(),
                context.session(),
                context.render(),
                context.ui().floating_windows(),
            );
        }
    });

    bridge.on_begin_splitter({
        let context = context.clone();
        let weak = window.as_weak();
        move |index, cursor| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            with_dock(&context, &window, |state| {
                state.begin_splitter_drag(index.max(0) as usize, cursor)
            });
        }
    });

    bridge.on_move_splitter({
        let context = context.clone();
        let weak = window.as_weak();
        move |cursor| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            with_dock(&context, &window, |state| {
                state.update_splitter_drag(cursor)
            });
        }
    });
    bridge.on_end_splitter({
        let context = context.clone();
        move || {
            if context.dock().borrow_mut().finish_splitter_drag() {
                super::report_layout_save(context.dock().borrow().save());
            }
        }
    });

    bridge.on_reset_layout({
        let context = context.clone();
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            with_dock_save(&context, &window, |state| state.reset());
            super::super::surface_sync::clear_panel_drag(&window, context.ui().floating_windows());
        }
    });

    bridge.on_save_layout({
        let context = context.clone();
        move || {
            super::report_layout_save(context.dock().borrow().save());
        }
    });
}
