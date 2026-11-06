use super::{EditorCommandResult, EditorRefreshHint, EditorSession, project};

impl EditorSession {
    pub fn set_build_target(&mut self, token: &str) -> EditorCommandResult {
        let mut requested = self.presentation.build.clone();
        requested.target = Some(token.to_owned());
        match requested.target_for_project(std::path::Path::new(self.project_path())) {
            Ok(_) => {
                requested.error.clear();
                self.presentation.build = requested;
                EditorCommandResult::succeeded(
                    "Build target selected.",
                    "build",
                    vec![EditorRefreshHint::Project],
                )
            }
            Err(error) => {
                self.presentation.build.error = error.clone();
                EditorCommandResult::failed(
                    error,
                    "build",
                    super::EditorCommandErrorKind::Validation,
                    vec![EditorRefreshHint::Project],
                )
            }
        }
    }

    pub fn set_build_release(&mut self, release: bool) -> EditorCommandResult {
        self.presentation.build.release = release;
        EditorCommandResult::succeeded(
            "Build profile selected.",
            "build",
            vec![EditorRefreshHint::Project],
        )
    }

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
