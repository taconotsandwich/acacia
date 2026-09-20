#[cfg(feature = "editor-package-acacia-ui")]
use acacia_editor::presentation::preview::UiDocumentPreviewMode;

#[cfg(feature = "editor-package-acacia-ui")]
pub(super) fn ui_document_preview_mode(value: i32) -> UiDocumentPreviewMode {
    match value {
        1 => UiDocumentPreviewMode::Overlay,
        2 => UiDocumentPreviewMode::Camera2D,
        3 => UiDocumentPreviewMode::World2D,
        _ => UiDocumentPreviewMode::Document,
    }
}
