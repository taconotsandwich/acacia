use super::{EditorCommandResult, EditorProjectError, EditorRefreshHint, EditorSession, project};
use acacia_tween::TweenClip;
mod controls;
pub(super) mod preview;

impl EditorSession {
    pub fn tween_compose(
        &mut self,
        asset_id: &str,
        parent: usize,
        kind: &str,
        placement: &str,
        at: f64,
    ) -> EditorCommandResult {
        let outcome = self.project_import_service().and_then(|service| {
            project::tween_compose(
                &service,
                &mut self.workspace.state,
                asset_id,
                parent,
                kind,
                placement,
                at,
            )
        });
        self.commit_tween_edit(outcome)
    }

    pub fn create_tween(&mut self, name: &str) -> (EditorCommandResult, Option<String>) {
        let outcome = self.project_import_service().and_then(|service| {
            project::create_tween_asset(&service, &mut self.workspace.state, name)
        });
        match outcome {
            Ok(path) => (
                EditorCommandResult::succeeded(
                    format!("Created tween {path}."),
                    "assets",
                    vec![EditorRefreshHint::Assets, EditorRefreshHint::Console],
                ),
                Some(path),
            ),
            Err(error) => (
                self.report_project_error("Create tween failed", "assets", error),
                None,
            ),
        }
    }

    pub fn tween_insert_clip(
        &mut self,
        asset_id: &str,
        parent: usize,
        at: f64,
        clip: &TweenClip,
    ) -> EditorCommandResult {
        let outcome = self.project_import_service().and_then(|service| {
            project::tween_insert_clip(
                &service,
                &mut self.workspace.state,
                asset_id,
                parent,
                at,
                clip,
            )
        });
        self.commit_tween_edit(outcome)
    }

    pub fn tween_remove_clip(&mut self, asset_id: &str, node: usize) -> EditorCommandResult {
        let outcome = self.project_import_service().and_then(|service| {
            project::tween_remove_clip(&service, &mut self.workspace.state, asset_id, node)
        });
        self.commit_tween_edit(outcome)
    }

    pub fn tween_move_clip(
        &mut self,
        asset_id: &str,
        node: usize,
        parent: usize,
        at: f64,
    ) -> EditorCommandResult {
        let outcome = self.project_import_service().and_then(|service| {
            project::tween_move_clip(
                &service,
                &mut self.workspace.state,
                asset_id,
                node,
                parent,
                at,
            )
        });
        self.commit_tween_edit(outcome)
    }

    pub fn tween_set_field(
        &mut self,
        asset_id: &str,
        node: usize,
        field: &str,
        value: serde_json::Value,
    ) -> EditorCommandResult {
        let outcome = self.project_import_service().and_then(|service| {
            project::tween_set_field(
                &service,
                &mut self.workspace.state,
                asset_id,
                node,
                field,
                value,
            )
        });
        self.commit_tween_edit(outcome)
    }

    fn commit_tween_edit(
        &mut self,
        outcome: Result<project::AssetFilesystemOperation, EditorProjectError>,
    ) -> EditorCommandResult {
        match outcome {
            Ok(operation) => {
                let label = operation.label.clone();
                let hints = vec![
                    EditorRefreshHint::Assets,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ];
                if operation.has_effect() {
                    self.workspace.record_asset_operation(operation);
                    EditorCommandResult::succeeded(format!("{label}."), "tween", hints)
                } else {
                    EditorCommandResult::no_op(format!("{label} had no effect."), "tween", hints)
                }
            }
            Err(error) => self.report_project_error("Tween edit failed", "tween", error),
        }
    }
}
