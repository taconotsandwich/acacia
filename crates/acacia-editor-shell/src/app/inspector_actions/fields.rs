use std::cell::RefCell;
use std::rc::Rc;

use acacia_editor::host::EditorHost;
use acacia_editor::service::EditorCommandResult;
use acacia_editor_runtime::RuntimePlayBackend;
use slint::ComponentHandle;

use crate::{EditorBridge, MainWindow};

use super::super::command_helpers::{
    apply_live_node_edit, note_settings_apply_on_next_play, run_command,
};
use super::super::inspector_helpers::{
    array_path_from_field_key, component_array_op_from, inspector_row_stamp,
};
use super::super::surface_sync::set_inspector_field_error_surfaces;

/// Report a field commit's outcome onto the shared inspector-field-error
/// bridge state: a failure stamps the row so its widget (FlatField/ChannelField)
/// shows the error border/tooltip; a success clears whatever error is
/// currently shown. There is only one error surface at a time (see
/// `inspector-field-error-stamp`'s doc comment in bridge.slint), so a later
/// successful edit anywhere clears a still-showing earlier failure.
fn report_field_commit(
    window: &MainWindow,
    result: &EditorCommandResult,
    target_id: &str,
    target_type: &str,
    component: &str,
    field_key: &str,
) {
    if result.is_success() {
        set_inspector_field_error_surfaces(window, "", "");
    } else {
        let stamp = inspector_row_stamp(target_id, target_type, component, field_key);
        set_inspector_field_error_surfaces(window, &stamp, &result.message);
    }
}

