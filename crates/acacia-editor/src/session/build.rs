use super::{project, EditorCommandResult, EditorRefreshHint, EditorSession};

impl EditorSession {
    /// Build a runnable player (game) for the open project via the `acacia build`
    /// pipeline. Returns the command result plus the build output summary line
    /// (carrying the output directory) for callers that want it as a value.
    pub fn build_player(
        &mut self,
        options: project::PlayerBuildOptions,
    ) -> (EditorCommandResult, Option<String>) {
        match project::build_project_player(&self.workspace.state, &options) {
            Ok(summary) => (
                EditorCommandResult::succeeded(
                    format!("Player built. {summary}"),
                    "build",
                    vec![EditorRefreshHint::Console],
                ),
                Some(summary),
            ),
            Err(err) => (
                self.report_project_error("Player build failed", "build", err),
                None,
            ),
        }
    }
}
