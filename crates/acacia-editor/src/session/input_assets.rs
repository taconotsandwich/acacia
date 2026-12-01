use super::edit_context::ASSET_META_REFRESH_HINTS;
use super::{EditorCommandResult, EditorSession, project};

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
        let outcome = self
            .edit_context()
            .project(|service, state| project::rename_input_journaled(service, state, asset_id, target, new_name));
        self.edit_context()
            .commit_with(
                outcome.map(|operation| (operation, ())),
                "assets",
                &ASSET_META_REFRESH_HINTS,
                |operation, ()| {
                    (
                        format!("{}.", operation.label),
                        format!("{} changes nothing.", operation.label),
                    )
                },
                |_, ()| {},
                |session, error| session.report_project_error("Input rename failed", "assets", error),
            )
            .0
    }
}
