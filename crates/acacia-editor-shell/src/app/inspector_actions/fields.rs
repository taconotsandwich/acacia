use acacia_editor::session::EditorCommandResult;
use slint::ComponentHandle;

use crate::{EditorBridge, MainWindow};

use super::super::action_surface::ActionSurface;
use super::super::command_helpers::{
    apply_live_node_edit, note_settings_apply_on_next_play, run_command,
};
use super::super::floating_windows::FloatingWindows;
use super::super::inspector_helpers::{
    array_path_from_field_key, component_array_op_from, inspector_row_stamp,
};
use super::super::surface_sync::set_inspector_field_error_surfaces;
use super::super::ActionContext;

trait ReferenceTypeEditor {
    type Output;

    fn set_component_reference_type(
        &mut self,
        node_id: &str,
        owner: &str,
        field: &str,
        type_id: Option<u64>,
    ) -> Self::Output;

    fn set_script_reference_type(
        &mut self,
        node_id: &str,
        owner: &str,
        field: &str,
        type_id: Option<u64>,
    ) -> Self::Output;
}

impl ReferenceTypeEditor for acacia_editor::session::EditorSession {
    type Output = EditorCommandResult;

    fn set_component_reference_type(
        &mut self,
        node_id: &str,
        owner: &str,
        field: &str,
        type_id: Option<u64>,
    ) -> Self::Output {
        self.set_node_component_reference_type(node_id, owner, field, type_id)
    }

    fn set_script_reference_type(
        &mut self,
        node_id: &str,
        owner: &str,
        field: &str,
        type_id: Option<u64>,
    ) -> Self::Output {
        self.set_node_script_reference_type(node_id, owner, field, type_id)
    }
}

fn selected_reference_type(raw: &str) -> Result<Option<u64>, std::num::ParseIntError> {
    raw.parse::<u64>()
        .map(|type_id| (type_id != 0).then_some(type_id))
}

fn commit_reference_type<T: ReferenceTypeEditor>(
    editor: &mut T,
    node_id: &str,
    owner: &str,
    field: &str,
    selected_type: Option<u64>,
    script: bool,
) -> T::Output {
    if script {
        editor.set_script_reference_type(node_id, owner, field, selected_type)
    } else {
        editor.set_component_reference_type(node_id, owner, field, selected_type)
    }
}

/// Report a field commit's outcome onto the shared inspector-field-error
/// bridge state: a failure stamps the row so its widget (FlatField/ChannelField)
/// shows the error border/tooltip; a success clears whatever error is
/// currently shown. There is only one error surface at a time (see
/// `inspector-field-error-stamp`'s doc comment in bridge.slint), so a later
/// successful edit anywhere clears a still-showing earlier failure.
fn report_field_commit(
    window: &MainWindow,
    floating_windows: &FloatingWindows,
    result: &EditorCommandResult,
    target_id: &str,
    target_type: &str,
    component: &str,
    field_key: &str,
) {
    if result.is_success() {
        set_inspector_field_error_surfaces(window, floating_windows, "", "");
    } else {
        let stamp = inspector_row_stamp(target_id, target_type, component, field_key);
        set_inspector_field_error_surfaces(window, floating_windows, &stamp, &result.message);
    }
}

