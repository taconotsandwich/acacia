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
pub enum UIAuthoringError {
    #[error(transparent)]
    Project(#[from] acacia_editor::project::EditorProjectError),
    #[error(transparent)]
    UIDocument(#[from] crate::ui_document::UIDocumentError),
    #[error(transparent)]
    IO(#[from] std::io::Error),
    #[error("asset '{0}' is not an editable UI document")]
    NotEditableUIDocument(String),
    #[error("asset '{0}' is not an editable CSS stylesheet")]
    NotEditableCssStylesheet(String),
    #[error("stylesheet href '{href}' in UI document asset '{asset}' is not a project-local .css file")]
    InvalidUIStylesheetHref { asset: String, href: String },
    #[error("stylesheet href '{href}' for UI document asset '{asset}' was not found")]
    UIStylesheetNotFound { asset: String, href: String },
}
#[cfg(test)]
#[path = "tests/project/mod.rs"]
mod tests;

fn open_source(
    state: &acacia_editor::state::EditorState,
    asset: &str,
    not_editable: fn(String) -> UIAuthoringError,
) -> Result<acacia_editor::project::AssetDocument, UIAuthoringError> {
    acacia_editor::project::AssetDocument::open(state, asset).map_err(|error| match error {
        acacia_editor::project::EditorProjectError::NotEditableAsset(id) => not_editable(id),
        error => error.into(),
    })
}
