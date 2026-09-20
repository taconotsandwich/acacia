use slint::ComponentHandle;

use super::super::action_surface::ActionSurface;
use super::super::command_helpers::run_command;
use super::super::surface_sync::sync_inspector_surfaces;
use super::super::ActionContext;

pub(super) fn wire_inspector_view_actions(surface: ActionSurface<'_>, context: &ActionContext) {
    let window = surface.main_window();
    let panel = surface.global::<crate::InspectorContract>();

    panel.on_set_inspector_locked({
        let context = context.clone();
        let weak = window.as_weak();
        move |locked| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&context, &window, move |session| {
                session.set_inspector_locked(locked)
            });
        }
    });

    panel.on_set_inspector_debug({
        let context = context.clone();
        let weak = window.as_weak();
        move |debug| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&context, &window, move |session| {
                session.set_inspector_debug(debug)
            });
        }
    });

    panel.on_component_filter_changed({
        let context = context.clone();
        let weak = window.as_weak();
        move |value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            context
                .session()
                .borrow_mut()
                .presentation_mut()
                .inspector
                .component_filter = value.to_string();
            let snapshot = context.session().borrow().snapshot();
            sync_inspector_surfaces(&window, context.ui().floating_windows(), &snapshot);
        }
    });

    panel.on_toggle_section_fold({
        let context = context.clone();
        let weak = window.as_weak();
        move |fold_key| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let fold_key = fold_key.to_string();
            run_command(&context, &window, move |session| {
                session.toggle_section_fold(&fold_key)
            });
        }
    });

    panel.on_set_all_sections_folded({
        let context = context.clone();
        let weak = window.as_weak();
        move |collapsed| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&context, &window, move |session| {
                session.set_all_sections_folded(collapsed)
            });
        }
    });
}