pub(super) fn wire_inspector_field_actions(surface: ActionSurface<'_>, context: &ActionContext) {
    let window = surface.main_window();
    let actions = surface.global::<crate::EditorActions>();
    let panel = surface.global::<crate::InspectorContract>();

    actions.on_rename_node({
        let context = context.clone();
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
            run_command(&context, &window, move |session| {
                session.rename_node(&node_id, &name)
            });
        }
    });

    panel.on_edit_transform_field({
        let context = context.clone();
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
            let result = run_command(&context, &window, move |session| {
                session.set_node_transform_field(&node_id, &field, &value)
            });
            report_field_commit(
                &window,
                context.ui().floating_windows(),
                &result,
                &live_node_id,
                "node",
                "",
                &field_for_report,
            );
            apply_live_node_edit(&window, &context, &live_node_id, &result);
        }
    });

    panel.on_edit_component_field({
        let context = context.clone();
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
            let result = run_command(&context, &window, move |session| {
                session.set_node_component_field(&node_id, &component, &field, &value)
            });
            report_field_commit(
                &window,
                context.ui().floating_windows(),
                &result,
                &live_node_id,
                "node",
                &component_for_report,
                &field_for_report,
            );
            apply_live_node_edit(&window, &context, &live_node_id, &result);
        }
    });

    panel.on_edit_array({
        let context = context.clone();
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
            let result = run_command(&context, &window, move |session| {
                if route == "script" {
                    session.mutate_node_script_array(&node_id, &component, &path, array_op)
                } else {
                    session.mutate_node_component_array(&node_id, &component, &path, array_op)
                }
            });
            apply_live_node_edit(&window, &context, &live_node_id, &result);
        }
    });

    panel.on_edit_script_field({
        let context = context.clone();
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
            let result = run_command(&context, &window, move |session| {
                session.set_node_script_field(&node_id, &script, &field, &value)
            });
            report_field_commit(
                &window,
                context.ui().floating_windows(),
                &result,
                &live_node_id,
                "node",
                &script_for_report,
                &field_for_report,
            );
            apply_live_node_edit(&window, &context, &live_node_id, &result);
        }
    });

    panel.on_edit_reference_type({
        let context = context.clone();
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
            let Ok(selected_type) = selected_reference_type(type_id.as_str()) else {
                return;
            };
            let live_node_id = node_id.clone();
            let owner_for_report = owner.clone();
            let field_for_report = field.clone();
            let result = run_command(&context, &window, move |session| {
                commit_reference_type(session, &node_id, &owner, &field, selected_type, script)
            });
            report_field_commit(
                &window,
                context.ui().floating_windows(),
                &result,
                &live_node_id,
                "node",
                &owner_for_report,
                &field_for_report,
            );
            apply_live_node_edit(&window, &context, &live_node_id, &result);
        }
    });

    panel.on_edit_asset_field({
        let context = context.clone();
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
            let result = run_command(&context, &window, move |session| {
                session.set_asset_field(&asset_id, &field, &value)
            });
            report_field_commit(
                &window,
                context.ui().floating_windows(),
                &result,
                &asset_id_for_report,
                "asset",
                "",
                &field_for_report,
            );
        }
    });

    panel.on_edit_project_setting({
        let context = context.clone();
        let weak = window.as_weak();
        move |field, value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let field = field.to_string();
            let value = value.to_string();
            let playing_now = context.session().borrow().play_session_state().is_active();
            run_command(&context, &window, move |session| {
                let result = session.set_project_setting(&field, &value);
                note_settings_apply_on_next_play(session, &result, playing_now);
                result
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Debug, Eq, PartialEq)]
    enum RecordedReferenceEdit {
        Component {
            node_id: String,
            owner: String,
            field: String,
            type_id: Option<u64>,
        },
        Script {
            node_id: String,
            owner: String,
            field: String,
            type_id: Option<u64>,
        },
    }

    #[derive(Default)]
    struct RecordingEditor {
        edits: Vec<RecordedReferenceEdit>,
    }

    impl ReferenceTypeEditor for RecordingEditor {
        type Output = ();

        fn set_component_reference_type(
            &mut self,
            node_id: &str,
            owner: &str,
            field: &str,
            type_id: Option<u64>,
        ) {
            self.edits.push(RecordedReferenceEdit::Component {
                node_id: node_id.to_string(),
                owner: owner.to_string(),
                field: field.to_string(),
                type_id,
            });
        }

        fn set_script_reference_type(
            &mut self,
            node_id: &str,
            owner: &str,
            field: &str,
            type_id: Option<u64>,
        ) {
            self.edits.push(RecordedReferenceEdit::Script {
                node_id: node_id.to_string(),
                owner: owner.to_string(),
                field: field.to_string(),
                type_id,
            });
        }
    }

    #[test]
    fn serialized_reference_picker_routes_the_exact_type_id_and_owner_kind() {
        let exact_type = u64::MAX - 17;
        let mut editor = RecordingEditor::default();

        commit_reference_type(
            &mut editor,
            "node-7",
            "Game.Owner",
            "target",
            selected_reference_type(&exact_type.to_string()).unwrap(),
            false,
        );
        commit_reference_type(
            &mut editor,
            "node-7",
            "Game.Script",
            "target",
            selected_reference_type("42").unwrap(),
            true,
        );
        commit_reference_type(
            &mut editor,
            "node-7",
            "Game.Script",
            "target",
            selected_reference_type("0").unwrap(),
            true,
        );

        assert_eq!(
            editor.edits,
            [
                RecordedReferenceEdit::Component {
                    node_id: "node-7".to_string(),
                    owner: "Game.Owner".to_string(),
                    field: "target".to_string(),
                    type_id: Some(exact_type),
                },
                RecordedReferenceEdit::Script {
                    node_id: "node-7".to_string(),
                    owner: "Game.Script".to_string(),
                    field: "target".to_string(),
                    type_id: Some(42),
                },
                RecordedReferenceEdit::Script {
                    node_id: "node-7".to_string(),
                    owner: "Game.Script".to_string(),
                    field: "target".to_string(),
                    type_id: None,
                },
            ]
        );
        assert!(selected_reference_type("-1").is_err());
        assert!(selected_reference_type("not-a-type-id").is_err());

        let mut session = acacia_editor::session::EditorSession::new();
        let component_result = commit_reference_type(
            &mut session,
            "missing-node",
            "Game.Owner",
            "target",
            Some(exact_type),
            false,
        );
        let script_result = commit_reference_type(
            &mut session,
            "missing-node",
            "Game.Script",
            "target",
            Some(exact_type),
            true,
        );
        assert!(
            component_result
                .message
                .starts_with("Component edit blocked:"),
            "{}",
            component_result.message,
        );
        assert!(
            script_result.message.starts_with("Script edit blocked:"),
            "{}",
            script_result.message,
        );
    }
}
