mod css_authoring;
mod ui_authoring;
pub use css_authoring::edit_css_stylesheet_field_journaled;
pub use ui_authoring::{
    create_ui_document_asset, delete_ui_document_element_journaled, duplicate_ui_document_element_journaled,
    edit_ui_document_element_field_journaled, edit_ui_document_stylesheet_field_journaled,
    insert_ui_document_element_template_journaled, move_ui_document_element_journaled,
    prepare_ui_document_authoring_ids_journaled, rename_ui_document_element_id_journaled,
    set_ui_document_style_properties_journaled, set_ui_document_style_property_journaled,
};

#[derive(Debug, thiserror::Error)]
pub enum UiAuthoringError {
    #[error(transparent)]
    Project(#[from] acacia_editor::project::EditorProjectError),
    #[error(transparent)]
    UIDocument(#[from] crate::ui_document::UiDocumentError),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error("asset '{0}' is not an editable UI document")]
    NotEditableUiDocument(String),
    #[error("asset '{0}' is not an editable CSS stylesheet")]
    NotEditableCssStylesheet(String),
    #[error("stylesheet href '{href}' in UI document asset '{asset}' is not a project-local .css file")]
    InvalidUiStylesheetHref { asset: String, href: String },
    #[error("stylesheet href '{href}' for UI document asset '{asset}' was not found")]
    UiStylesheetNotFound { asset: String, href: String },
}
#[cfg(test)]
#[path = "tests/project/mod.rs"]
mod tests;

fn open_source(
    state: &acacia_editor::state::EditorState,
    asset: &str,
    not_editable: fn(String) -> UiAuthoringError,
) -> Result<acacia_editor::project::AssetDocument, UiAuthoringError> {
    acacia_editor::project::AssetDocument::open(state, asset).map_err(|error| match error {
        acacia_editor::project::EditorProjectError::NotEditableAsset(id) => not_editable(id),
        error => error.into(),
    })
}