pub(super) fn wire_inspector_field_actions(
    window: &MainWindow,
    host: &Rc<RefCell<EditorHost>>,
    play_backend: &Rc<RefCell<RuntimePlayBackend>>,
    playing: &Rc<RefCell<bool>>,
) {
    let bridge = window.global::<crate::EditorActions>();

    bridge.on_rename_node({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |name| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let node_id = window
                .global::<EditorBridge>()
                .get_inspector_target_id()
                .to_string();
            if node_id.is_empty() {
                return;
            }
            let name = name.to_string();
            run_command(&host, &window, move |service| {
                service.rename_node(&node_id, &name)
            });
        }
    });

    bridge.on_edit_transform_field({
        let host = Rc::clone(host);
        let play_backend = Rc::clone(play_backend);
        let weak = window.as_weak();
        move |field, value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let node_id = window
                .global::<EditorBridge>()
                .get_inspector_target_id()
                .to_string();
            if node_id.is_empty() {
                return;
            }
            let field = field.to_string();
            let value = value.to_string();
            let live_node_id = node_id.clone();
            let field_for_report = field.clone();
            let result = run_command(&host, &window, move |service| {
                service.set_node_transform_field(&node_id, &field, &value)
            });
            report_field_commit(
                &window,
                &result,
                &live_node_id,
                "node",
                "",
                &field_for_report,
            );
            apply_live_node_edit(&window, &host, &play_backend, &live_node_id, &result);
        }
    });

    bridge.on_edit_component_field({
        let host = Rc::clone(host);
        let play_backend = Rc::clone(play_backend);
        let weak = window.as_weak();
        move |component, field, value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let node_id = window
                .global::<EditorBridge>()
                .get_inspector_target_id()
                .to_string();
            if node_id.is_empty() {
                return;
            }
            let component = component.to_string();
            let field = field.to_string();
            let value = value.to_string();
            let live_node_id = node_id.clone();
            let component_for_report = component.clone();
            let field_for_report = field.clone();
            let result = run_command(&host, &window, move |service| {
                service.set_node_component_field(&node_id, &component, &field, &value)
            });
            report_field_commit(
                &window,
                &result,
                &live_node_id,
                "node",
                &component_for_report,
                &field_for_report,
            );
            apply_live_node_edit(&window, &host, &play_backend, &live_node_id, &result);
        }
    });

    bridge.on_edit_array({
        let host = Rc::clone(host);
        let play_backend = Rc::clone(play_backend);
        let weak = window.as_weak();
        move |route, node_id, component, field_key, op, index| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let node_id = node_id.to_string();
            if node_id.is_empty() {
                return;
            }
            let Some(array_op) = component_array_op_from(&op, index) else {
                return;
            };
            let route = route.to_string();
            let component = component.to_string();
            let path = array_path_from_field_key(&field_key).to_string();
            let live_node_id = node_id.clone();
            let result = run_command(&host, &window, move |service| {
                if route == "script" {
                    service.mutate_node_script_array(&node_id, &component, &path, array_op)
                } else {
                    service.mutate_node_component_array(&node_id, &component, &path, array_op)
                }
            });
            apply_live_node_edit(&window, &host, &play_backend, &live_node_id, &result);
        }
    });

    bridge.on_edit_script_field({
        let host = Rc::clone(host);
        let play_backend = Rc::clone(play_backend);
        let weak = window.as_weak();
        move |script, field, value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let node_id = window
                .global::<EditorBridge>()
                .get_inspector_target_id()
                .to_string();
            if node_id.is_empty() {
                return;
            }
            let script = script.to_string();
            let field = field.to_string();
            let value = value.to_string();
            let live_node_id = node_id.clone();
            let script_for_report = script.clone();
            let field_for_report = field.clone();
            let result = run_command(&host, &window, move |service| {
                service.set_node_script_field(&node_id, &script, &field, &value)
            });
            report_field_commit(
                &window,
                &result,
                &live_node_id,
                "node",
                &script_for_report,
                &field_for_report,
            );
            apply_live_node_edit(&window, &host, &play_backend, &live_node_id, &result);
        }
    });

    bridge.on_edit_reference_type({
        let host = Rc::clone(host);
        let play_backend = Rc::clone(play_backend);
        let weak = window.as_weak();
        move |owner, field, type_id, script| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let node_id = window
                .global::<EditorBridge>()
                .get_inspector_target_id()
                .to_string();
            if node_id.is_empty() {
                return;
            }
            let owner = owner.to_string();
            let field = field.to_string();
            let Ok(type_id) = type_id.as_str().parse::<u64>() else {
                return;
            };
            let selected_type = (type_id != 0).then_some(type_id);
            let live_node_id = node_id.clone();
            let owner_for_report = owner.clone();
            let field_for_report = field.clone();
            let result = run_command(&host, &window, move |service| {
                if script {
                    service.set_node_script_reference_type(&node_id, &owner, &field, selected_type)
                } else {
                    service.set_node_component_reference_type(
                        &node_id,
                        &owner,
                        &field,
                        selected_type,
                    )
                }
            });
            report_field_commit(
                &window,
                &result,
                &live_node_id,
                "node",
                &owner_for_report,
                &field_for_report,
            );
            apply_live_node_edit(&window, &host, &play_backend, &live_node_id, &result);
        }
    });

    bridge.on_edit_asset_field({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |field, value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let asset_id = window
                .global::<EditorBridge>()
                .get_inspector_target_id()
                .to_string();
            if asset_id.is_empty() {
                return;
            }
            let field = field.to_string();
            let value = value.to_string();
            let asset_id_for_report = asset_id.clone();
            let field_for_report = field.clone();
            let result = run_command(&host, &window, move |service| {
                service.set_asset_field(&asset_id, &field, &value)
            });
            report_field_commit(
                &window,
                &result,
                &asset_id_for_report,
                "asset",
                "",
                &field_for_report,
            );
        }
    });

    bridge.on_edit_project_setting({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        let playing = Rc::clone(playing);
        move |field, value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let field = field.to_string();
            let value = value.to_string();
            let playing_now = *playing.borrow();
            run_command(&host, &window, move |service| {
                let result = service.set_project_setting(&field, &value);
                note_settings_apply_on_next_play(service, &result, playing_now);
                result
            });
        }
    });
}
