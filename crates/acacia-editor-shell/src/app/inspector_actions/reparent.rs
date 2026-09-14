use super::super::action_surface::ActionSurface;
use super::super::command_helpers::run_command;
use super::super::ActionContext;
use slint::ComponentHandle;

pub(super) fn wire_inspector_reparent_actions(surface: ActionSurface<'_>, context: &ActionContext) {
    let window = surface.main_window();
    let panel = surface.global::<crate::WorldHierarchyContract>();
    panel.on_mark_reparent_source({
        let context = context.clone();
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&context, &window, |session| session.mark_reparent_source());
        }
    });
    panel.on_move_into_selected({
        let context = context.clone();
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&context, &window, |session| {
                session.move_marked_node_into_selected()
            });
        }
    });
}
