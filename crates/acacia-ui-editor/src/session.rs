use crate::project::UIAuthoringError;
use acacia_editor::project::{AssetFilesystemOperation, EditorProjectError};
use acacia_editor::session::edit_context::ASSET_EDIT_REFRESH_HINTS;
use acacia_editor::session::{EditorCommandResult, EditorRefreshHint, EditorSession};
use acacia_editor::state::DropPosition;
mod css_assets;
pub mod inspection;
mod ui_documents;
pub use inspection::{UIInspecting, UIInspectionSession, UIPlayInspectionSnapshot};
pub trait UIEditing {
    fn set_ui_document_element_field(
        &mut self,
        asset_id: &str,
        element_id: &str,
        field: &str,
        value: &str,
    ) -> EditorCommandResult;
    fn set_ui_document_stylesheet_field(
        &mut self,
        asset_id: &str,
        href: &str,
        field: &str,
        value: &str,
    ) -> EditorCommandResult;
    fn set_ui_document_style_property(
        &mut self,
        asset_id: &str,
        element_id: &str,
        property: &str,
        value: &str,
    ) -> EditorCommandResult;
    fn set_ui_document_style_properties(
        &mut self,
        asset_id: &str,
        element_id: &str,
        properties: &[(&str, &str)],
        action_label: &str,
    ) -> EditorCommandResult;
    fn insert_ui_document_template(
        &mut self,
        asset_id: &str,
        parent_element_id: &str,
        template_key: &str,
    ) -> (EditorCommandResult, Option<String>);
    fn move_ui_element(
        &mut self,
        asset_id: &str,
        element_id: &str,
        target_id: &str,
        position: DropPosition,
    ) -> EditorCommandResult;
    fn delete_ui_element(&mut self, asset_id: &str, element_id: &str) -> EditorCommandResult;
    fn duplicate_ui_element(&mut self, asset_id: &str, element_id: &str) -> (EditorCommandResult, Option<String>);
    fn rename_ui_element_id(&mut self, asset_id: &str, element_id: &str, new_html_id: &str) -> EditorCommandResult;
    fn prepare_ui_document_authoring_ids(&mut self, asset_id: &str) -> EditorCommandResult;
    fn create_ui_document(&mut self, name: &str) -> (EditorCommandResult, Option<String>);
}
pub trait CssEditing {
    fn set_css_stylesheet_field(&mut self, asset_id: &str, field: &str, value: &str) -> EditorCommandResult;
}
fn report_ui_error(
    session: &mut EditorSession,
    prefix: &str,
    source: &'static str,
    error: UIAuthoringError,
) -> EditorCommandResult {
    use acacia_editor::session::EditorCommandErrorKind;
    let error = match error {
        UIAuthoringError::Project(error) => {
            return session.edit_context().report(prefix, source, error);
        }
        UIAuthoringError::IO(error) => {
            return session
                .edit_context()
                .report(prefix, source, EditorProjectError::IO(error));
        }
        error => error,
    };
    let kind = match &error {
        UIAuthoringError::NotEditableUIDocument(_) | UIAuthoringError::NotEditableCssStylesheet(_) => {
            EditorCommandErrorKind::Asset
        }
        _ => EditorCommandErrorKind::Validation,
    };
    let message = format!("{prefix}: {error}");
    session.edit_context().report_error(&message, source);
    EditorCommandResult::failed(message, source, kind, vec![EditorRefreshHint::Console])
}

pub(super) fn commit_ui_edit_with<T>(
    session: &mut EditorSession,
    outcome: Result<(AssetFilesystemOperation, T), UIAuthoringError>,
    source: &'static str,
    error_prefix: &'static str,
    messages: impl FnOnce(&T) -> (String, String),
    on_effect: impl FnOnce(&mut EditorSession, &T),
) -> (EditorCommandResult, Option<T>) {
    session.edit_context().commit_with(
        outcome,
        source,
        &ASSET_EDIT_REFRESH_HINTS,
        |_, value| messages(value),
        on_effect,
        |session, err| report_ui_error(session, error_prefix, source, err),
    )
}

pub(super) fn commit_ui_edit(
    session: &mut EditorSession,
    outcome: Result<AssetFilesystemOperation, UIAuthoringError>,
    source: &'static str,
    error_prefix: &'static str,
    succeeded: impl Into<String>,
    noop: impl Into<String>,
) -> EditorCommandResult {
    let succeeded = succeeded.into();
    let noop = noop.into();
    commit_ui_edit_with(
        session,
        outcome.map(|operation| (operation, ())),
        source,
        error_prefix,
        |()| (succeeded, noop),
        |_, ()| {},
    )
    .0
}

#[cfg(test)]
#[path = "tests/session_history.rs"]
mod tests;
