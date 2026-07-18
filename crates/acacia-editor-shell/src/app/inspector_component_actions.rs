use std::cell::RefCell;
use std::rc::Rc;

use acacia_editor::host::EditorHost;
use slint::{ComponentHandle, SharedString};

use crate::{EditorBridge, MainWindow};

use super::command_helpers::run_command;

pub(super) fn wire_component_inspector_actions(
    window: &MainWindow,
    host: &Rc<RefCell<EditorHost>>,
) {
    let actions = window.global::<crate::EditorActions>();

    actions.on_attach_component({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |kind, value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let kind = kind.to_string();
            let value = value.to_string();
            let bridge = window.global::<EditorBridge>();
            let node_id = bridge.get_inspector_target_id().to_string();
            if node_id.is_empty() {
                return;
            }
            bridge.set_component_filter(SharedString::new());
            if kind == "Script" {
                run_command(&host, &window, move |service| {
                    service.attach_script_to_node(&node_id, &value)
                });
            } else {
                run_command(&host, &window, move |service| {
                    service.attach_component_to_node(&node_id, &value)
                });
            }
        }
    });

    actions.on_detach_script({
        let host = Rc::clone(host);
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
            run_command(&host, &window, move |service| {
                service.detach_script_from_node(&node_id, &script)
            });
        }
    });

    actions.on_remove_component({
        let host = Rc::clone(host);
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
            run_command(&host, &window, move |service| {
                service.remove_component_from_node(&node_id, &component)
            });
        }
    });

    actions.on_reset_component({
        let host = Rc::clone(host);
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
            run_command(&host, &window, move |service| {
                service.reset_component_on_node(&node_id, &component)
            });
        }
    });

    actions.on_set_script_enabled({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |script, enabled| {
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
            run_command(&host, &window, move |service| {
                service.set_script_enabled_on_node(&node_id, &script, enabled)
            });
        }
    });
}
