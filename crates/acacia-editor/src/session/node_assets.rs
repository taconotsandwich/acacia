use super::edit_context::ASSET_EDIT_REFRESH_HINTS;
use super::{EditorCommandErrorKind, EditorCommandResult, EditorRefreshHint, EditorSession, project};

impl EditorSession {
    /// Save the subtree rooted at `node_id` as a reusable node asset `.acacia`
    /// under `assets/node-assets/`, as one undo step. Returns the command
    /// result plus the new asset's project-relative path.
    pub fn create_node_asset(&mut self, node_id: &str, name: &str) -> (EditorCommandResult, Option<String>) {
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
        let outcome = self
            .edit_context()
            .project(|service, state| project::write_node_asset(service, state, name, &node_asset));
        self.edit_context().commit_with(
            outcome,
            "assets",
            &[
                EditorRefreshHint::Assets,
                EditorRefreshHint::Console,
                EditorRefreshHint::History,
            ],
            |_, path| (format!("Created node asset {path}."), String::new()),
            |_, _| {},
            |session, err| session.report_project_error("Create node asset failed", "assets", err),
        )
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
        let outcome = self.edit_context().project(|service, state| {
            project::edit_node_asset_node_field_journaled(service, state, asset_id, node_id, field, value)
        });
        self.edit_context()
            .commit_with(
                outcome.map(|operation| (operation, ())),
                "assets",
                &ASSET_EDIT_REFRESH_HINTS,
                |_, ()| {
                    (
                        format!("Edited Node asset node {node_id}.{field}."),
                        format!("Node asset node {node_id}.{field} already has that value."),
                    )
                },
                |_, ()| {},
                |session, err| session.report_project_error("Node asset edit failed", "assets", err),
            )
            .0
    }
}
