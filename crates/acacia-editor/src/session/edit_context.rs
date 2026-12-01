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

pub const ASSET_EDIT_REFRESH_HINTS: [EditorRefreshHint; 5] = [
    EditorRefreshHint::World,
    EditorRefreshHint::Assets,
    EditorRefreshHint::Inspector,
    EditorRefreshHint::Console,
    EditorRefreshHint::History,
];

pub const ASSET_META_REFRESH_HINTS: [EditorRefreshHint; 4] = [
    EditorRefreshHint::Assets,
    EditorRefreshHint::Inspector,
    EditorRefreshHint::Console,
    EditorRefreshHint::History,
];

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

    pub fn session(&mut self) -> &mut EditorSession {
        self.session
    }

    /// Journal an asset edit producing `(operation, value)`, running custom
    /// messages, refresh hints, effect hooks, and error formatting.
    pub fn commit_with<T, E>(
        &mut self,
        outcome: Result<(AssetFilesystemOperation, T), E>,
        domain: &'static str,
        refresh_hints: &[EditorRefreshHint],
        messages: impl FnOnce(&AssetFilesystemOperation, &T) -> (String, String),
        on_effect: impl FnOnce(&mut EditorSession, &T),
        on_error: impl FnOnce(&mut EditorSession, E) -> EditorCommandResult,
    ) -> (EditorCommandResult, Option<T>) {
        match outcome {
            Ok((operation, value)) => {
                let (succeeded_message, noop_message) = messages(&operation, &value);
                let hints = refresh_hints.to_vec();
                let result = if operation.has_effect() {
                    self.session.record_asset_operation(operation);
                    on_effect(self.session, &value);
                    EditorCommandResult::succeeded(succeeded_message, domain, hints)
                } else {
                    EditorCommandResult::no_op(noop_message, domain, hints)
                };
                (result, Some(value))
            }
            Err(err) => (on_error(self.session, err), None),
        }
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
        self.commit_with(
            outcome.map(|operation| (operation, ())),
            domain,
            &ASSET_META_REFRESH_HINTS,
            |operation, ()| {
                (
                    format!("{}.", operation.label),
                    format!("{} had no effect.", operation.label),
                )
            },
            |_, ()| {},
            |session, err| session.report_project_error(error_prefix, domain, err),
        )
        .0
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
    pub fn report(&mut self, prefix: &str, domain: &'static str, error: EditorProjectError) -> EditorCommandResult {
        self.session.report_project_error(prefix, domain, error)
    }
}
