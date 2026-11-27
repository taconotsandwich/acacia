//! What a package's edit changes the project, its history and the console
//! through.

use acacia_import::{ImportFailure, ProjectImportService};

use super::{EditorCommandResult, EditorRefreshHint, EditorSession};
use crate::project::{AssetFilesystemOperation, EditorProjectError};
use crate::state::EditorState;

pub struct EditContext<'s> {
    session: &'s mut EditorSession,
}

impl EditorSession {
    pub fn edit_context(&mut self) -> EditContext<'_> {
        EditContext { session: self }
    }
}

impl EditContext<'_> {
    pub fn state(&mut self) -> &mut EditorState {
        &mut self.session.workspace.state
    }

    pub fn document_closed(&mut self, subject: super::PreviewSubject) {
        self.session.previews_document_closed(subject);
    }

    /// Run `edit` with the open project's import service and the editor state.
    pub fn project<T, E: From<EditorProjectError>>(
        &mut self,
        edit: impl FnOnce(&ProjectImportService, &mut EditorState) -> Result<T, E>,
    ) -> Result<T, E> {
        let service = self.session.project_import_service()?;
        edit(&service, &mut self.session.workspace.state)
    }

    /// Journal an asset edit, repaint the selection-driven surfaces, and
    /// report success, no effect or failure. The rewrite is pushed to the
    /// asset journal so it undoes and redoes in lockstep with the engine
    /// command history, exactly like a material or duration edit.
    pub fn commit(
        &mut self,
        outcome: Result<AssetFilesystemOperation, EditorProjectError>,
        domain: &'static str,
        error_prefix: &str,
    ) -> EditorCommandResult {
        match outcome {
            Ok(operation) => {
                let label = operation.label.clone();
                let refresh_hints = vec![
                    EditorRefreshHint::Assets,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ];
                if operation.has_effect() {
                    self.session.record_asset_operation(operation);
                    EditorCommandResult::succeeded(format!("{label}."), domain, refresh_hints)
                } else {
                    EditorCommandResult::no_op(
                        format!("{label} had no effect."),
                        domain,
                        refresh_hints,
                    )
                }
            }
            Err(err) => self.report(error_prefix, domain, err),
        }
    }

    /// Journal an asset operation that has an effect, so previews of what it
    /// changed hear of it.
    pub fn record(&mut self, operation: AssetFilesystemOperation) {
        self.session.record_asset_operation(operation);
    }

    /// Report `message` as an error of `domain` on the console.
    pub fn report_error(&mut self, message: &str, domain: &str) {
        self.session.workspace.state.report_error(message, domain);
    }

    /// Report `message` as a warning of `domain` on the console.
    pub fn report_warn(&mut self, message: &str, domain: &str) {
        self.session.workspace.state.report_warn(message, domain);
    }

    /// Pin an import failure on the asset it belongs to. False when no
    /// registered asset owns it.
    pub fn record_import_failure(&mut self, failure: &ImportFailure) -> bool {
        self.session.record_import_failure_diagnostic(failure)
    }

    /// Report a failed project edit on the console.
    pub fn report(
        &mut self,
        prefix: &str,
        domain: &'static str,
        error: EditorProjectError,
    ) -> EditorCommandResult {
        self.session.report_project_error(prefix, domain, error)
    }
}
