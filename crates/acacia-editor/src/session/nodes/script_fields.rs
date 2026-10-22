use crate::{
    session::{EditorCommandErrorKind, EditorCommandResult, EditorRefreshHint, EditorSession},
    state::{ComponentArrayOp, EditorStateError},
};

impl EditorSession {
    pub(crate) fn script_field_type(
        &self,
        script: &str,
        field: &str,
    ) -> Result<acacia_api_desc::FieldType, EditorStateError> {
        self.workspace.state.script_field_type(script, field)
    }

    pub fn set_selected_node_script_field(
        &mut self,
        script: &str,
        field: &str,
        value: &str,
    ) -> EditorCommandResult {
        self.commit_through_component_editors(Some(field), |session| {
            match session
                .workspace
                .state
                .set_selected_node_script_field(script, field, value)
            {
                Ok(()) => session.script_field_success(script, field),
                Err(err) => session.script_field_failure(err),
            }
        })
    }

    pub fn set_node_script_field(
        &mut self,
        node_id: &str,
        script: &str,
        field: &str,
        value: &str,
    ) -> EditorCommandResult {
        self.commit_through_component_editors(Some(field), |session| {
            match session
                .workspace
                .state
                .set_node_script_field(node_id, script, field, value)
            {
                Ok(()) => session.script_field_success(script, field),
                Err(err) => session.script_field_failure(err),
            }
        })
    }

    pub(crate) fn set_node_script_field_with(
        &mut self,
        node_id: &str,
        script: &str,
        field: &str,
        build: impl FnOnce(
            &acacia_api_desc::FieldType,
        ) -> Result<acacia_binary::Value, EditorStateError>,
    ) -> EditorCommandResult {
        self.commit_through_component_editors(Some(field), |session| {
            match session
                .workspace
                .state
                .set_node_script_field_with(node_id, script, field, build)
            {
                Ok(()) => session.script_field_success(script, field),
                Err(err) => session.script_field_failure(err),
            }
        })
    }

    pub fn set_node_script_reference_type(
        &mut self,
        node_id: &str,
        script: &str,
        field: &str,
        type_id: Option<u64>,
    ) -> EditorCommandResult {
        self.commit_through_component_editors(Some(field), |session| {
            match session
                .workspace
                .state
                .set_node_script_reference_type(node_id, script, field, type_id)
            {
                Ok(()) => session.script_field_success(script, field),
                Err(err) => session.script_field_failure(err),
            }
        })
    }

    fn script_field_success(&self, script: &str, field: &str) -> EditorCommandResult {
        EditorCommandResult::succeeded(
            format!("Edited {script}.{field}."),
            "inspector",
            vec![
                EditorRefreshHint::World,
                EditorRefreshHint::Inspector,
                EditorRefreshHint::Console,
                EditorRefreshHint::History,
            ],
        )
    }

    fn script_field_failure(&mut self, err: EditorStateError) -> EditorCommandResult {
        let message = format!("Script edit blocked: {err}");
        self.workspace.state.report_error(&message, "inspector");
        EditorCommandResult::failed(
            message,
            "inspector",
            EditorCommandErrorKind::State,
            vec![EditorRefreshHint::Console, EditorRefreshHint::Inspector],
        )
    }

    /// Insert / remove / reorder an element of an array field on the selected
    /// node's attached script.
    pub fn mutate_selected_node_script_array(
        &mut self,
        script: &str,
        path: &str,
        op: ComponentArrayOp,
    ) -> EditorCommandResult {
        self.commit_through_component_editors(Some(path), |session| {
            let result = session
                .workspace
                .state
                .mutate_selected_node_script_array(script, path, op);
            session.script_array_result(script, path, result)
        })
    }

    /// Insert / remove / reorder an element of an array field on the named node's
    /// attached script, without changing the selection.
    pub fn mutate_node_script_array(
        &mut self,
        node_id: &str,
        script: &str,
        path: &str,
        op: ComponentArrayOp,
    ) -> EditorCommandResult {
        self.commit_through_component_editors(Some(path), |session| {
            let result = session
                .workspace
                .state
                .mutate_node_script_array(node_id, script, path, op);
            session.script_array_result(script, path, result)
        })
    }

    fn script_array_result(
        &mut self,
        script: &str,
        path: &str,
        result: Result<(), EditorStateError>,
    ) -> EditorCommandResult {
        match result {
            Ok(()) => EditorCommandResult::succeeded(
                format!("Edited {script}.{path} array."),
                "inspector",
                vec![
                    EditorRefreshHint::World,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ],
            ),
            Err(err) => self.script_field_failure(err),
        }
    }
}
