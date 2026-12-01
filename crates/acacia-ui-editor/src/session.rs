use crate::project::UiAuthoringError;
use acacia_editor::project::EditorProjectError;
use acacia_editor::session::{EditorCommandResult, EditorRefreshHint, EditorSession};
use acacia_editor::state::DropPosition;
mod css_assets;
pub mod inspection;
mod ui_documents;
pub use inspection::{UiInspecting, UiInspectionSession, UiPlayInspectionSnapshot};
pub trait UiEditing {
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
    error: UiAuthoringError,
) -> EditorCommandResult {
    use acacia_editor::session::EditorCommandErrorKind;
    let error = match error {
        UiAuthoringError::Project(error) => {
            return session.edit_context().report(prefix, source, error);
        }
        UiAuthoringError::Io(error) => {
            return session
                .edit_context()
                .report(prefix, source, EditorProjectError::Io(error));
        }
        error => error,
    };
    let kind = match &error {
        UiAuthoringError::NotEditableUiDocument(_) | UiAuthoringError::NotEditableCssStylesheet(_) => {
            EditorCommandErrorKind::Asset
        }
        _ => EditorCommandErrorKind::Validation,
    };
    let message = format!("{prefix}: {error}");
    session.edit_context().report_error(&message, source);
    EditorCommandResult::failed(message, source, kind, vec![EditorRefreshHint::Console])
}

#[cfg(test)]
#[path = "tests/session_history.rs"]
mod tests;
