use super::{project, EditorCommandResult, EditorRefreshHint, EditorSession};

impl EditorSession {
    /// Rename a map, or an action of a map, in the input action map asset
    /// `asset_id`, as one undo step. Its id does not change: a map or
    /// action with no `id` gets its old key as its `id`.
    pub fn rename_input(
        &mut self,
        asset_id: &str,
        target: project::InputRenameTarget<'_>,
        new_name: &str,
    ) -> EditorCommandResult {
        let service = match self.project_import_service() {
            Ok(service) => service,
            Err(error) => return self.report_project_error("Input rename failed", "assets", error),
        };
        match project::rename_input_journaled(
            &service,
            &mut self.workspace.state,
            asset_id,
            target,
            new_name,
        ) {
            Ok(operation) => {
                let refresh_hints = vec![
                    EditorRefreshHint::Assets,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ];
                if operation.has_effect() {
                    let message = format!("{}.", operation.label);
                    self.workspace.record_asset_operation(operation);
                    EditorCommandResult::succeeded(message, "assets", refresh_hints)
                } else {
                    EditorCommandResult::no_op(
                        format!("{} changes nothing.", operation.label),
                        "assets",
                        refresh_hints,
                    )
                }
            }
            Err(error) => self.report_project_error("Input rename failed", "assets", error),
        }
    }
}
