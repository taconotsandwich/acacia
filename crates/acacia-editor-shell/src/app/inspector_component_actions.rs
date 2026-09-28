use slint::{ComponentHandle, SharedString};

use crate::{EditorBridge, InspectorContract};

use super::action_surface::ActionSurface;
use super::command_helpers::run_command;
use super::ActionContext;

pub(super) fn wire_component_inspector_actions(
    surface: ActionSurface<'_>,
    context: &ActionContext,
) {
    let window = surface.main_window();
    let panel = surface.global::<crate::InspectorContract>();

    panel.on_attach_component({
        let context = context.clone();
        let weak = window.as_weak();
        move |kind, value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let kind = kind.to_string();
            let value = value.to_string();
            let node_id = window
                .global::<EditorBridge>()
                .get_inspector_target_id()
                .to_string();
            if node_id.is_empty() {
                return;
            }
            window
                .global::<InspectorContract>()
                .set_component_filter(SharedString::new());
            if kind == "Script" {
                run_command(&context, &window, move |session| {
                    session.attach_script_to_node(&node_id, &value)
                });
            } else {
                run_command(&context, &window, move |session| {
                    session.attach_component_to_node(&node_id, &value)
                });
            }
        }
    });

    panel.on_detach_script({
        let context = context.clone();
        let weak = window.as_weak();
        move |script| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let script = script.to_string();
            let node_id = window
                .global::<EditorBridge>()
                .get_inspector_target_id()
                .to_string();
            if node_id.is_empty() {
                return;
            }
            run_command(&context, &window, move |session| {
                session.detach_script_from_node(&node_id, &script)
            });
        }
    });

    panel.on_remove_component({
        let context = context.clone();
        let weak = window.as_weak();
        move |component| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let component = component.to_string();
            let node_id = window
                .global::<EditorBridge>()
                .get_inspector_target_id()
                .to_string();
            if node_id.is_empty() {
                return;
            }
            run_command(&context, &window, move |session| {
                session.remove_component_from_node(&node_id, &component)
            });
        }
    });

    panel.on_reset_component({
        let context = context.clone();
        let weak = window.as_weak();
        move |component| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let component = component.to_string();
            let node_id = window
                .global::<EditorBridge>()
                .get_inspector_target_id()
                .to_string();
            if node_id.is_empty() {
                return;
            }
            run_command(&context, &window, move |session| {
                session.reset_component_on_node(&node_id, &component)
            });
        }
    });

    panel.on_set_section_enabled({
        let context = context.clone();
        let weak = window.as_weak();
        move |section, enabled| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let section = section.to_string();
            let node_id = window
                .global::<EditorBridge>()
                .get_inspector_target_id()
                .to_string();
            if node_id.is_empty() {
                return;
            }
            run_command(&context, &window, move |session| {
                session.set_section_enabled_on_node(&node_id, &section, enabled)
            });
        }
    });
}
