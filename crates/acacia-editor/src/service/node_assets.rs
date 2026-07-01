use super::{project, EditorCommandResult, EditorRefreshHint, EditorService};

impl EditorService {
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
        match project::edit_node_asset_node_field_journaled(
            &mut self.state,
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
                    self.asset_journal.push(operation);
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
