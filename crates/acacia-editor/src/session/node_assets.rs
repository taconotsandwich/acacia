use super::{
    EditorCommandErrorKind, EditorCommandResult, EditorRefreshHint, EditorSession, project,
};

impl EditorSession {
    /// Save the subtree rooted at `node_id` as a reusable node asset `.acacia`
    /// under `assets/node-assets/`. Returns the command result plus the new
    /// asset's project-relative path.
    pub fn create_node_asset(
        &mut self,
        node_id: &str,
        name: &str,
    ) -> (EditorCommandResult, Option<String>) {
        let node_asset = match self.workspace.state.subtree_node_file(node_id, name) {
            Ok(node_asset) => node_asset,
            Err(err) => {
                let message = format!("Create node asset failed: {err}");
                self.workspace.state.report_error(&message, "assets");
                return (
                    EditorCommandResult::failed(
                        message,
                        "assets",
                        EditorCommandErrorKind::Validation,
                        vec![EditorRefreshHint::Console],
                    ),
                    None,
                );
            }
        };
        let service = match self.project_import_service() {
            Ok(service) => service,
            Err(error) => {
                return (
                    self.report_project_error("Create node asset failed", "assets", error),
                    None,
                );
            }
        };
        match project::write_node_asset(&service, &mut self.workspace.state, name, &node_asset) {
            Ok(path) => (
                EditorCommandResult::succeeded(
                    format!("Created node asset {path}."),
                    "assets",
                    vec![EditorRefreshHint::Assets, EditorRefreshHint::Console],
                ),
                Some(path),
            ),
            Err(err) => (
                self.report_project_error("Create node asset failed", "assets", err),
                None,
            ),
        }
    }

    /// Edit one local node field inside a Node asset source file. This is the
    /// Asset Structure counterpart to UIDocument element edits: the source asset
    /// is rewritten directly and journaled for undo/redo.
    pub fn set_node_asset_node_field(
        &mut self,
        asset_id: &str,
        node_id: &str,
        field: &str,
        value: &str,
    ) -> EditorCommandResult {
        let service = match self.project_import_service() {
            Ok(service) => service,
            Err(error) => {
                return self.report_project_error("Node asset edit failed", "assets", error);
            }
        };
        match project::edit_node_asset_node_field_journaled(
            &service,
            &mut self.workspace.state,
            asset_id,
            node_id,
            field,
            value,
        ) {
            Ok(operation) => {
                let refresh_hints = vec![
                    EditorRefreshHint::World,
                    EditorRefreshHint::Assets,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ];
                if operation.has_effect() {
                    self.workspace.record_asset_operation(operation);
                    EditorCommandResult::succeeded(
                        format!("Edited Node asset node {node_id}.{field}."),
                        "assets",
                        refresh_hints,
                    )
                } else {
                    EditorCommandResult::no_op(
                        format!("Node asset node {node_id}.{field} already has that value."),
                        "assets",
                        refresh_hints,
                    )
                }
            }
            Err(err) => self.report_project_error("Node asset edit failed", "assets", err),
        }
    }
}
