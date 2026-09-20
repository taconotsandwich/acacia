use slint::ComponentHandle;

use acacia_editor::session::InspectorNodeAction;

use super::super::action_surface::ActionSurface;
use super::super::command_helpers::run_command;
use super::super::ActionContext;

pub(super) fn wire_instance_override_actions(surface: ActionSurface<'_>, context: &ActionContext) {
    let window = surface.main_window();
    let panel = surface.global::<crate::InspectorContract>();

    panel.on_revert_field({
        let context = context.clone();
        let weak = window.as_weak();
        move |stamp, component, field| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let component = component.to_string();
            let field = field.to_string();
            run_command(&context, &window, move |session| {
                session.act_on_inspector_node(
                    stamp.as_str(),
                    InspectorNodeAction::RevertProperty {
                        component: &component,
                        field: &field,
                    },
                )
            });
        }
    });

    panel.on_revert_all({
        let context = context.clone();
        let weak = window.as_weak();
        move |stamp| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&context, &window, move |session| {
                session.act_on_inspector_node(stamp.as_str(), InspectorNodeAction::RevertAll)
            });
        }
    });
}
