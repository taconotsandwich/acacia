use crate::{
    session::{EditorCommandErrorKind, EditorCommandResult, EditorRefreshHint, EditorSession},
    state::EditorStateError,
};

const TRANSFORM_COMMIT_HINTS: [EditorRefreshHint; 4] = [
    EditorRefreshHint::World,
    EditorRefreshHint::Inspector,
    EditorRefreshHint::Console,
    EditorRefreshHint::History,
];

impl EditorSession {
    pub fn set_node_transform(
        &mut self,
        node_id: &str,
        position: [f32; 3],
        rotation: [f32; 4],
        scale: [f32; 3],
    ) -> EditorCommandResult {
        let result = self
            .workspace
            .state
            .set_node_transform(node_id, position, rotation, scale);
        self.transform_result(
            result,
            format!("Edited node {node_id} transform."),
            "Transform edit blocked",
            &TRANSFORM_COMMIT_HINTS,
        )
    }

    pub fn set_node_transform_2d(
        &mut self,
        node_id: &str,
        position: [f32; 2],
        rotation: f32,
        scale: [f32; 2],
    ) -> EditorCommandResult {
        let result = self
            .workspace
            .state
            .set_node_transform_2d(node_id, position, rotation, scale);
        self.transform_result(
            result,
            format!("Edited node {node_id} transform."),
            "Transform edit blocked",
            &TRANSFORM_COMMIT_HINTS,
        )
    }

    pub fn set_node_transform_3d(
        &mut self,
        node_id: &str,
        position: [f32; 3],
        rotation: [f32; 4],
        scale: [f32; 3],
    ) -> EditorCommandResult {
        let result = self
            .workspace
            .state
            .set_node_transform_3d(node_id, position, rotation, scale);
        self.transform_result(
            result,
            format!("Edited node {node_id} transform."),
            "Transform edit blocked",
            &TRANSFORM_COMMIT_HINTS,
        )
    }

    pub fn set_node_transform_preview(
        &mut self,
        node_id: &str,
        position: [f32; 3],
        rotation: [f32; 4],
        scale: [f32; 3],
    ) -> EditorCommandResult {
        let result = self
            .workspace
            .state
            .set_node_transform_preview(node_id, position, rotation, scale);
        self.transform_result(
            result,
            String::new(),
            "Transform edit blocked",
            &[EditorRefreshHint::World, EditorRefreshHint::Inspector],
        )
    }

    pub fn commit_node_transform(
        &mut self,
        node_id: &str,
        start_position: [f32; 3],
        start_rotation: [f32; 4],
        start_scale: [f32; 3],
    ) -> EditorCommandResult {
        let result = self
            .workspace
            .state
            .commit_node_transform(node_id, start_position, start_rotation, start_scale);
        self.transform_result(
            result,
            format!("Edited node {node_id} transform."),
            "Transform edit blocked",
            &TRANSFORM_COMMIT_HINTS,
        )
    }

    pub fn flush_selected_node_inspector(
        &mut self,
        name: &str,
        position: &str,
        rotation: &str,
        scale: &str,
    ) -> EditorCommandResult {
        if self.workspace.state.selected_node_id().is_empty() {
            return EditorCommandResult::no_op("No selected node inspector to flush.", "inspector", vec![]);
        }

        let result = self
            .workspace
            .state
            .flush_selected_node_inspector(name, position, rotation, scale);
        self.transform_result(
            result,
            "Flushed selected node inspector.",
            "Pending inspector edit blocked",
            &TRANSFORM_COMMIT_HINTS,
        )
    }

    pub fn set_selected_node_transform_field(&mut self, field: &str, value: &str) -> EditorCommandResult {
        let result = self.workspace.state.set_selected_node_transform_field(field, value);
        self.transform_result(
            result,
            format!("Edited transform {field}."),
            "Transform edit blocked",
            &TRANSFORM_COMMIT_HINTS,
        )
    }

    pub fn set_node_transform_field(&mut self, node_id: &str, field: &str, value: &str) -> EditorCommandResult {
        let result = self.workspace.state.set_node_transform_field(node_id, field, value);
        self.transform_result(
            result,
            format!("Edited transform {field}."),
            "Transform edit blocked",
            &TRANSFORM_COMMIT_HINTS,
        )
    }

    fn transform_result(
        &mut self,
        result: Result<(), EditorStateError>,
        success_message: impl Into<String>,
        error_prefix: &str,
        success_hints: &[EditorRefreshHint],
    ) -> EditorCommandResult {
        match result {
            Ok(()) => EditorCommandResult::succeeded(success_message, "inspector", success_hints.to_vec()),
            Err(err) => {
                let message = format!("{error_prefix}: {err}");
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
