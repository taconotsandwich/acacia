use super::{project, EditorCommandResult, EditorProjectError, EditorRefreshHint, EditorSession};

impl EditorSession {
    /// Create an empty animation-clip asset for inspection in the Animation window.
    /// Returns the command result plus the new path.
    pub fn create_animation_clip(
        &mut self,
        name: &str,
        duration: f32,
        sample_rate: f32,
    ) -> (EditorCommandResult, Option<String>) {
        let service = match self.project_import_service() {
            Ok(service) => service,
            Err(error) => {
                return (
                    self.report_project_error("Create animation clip failed", "assets", error),
                    None,
                );
            }
        };
        match project::create_animation_clip_asset(
            &service,
            &mut self.workspace.state,
            name,
            duration,
            sample_rate,
        ) {
            Ok(path) => (
                EditorCommandResult::succeeded(
                    format!("Created animation clip {path}."),
                    "assets",
                    vec![EditorRefreshHint::Assets, EditorRefreshHint::Console],
                ),
                Some(path),
            ),
            Err(err) => (
                self.report_project_error("Create animation clip failed", "assets", err),
                None,
            ),
        }
    }

    /// Journal an animation clip timing edit and repaint every surface that can
    /// show the clip or a bound instance using it.
    fn commit_animation_edit(
        &mut self,
        outcome: Result<project::AssetFilesystemOperation, EditorProjectError>,
        error_prefix: &str,
    ) -> EditorCommandResult {
        match outcome {
            Ok(operation) => {
                let label = operation.label.clone();
                let refresh_hints = vec![
                    EditorRefreshHint::World,
                    EditorRefreshHint::Assets,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ];
                if operation.has_effect() {
                    self.workspace.record_asset_operation(operation);
                    EditorCommandResult::succeeded(format!("{label}."), "animation", refresh_hints)
                } else {
                    EditorCommandResult::no_op(
                        format!("{label} had no effect."),
                        "animation",
                        refresh_hints,
                    )
                }
            }
            Err(err) => self.report_project_error(error_prefix, "animation", err),
        }
    }

    pub fn animation_clip2d_set_sample_rate(
        &mut self,
        asset_id: &str,
        sample_rate: &str,
    ) -> EditorCommandResult {
        let outcome = self.project_import_service().and_then(|service| {
            project::animation_clip2d_set_sample_rate(
                &service,
                &mut self.workspace.state,
                asset_id,
                sample_rate,
            )
        });
        self.commit_animation_edit(outcome, "Set animation sample rate failed")
    }

    pub fn animation_clip3d_set_sample_rate(
        &mut self,
        asset_id: &str,
        sample_rate: &str,
    ) -> EditorCommandResult {
        let outcome = self.project_import_service().and_then(|service| {
            project::animation_clip3d_set_sample_rate(
                &service,
                &mut self.workspace.state,
                asset_id,
                sample_rate,
            )
        });
        self.commit_animation_edit(outcome, "Set animation sample rate failed")
    }

    pub fn animation_clip2d_set_key_duration(
        &mut self,
        asset_id: &str,
        key_index: usize,
        duration: &str,
    ) -> EditorCommandResult {
        let outcome = self.project_import_service().and_then(|service| {
            project::animation_clip2d_set_key_duration(
                &service,
                &mut self.workspace.state,
                asset_id,
                key_index,
                duration,
            )
        });
        self.commit_animation_edit(outcome, "Set animation key duration failed")
    }
}
