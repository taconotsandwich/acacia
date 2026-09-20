use super::action_surface::ActionSurface;
use super::command_helpers::run_command;
use super::ActionContext;
use acacia_editor::session::InspectorNodeAction;
use slint::ComponentHandle;

pub(super) fn wire_component_inspector_actions(
    surface: ActionSurface<'_>,
    context: &ActionContext,
) {
    let window = surface.main_window();
    let panel = surface.global::<crate::InspectorContract>();
    panel.on_attach_component({
        let context = context.clone();
        let weak = window.as_weak();
        move |stamp, kind, value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let action = match kind.as_str() {
                "Script" => InspectorNodeAction::AttachScript(value.as_str()),
                "Component" => InspectorNodeAction::AttachComponent(value.as_str()),
                _ => return,
            };
            run_command(&context, &window, |session| {
                session.act_on_inspector_node(stamp.as_str(), action)
            });
        }
    });
    panel.on_detach_script({
        let context = context.clone();
        let weak = window.as_weak();
        move |stamp, script| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&context, &window, |session| {
                session.act_on_inspector_node(
                    stamp.as_str(),
                    InspectorNodeAction::DetachScript(script.as_str()),
                )
            });
        }
    });
    panel.on_remove_component({
        let context = context.clone();
        let weak = window.as_weak();
        move |stamp, component| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&context, &window, |session| {
                session.act_on_inspector_node(
                    stamp.as_str(),
                    InspectorNodeAction::RemoveComponent(component.as_str()),
                )
            });
        }
    });
    panel.on_reset_component({
        let context = context.clone();
        let weak = window.as_weak();
        move |stamp, component| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&context, &window, |session| {
                session.act_on_inspector_node(
                    stamp.as_str(),
                    InspectorNodeAction::ResetComponent(component.as_str()),
                )
            });
        }
    });
    panel.on_set_section_enabled({
        let context = context.clone();
        let weak = window.as_weak();
        move |stamp, section, enabled| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&context, &window, |session| {
                session.act_on_inspector_node(
                    stamp.as_str(),
                    InspectorNodeAction::SetSectionEnabled {
                        section: section.as_str(),
                        enabled,
                    },
                )
            });
        }
    });
}
