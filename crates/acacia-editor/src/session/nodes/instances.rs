use acacia_node::{NodeData, NodeFile};

use crate::{
    project,
    session::{EditorCommandErrorKind, EditorCommandResult, EditorRefreshHint, EditorSession},
    state::EditorStateError,
};

impl EditorSession {
    pub fn revert_instance_property(&mut self, entity: &str, component: &str, field: &str) -> EditorCommandResult {
        match self.workspace.state.revert_instance_property(entity, component, field) {
            Ok(()) => EditorCommandResult::succeeded(
                format!("Reverted {component}.{field}."),
                "inspector",
                vec![
                    EditorRefreshHint::World,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ],
            ),
            Err(err) => {
                let message = format!("Revert blocked: {err}");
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

    pub fn revert_all_instance_overrides(&mut self, entity: &str) -> EditorCommandResult {
        match self.workspace.state.revert_all_instance_overrides(entity) {
            Ok(()) => EditorCommandResult::succeeded(
                "Reverted all overrides.",
                "inspector",
                vec![
                    EditorRefreshHint::World,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ],
            ),
            Err(err) => {
                let message = format!("Revert all blocked: {err}");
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

    /// Write the overrides of the instance `entity` belongs to into its node
    /// asset and clear them, as one undo step: undo puts back the asset's
    /// file and the overrides.
    pub fn apply_node_asset_overrides(&mut self, entity: &str) -> EditorCommandResult {
        let (path, node_asset) = match self.workspace.state.applied_node_asset_file_for_instance(entity) {
            Ok(value) => value,
            Err(err) => {
                let message = format!("Apply node asset blocked: {err}");
                self.workspace.state.report_error(&message, "inspector");
                return EditorCommandResult::failed(
                    message,
                    "inspector",
                    EditorCommandErrorKind::State,
                    vec![EditorRefreshHint::Console, EditorRefreshHint::Inspector],
                );
            }
        };
        let label = format!("Apply overrides to {path}");
        let scope = self.begin_operation_scope(&label);
        let result = self.write_applied_node_asset(entity, path, node_asset, &label);
        let ended = self.end_operation_scope(scope);
        debug_assert!(ended.is_success());
        result
    }

    fn write_applied_node_asset(
        &mut self,
        entity: &str,
        path: String,
        node_asset: NodeFile,
        label: &str,
    ) -> EditorCommandResult {
        let written = self
            .edit_context()
            .project(|service, state| project::write_existing_node_asset(service, state, &path, &node_asset, label));
        let normalized_path = match written {
            Ok((operation, normalized_path)) => {
                self.record_asset_operation(operation);
                normalized_path
            }
            Err(err) => {
                let message = format!("Apply node asset write failed: {err}");
                self.workspace.state.report_error(&message, "assets");
                return EditorCommandResult::failed(
                    message,
                    "assets",
                    EditorCommandErrorKind::Project,
                    vec![EditorRefreshHint::Console, EditorRefreshHint::Assets],
                );
            }
        };
        match self
            .workspace
            .state
            .finish_apply_node_asset_overrides(entity, path, node_asset)
        {
            Ok(()) => EditorCommandResult::succeeded(
                format!("Applied overrides to {normalized_path}."),
                "inspector",
                vec![
                    EditorRefreshHint::World,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::Assets,
                    EditorRefreshHint::History,
                ],
            ),
            Err(err) => {
                let message = format!("Apply node asset refresh failed: {err}");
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

    pub fn unpack_node_instance(&mut self, entity: &str) -> EditorCommandResult {
        match self.workspace.state.unpack_node_instance(entity) {
            Ok(()) => EditorCommandResult::succeeded(
                "Unpacked node instance.",
                "inspector",
                vec![
                    EditorRefreshHint::World,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ],
            ),
            Err(err) => {
                let message = format!("Unpack node instance blocked: {err}");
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

    pub fn instantiate_node_asset(
        &mut self,
        node_asset_path: &str,
        parent_id: Option<String>,
    ) -> Result<String, EditorCommandResult> {
        match self.workspace.state.instantiate_node_asset(node_asset_path, parent_id) {
            Ok(id) => Ok(id),
            Err(err) => {
                let message = format!("Instantiate node asset blocked: {err}");
                self.workspace.state.report_error(&message, "world");
                Err(EditorCommandResult::failed(
                    message,
                    "world",
                    EditorCommandErrorKind::State,
                    vec![EditorRefreshHint::Console],
                ))
            }
        }
    }

    pub fn instantiate_node_asset_at(
        &mut self,
        node_asset_path: &str,
        parent_id: Option<String>,
        position: [f32; 3],
    ) -> Result<String, EditorCommandResult> {
        match self
            .workspace
            .state
            .instantiate_node_asset_at(node_asset_path, parent_id, position)
        {
            Ok(id) => Ok(id),
            Err(err) => {
                let message = format!("Instantiate node asset blocked: {err}");
                self.workspace.state.report_error(&message, "world");
                Err(EditorCommandResult::failed(
                    message,
                    "world",
                    EditorCommandErrorKind::State,
                    vec![EditorRefreshHint::Console],
                ))
            }
        }
    }

    pub fn node_data_for_live_edit(&self, node_id: &str) -> Result<NodeData, EditorStateError> {
        self.workspace.state.node_data_for_live_edit(node_id)
    }
}
