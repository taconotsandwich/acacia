//! Undo steps for asset edits other code already applied, which Record
//! takes: each checks that the project holds the edit and the registry
//! does not, then journals it under the caller's label.

use super::edit_context::ASSET_META_REFRESH_HINTS;
use super::{EditorCommandResult, EditorSession, project};

const RECORD_FAILED: &str = "Record failed";

impl EditorSession {
    /// Record that other code moved the source of `asset_id` to `place` as
    /// one undo step labelled `label`.
    pub(crate) fn record_asset_place(
        &mut self,
        asset_id: &str,
        place: project::RecordedAssetPlace<'_>,
        label: &str,
    ) -> EditorCommandResult {
        let outcome = self.edit_context().project(|service, state| {
            project::record_moved_asset_journaled(service, state, asset_id, place, label.to_string())
        });
        self.commit_asset_operation(
            outcome,
            &ASSET_META_REFRESH_HINTS,
            format!("Recorded {label}."),
            format!("Asset {asset_id} is where it was."),
            RECORD_FAILED,
            |session| {
                session.notify_session_lifecycle(crate::package::SessionEvent::AssetsChanged);
            },
        )
    }

    /// Record that other code deleted the source of `asset_id`, which was
    /// at `path` and held `bytes`, as one undo step labelled `label`.
    pub(crate) fn record_asset_delete(
        &mut self,
        asset_id: &str,
        path: &str,
        bytes: &[u8],
        label: &str,
    ) -> EditorCommandResult {
        let service = match self.project_import_service() {
            Ok(service) => service,
            Err(error) => return self.report_project_error(RECORD_FAILED, "assets", error),
        };
        let rows = self.previewed_asset_rows();
        let state = &mut self.workspace.state;
        match project::record_deleted_asset_journaled(&service, state, asset_id, path, bytes, label.to_string()) {
            Ok(operation) => {
                self.record_asset_removal(operation, rows);
                self.notify_session_lifecycle(crate::package::SessionEvent::AssetsChanged);
                EditorCommandResult::succeeded(
                    format!("Recorded {label}."),
                    "assets",
                    ASSET_META_REFRESH_HINTS.to_vec(),
                )
            }
            Err(error) => self.report_project_error(RECORD_FAILED, "assets", error),
        }
    }

    /// Write `labels` to `asset_id`, which must hold `previous`, as one undo
    /// step labelled `label`.
    pub(crate) fn record_asset_labels(
        &mut self,
        asset_id: &str,
        previous: Vec<String>,
        labels: Vec<String>,
        label: &str,
    ) -> EditorCommandResult {
        if let Err(error) = project::require_asset_labels(&self.workspace.state, asset_id, previous) {
            return self.report_project_error(RECORD_FAILED, "assets", error);
        }
        self.in_operation_scope(label, |session| session.set_asset_labels(asset_id, labels))
    }

    /// Import the source other code put at `path`, which the registry must
    /// not hold, as one undo step labelled `label`.
    pub(crate) fn record_asset_import(&mut self, path: &str, force: bool, label: &str) -> EditorCommandResult {
        if let Err(error) = project::require_unregistered_source(&self.workspace.state, path) {
            return self.report_project_error(RECORD_FAILED, "assets", error);
        }
        self.in_operation_scope(label, |session| session.import_assets(&[path.to_string()], force).0)
    }

    /// Import the source of `asset_id` again, which other code must have
    /// changed since its import, as one undo step labelled `label`.
    pub(crate) fn record_asset_reimport(&mut self, asset_id: &str, label: &str) -> EditorCommandResult {
        let stale = self
            .project_import_service()
            .and_then(|service| project::require_stale_asset(&service, asset_id));
        if let Err(error) = stale {
            return self.report_project_error(RECORD_FAILED, "assets", error);
        }
        self.in_operation_scope(label, |session| session.reimport_asset(asset_id))
    }
}
