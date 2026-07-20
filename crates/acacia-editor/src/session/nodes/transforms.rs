use crate::{
    session::{EditorCommandErrorKind, EditorCommandResult, EditorRefreshHint, EditorSession},
    state::EditorStateError,
};

impl EditorSession {
    pub fn set_node_transform(
        &mut self,
        node_id: &str,
        position: [f32; 3],
        rotation: [f32; 4],
        scale: [f32; 3],
    ) -> EditorCommandResult {
        match self
            .workspace
            .state
            .set_node_transform(node_id, position, rotation, scale)
        {
            Ok(()) => EditorCommandResult::succeeded(
                format!("Edited node {node_id} transform."),
                "inspector",
                vec![
                    EditorRefreshHint::World,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ],
            ),
            Err(err) => self.transform_command_failure(err),
        }
    }

    pub fn set_node_transform_2d(
        &mut self,
        node_id: &str,
        position: [f32; 2],
        rotation: f32,
        scale: [f32; 2],
    ) -> EditorCommandResult {
        match self
            .workspace
            .state
            .set_node_transform_2d(node_id, position, rotation, scale)
        {
            Ok(()) => EditorCommandResult::succeeded(
                format!("Edited node {node_id} transform."),
                "inspector",
                vec![
                    EditorRefreshHint::World,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ],
            ),
            Err(err) => self.transform_command_failure(err),
        }
    }

    pub fn set_node_transform_3d(
        &mut self,
        node_id: &str,
        position: [f32; 3],
        rotation: [f32; 4],
        scale: [f32; 3],
    ) -> EditorCommandResult {
        match self
            .workspace
            .state
            .set_node_transform_3d(node_id, position, rotation, scale)
        {
            Ok(()) => EditorCommandResult::succeeded(
                format!("Edited node {node_id} transform."),
                "inspector",
                vec![
                    EditorRefreshHint::World,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ],
            ),
            Err(err) => self.transform_command_failure(err),
        }
    }

    pub fn set_node_transform_preview(
        &mut self,
        node_id: &str,
        position: [f32; 3],
        rotation: [f32; 4],
        scale: [f32; 3],
    ) -> EditorCommandResult {
        match self
            .workspace
            .state
            .set_node_transform_preview(node_id, position, rotation, scale)
        {
            Ok(()) => EditorCommandResult::succeeded(
                String::new(),
                "inspector",
                vec![EditorRefreshHint::World, EditorRefreshHint::Inspector],
            ),
            Err(err) => self.transform_command_failure(err),
        }
    }

    pub fn commit_node_transform(
        &mut self,
        node_id: &str,
        start_position: [f32; 3],
        start_rotation: [f32; 4],
        start_scale: [f32; 3],
    ) -> EditorCommandResult {
        match self.workspace.state.commit_node_transform(
            node_id,
            start_position,
            start_rotation,
            start_scale,
        ) {
            Ok(()) => EditorCommandResult::succeeded(
                format!("Edited node {node_id} transform."),
                "inspector",
                vec![
                    EditorRefreshHint::World,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ],
            ),
            Err(err) => self.transform_command_failure(err),
        }
    }

    pub fn flush_selected_node_inspector(
        &mut self,
        name: &str,
        position: &str,
        rotation: &str,
        scale: &str,
    ) -> EditorCommandResult {
        if self.snapshot().selected_node_id.is_empty() {
            return EditorCommandResult::no_op(
                "No selected node inspector to flush.",
                "inspector",
                vec![],
            );
        }

        let result = self
            .workspace
            .state
            .flush_selected_node_inspector(name, position, rotation, scale);
        match result {
            Ok(()) => EditorCommandResult::succeeded(
                "Flushed selected node inspector.",
                "inspector",
                vec![
                    EditorRefreshHint::World,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ],
            ),
            Err(err) => {
                let message = format!("Pending inspector edit blocked: {err}");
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

    pub fn set_selected_node_transform_field(
        &mut self,
        field: &str,
        value: &str,
    ) -> EditorCommandResult {
        match self
            .workspace
            .state
            .set_selected_node_transform_field(field, value)
        {
            Ok(()) => self.transform_field_success(field),
            Err(err) => self.transform_field_failure(err),
        }
    }

    pub fn set_node_transform_field(
        &mut self,
        node_id: &str,
        field: &str,
        value: &str,
    ) -> EditorCommandResult {
        match self
            .workspace
            .state
            .set_node_transform_field(node_id, field, value)
        {
            Ok(()) => self.transform_field_success(field),
            Err(err) => self.transform_field_failure(err),
        }
    }

    fn transform_command_failure(&mut self, err: EditorStateError) -> EditorCommandResult {
        let message = format!("Transform edit blocked: {err}");
        self.workspace.state.report_error(&message, "inspector");
        EditorCommandResult::failed(
            message,
            "inspector",
            EditorCommandErrorKind::State,
            vec![EditorRefreshHint::Console, EditorRefreshHint::Inspector],
        )
    }

    fn transform_field_success(&self, field: &str) -> EditorCommandResult {
        EditorCommandResult::succeeded(
            format!("Edited transform {field}."),
            "inspector",
            vec![
                EditorRefreshHint::World,
                EditorRefreshHint::Inspector,
                EditorRefreshHint::Console,
                EditorRefreshHint::History,
            ],
        )
    }

    fn transform_field_failure(&mut self, err: EditorStateError) -> EditorCommandResult {
        let message = format!("Transform edit blocked: {err}");
        self.workspace.state.report_error(&message, "inspector");
        EditorCommandResult::failed(
            message,
            "inspector",
            EditorCommandErrorKind::State,
            vec![EditorRefreshHint::Console, EditorRefreshHint::Inspector],
        )
    }
}
