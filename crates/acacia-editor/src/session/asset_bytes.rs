use acacia_core::AssetId;

use super::{project, EditorCommandResult, EditorRefreshHint, EditorSession};

impl EditorSession {
    /// Write `bytes` as the whole of the project file at `path` (under
    /// `assets/`), creating it when missing, and import it. The write is one
    /// undo step labelled `undo_label`; undo restores the old bytes, or moves
    /// a created file out of the project. Returns the asset's id.
    pub fn write_asset_bytes(
        &mut self,
        path: &str,
        bytes: &[u8],
        undo_label: &str,
    ) -> (EditorCommandResult, Option<AssetId>) {
        let service = match self.project_import_service() {
            Ok(service) => service,
            Err(error) => {
                return (
                    self.report_project_error("Asset write failed", "assets", error),
                    None,
                );
            }
        };
        let (operation, asset_id) = match project::write_project_asset_bytes_journaled(
            &service,
            &mut self.workspace.state,
            path,
            bytes,
            undo_label,
        ) {
            Ok(written) => written,
            Err(error) => {
                return (
                    self.report_project_error("Asset write failed", "assets", error),
                    None,
                );
            }
        };
        let refresh_hints = vec![
            EditorRefreshHint::World,
            EditorRefreshHint::Assets,
            EditorRefreshHint::Inspector,
            EditorRefreshHint::Console,
            EditorRefreshHint::History,
        ];
        let result = if operation.has_effect() {
            self.workspace.record_asset_operation(operation);
            EditorCommandResult::succeeded(format!("Wrote {path}."), "assets", refresh_hints)
        } else {
            EditorCommandResult::no_op(
                format!("{path} already holds those bytes."),
                "assets",
                refresh_hints,
            )
        };
        (result, Some(asset_id))
    }
}
