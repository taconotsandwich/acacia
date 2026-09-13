#[cfg(feature = "editor-package-acacia-ui")]
use crate::AssetPreviewContract;
use crate::{AssetStructureContract, MainWindow};
use acacia_editor_host::viewport_preview::AssetPreviewSelection;
#[cfg(feature = "editor-package-acacia-ui")]
use acacia_editor_host::viewport_preview::UiDocumentPreviewMode;
use slint::ComponentHandle;

pub(super) fn asset_preview_selection(window: &MainWindow) -> AssetPreviewSelection {
    let structure = window.global::<AssetStructureContract>();
    AssetPreviewSelection {
        asset_id: structure
            .get_asset_structure_selected_asset_id()
            .to_string(),
        element_id: structure.get_asset_structure_selected_id().to_string(),
        #[cfg(feature = "editor-package-acacia-ui")]
        ui_mode: ui_document_preview_mode(
            window
                .global::<AssetPreviewContract>()
                .get_asset_preview_ui_mode(),
        ),
    }
}

#[cfg(feature = "editor-package-acacia-ui")]
pub(super) fn ui_document_preview_mode(value: i32) -> UiDocumentPreviewMode {
    match value {
        1 => UiDocumentPreviewMode::Overlay,
        2 => UiDocumentPreviewMode::Camera2D,
        3 => UiDocumentPreviewMode::World2D,
        _ => UiDocumentPreviewMode::Document,
    }
}
