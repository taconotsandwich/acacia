use acacia_api_desc::FieldType;

use crate::{
    session::{EditorCommandErrorKind, EditorCommandResult, EditorRefreshHint, EditorSession},
    state::{ComponentArrayOp, EditorStateError},
};

impl EditorSession {
    pub fn attach_component_to_node(
        &mut self,
        node_id: &str,
        component: &str,
    ) -> EditorCommandResult {
        match self
            .workspace
            .state
            .attach_component_to_node(node_id, component)
        {
            Ok(()) => EditorCommandResult::succeeded(
                format!("Attached {component}."),
                "inspector",
                vec![
                    EditorRefreshHint::World,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ],
            ),
            Err(err) => {
                let message = format!("Component attach blocked: {err}");
                self.workspace.state.report_error(&message, "inspector");
                EditorCommandResult::failed(
                    message,
                    "inspector",
                    EditorCommandErrorKind::State,
                    vec![EditorRefreshHint::Console, EditorRefreshHint::Inspector],
                )
            }
        }
    }

    pub fn remove_component_from_node(
        &mut self,
        node_id: &str,
        component: &str,
    ) -> EditorCommandResult {
        match self
            .workspace
            .state
            .remove_component_from_node(node_id, component)
        {
            Ok(()) => EditorCommandResult::succeeded(
                format!("Removed {component}."),
                "inspector",
                vec![
                    EditorRefreshHint::World,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ],
            ),
            Err(err) => {
                let message = format!("Component remove blocked: {err}");
                self.workspace.state.report_error(&message, "inspector");
                EditorCommandResult::failed(
                    message,
                    "inspector",
                    EditorCommandErrorKind::State,
                    vec![EditorRefreshHint::Console, EditorRefreshHint::Inspector],
                )
            }
        }
    }

    pub fn set_section_enabled_on_node(
        &mut self,
        node_id: &str,
        section: &str,
        enabled: bool,
    ) -> EditorCommandResult {
        match self
            .workspace
            .state
            .set_section_enabled_on_node(node_id, section, enabled)
        {
            Ok(()) => EditorCommandResult::succeeded(
                format!(
                    "{} {section}.",
                    if enabled { "Enabled" } else { "Disabled" }
                ),
                "inspector",
                vec![
                    EditorRefreshHint::World,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ],
            ),
            Err(error) => self.component_field_failure(error),
        }
    }

    pub fn reset_component_on_node(
        &mut self,
        node_id: &str,
        component: &str,
    ) -> EditorCommandResult {
        match self
            .workspace
            .state
            .reset_component_on_node(node_id, component)
        {
            Ok(()) => EditorCommandResult::succeeded(
                format!("Reset {component}."),
                "inspector",
                vec![
                    EditorRefreshHint::World,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ],
            ),
            Err(err) => {
                let message = format!("Component reset blocked: {err}");
                self.workspace.state.report_error(&message, "inspector");
                EditorCommandResult::failed(
                    message,
                    "inspector",
                    EditorCommandErrorKind::State,
                    vec![EditorRefreshHint::Console, EditorRefreshHint::Inspector],
                )
            }
        }
    }

    pub fn set_selected_node_component_field(
        &mut self,
        component: &str,
        field: &str,
        value: &str,
    ) -> EditorCommandResult {
        match self
            .workspace
            .state
            .set_selected_node_component_field(component, field, value)
        {
            Ok(()) => self.component_field_success(component, field),
            Err(err) => self.component_field_failure(err),
        }
    }

    pub fn set_node_component_field(
        &mut self,
        node_id: &str,
        component: &str,
        field: &str,
        value: &str,
    ) -> EditorCommandResult {
        match self
            .workspace
            .state
            .set_node_component_field(node_id, component, field, value)
        {
            Ok(()) => self.component_field_success(component, field),
            Err(err) => self.component_field_failure(err),
        }
    }

    /// Writes a value built against the field's resolved type (an array or a
    /// table) as one undoable edit; see
    /// [`crate::state::EditorState::set_node_component_field_with`].
    pub fn set_node_component_field_with(
        &mut self,
        node_id: &str,
        component: &str,
        field: &str,
        build: impl FnOnce(&FieldType) -> Result<acacia_binary::Value, EditorStateError>,
    ) -> EditorCommandResult {
        match self
            .workspace
            .state
            .set_node_component_field_with(node_id, component, field, build)
        {
            Ok(()) => self.component_field_success(component, field),
            Err(err) => self.component_field_failure(err),
        }
    }

    pub fn set_node_component_reference_type(
        &mut self,
        node_id: &str,
        component: &str,
        field: &str,
        type_id: Option<u64>,
    ) -> EditorCommandResult {
        match self
            .workspace
            .state
            .set_node_component_reference_type(node_id, component, field, type_id)
        {
            Ok(()) => self.component_field_success(component, field),
            Err(err) => self.component_field_failure(err),
        }
    }

    fn component_field_success(&self, component: &str, field: &str) -> EditorCommandResult {
        EditorCommandResult::succeeded(
            format!("Edited {component}.{field}."),
            "inspector",
            vec![
                EditorRefreshHint::World,
                EditorRefreshHint::Inspector,
                EditorRefreshHint::Console,
                EditorRefreshHint::History,
            ],
        )
    }

    fn component_field_failure(&mut self, err: EditorStateError) -> EditorCommandResult {
        let message = format!("Component edit blocked: {err}");
        self.workspace.state.report_error(&message, "inspector");
        EditorCommandResult::failed(
            message,
            "inspector",
            EditorCommandErrorKind::State,
            vec![EditorRefreshHint::Console, EditorRefreshHint::Inspector],
        )
    }

    /// Insert / remove / reorder an element of an array field on the selected
    /// node's component.
    pub fn mutate_selected_node_component_array(
        &mut self,
        component: &str,
        path: &str,
        op: ComponentArrayOp,
    ) -> EditorCommandResult {
        let result = self
            .workspace
            .state
            .mutate_selected_node_component_array(component, path, op);
        self.component_array_result(component, path, result)
    }

    /// Insert / remove / reorder an element of an array field on the named node's
    /// component, without changing the selection. The selected variant delegates
    /// here after resolving the active node.
    pub fn mutate_node_component_array(
        &mut self,
        node_id: &str,
        component: &str,
        path: &str,
        op: ComponentArrayOp,
    ) -> EditorCommandResult {
        let result = self
            .workspace
            .state
            .mutate_node_component_array(node_id, component, path, op);
        self.component_array_result(component, path, result)
    }

    fn component_array_result(
        &mut self,
        component: &str,
        path: &str,
        result: Result<(), EditorStateError>,
    ) -> EditorCommandResult {
        match result {
            Ok(()) => EditorCommandResult::succeeded(
                format!("Edited {component}.{path} array."),
                "inspector",
                vec![
                    EditorRefreshHint::World,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ],
            ),
            Err(err) => {
                let message = format!("Array edit blocked: {err}");
                self.workspace.state.report_error(&message, "inspector");
                EditorCommandResult::failed(
                    message,
                    "inspector",
                    EditorCommandErrorKind::State,
                    vec![EditorRefreshHint::Console, EditorRefreshHint::Inspector],
                )
            }
        }
    }
}
