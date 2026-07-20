use slint::ComponentHandle;

use crate::{EditorBridge, MainWindow};

use super::super::command_helpers::run_command;
use super::super::ActionContext;

pub(super) fn wire_instance_override_actions(window: &MainWindow, context: &ActionContext) {
    let bridge = window.global::<crate::EditorActions>();

    bridge.on_revert_field({
        let context = context.clone();
        let weak = window.as_weak();
        move |component, field| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let component = component.to_string();
            let field = field.to_string();
            let entity = window
                .global::<EditorBridge>()
                .get_inspector_target_id()
                .to_string();
            if entity.is_empty() {
                return;
            }
            run_command(&context, &window, move |session| {
                session.revert_instance_property(&entity, &component, &field)
            });
        }
    });

    bridge.on_revert_all({
        let context = context.clone();
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let entity = window
                .global::<EditorBridge>()
                .get_inspector_target_id()
                .to_string();
            if entity.is_empty() {
                return;
            }
            run_command(&context, &window, move |session| {
                session.revert_all_instance_overrides(&entity)
            });
        }
    });
}
