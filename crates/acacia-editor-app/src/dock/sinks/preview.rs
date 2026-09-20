use acacia_editor::state::EditorPanelSnapshot;
use slint::SharedString;

use super::PanelSurfaces;

#[cfg(feature = "editor-package-acacia-ui")]
use acacia_editor::authoring_source::is_ui_document_asset;
use acacia_editor::presentation::asset_structure::AssetStructurePanel;
#[cfg(feature = "editor-package-acacia-ui")]
use acacia_editor::presentation::assets::selected_asset;
#[cfg(feature = "editor-package-acacia-ui")]
use acacia_editor::presentation::preview::css_source_preview;
use acacia_editor::presentation::preview::{asset_preview_context, world_viewport_context};

pub(super) fn set_viewport_context(surfaces: &PanelSurfaces, snapshot: &EditorPanelSnapshot) {
    let bridge = surfaces.bridge();
    bridge.set_viewport_context_kind(SharedString::from("world"));
    let (label, detail, message, has_preview) = world_viewport_context(snapshot);
    bridge.set_viewport_context_label(SharedString::from(label.as_str()));
    bridge.set_viewport_context_detail(SharedString::from(detail.as_str()));
    bridge.set_viewport_context_message(SharedString::from(message.as_str()));
    bridge.set_viewport_context_has_preview(has_preview);
}

pub(super) fn set_asset_preview_context(surfaces: &PanelSurfaces, snapshot: &EditorPanelSnapshot) {
    let panel = surfaces.asset_preview();
    #[cfg(feature = "editor-package-acacia-ui")]
    panel.set_asset_preview_ui_mode(match snapshot.presentation.ui_preview_mode {
        acacia_editor::presentation::preview::UiDocumentPreviewMode::Document => 0,
        acacia_editor::presentation::preview::UiDocumentPreviewMode::Overlay => 1,
        acacia_editor::presentation::preview::UiDocumentPreviewMode::Camera2D => 2,
        acacia_editor::presentation::preview::UiDocumentPreviewMode::World2D => 3,
    });
    let (label, detail, message, has_preview) =
        asset_preview_context(snapshot, &AssetStructurePanel::from_snapshot(snapshot));
    panel.set_asset_preview_label(SharedString::from(label.as_str()));
    panel.set_asset_preview_detail(SharedString::from(detail.as_str()));
    panel.set_asset_preview_message(SharedString::from(message.as_str()));
    panel.set_asset_preview_has_preview(has_preview);
    #[cfg(feature = "editor-package-acacia-ui")]
    let ui_document = selected_asset(snapshot).is_some_and(is_ui_document_asset);
    #[cfg(not(feature = "editor-package-acacia-ui"))]
    let ui_document = false;
    panel.set_asset_preview_ui_document(ui_document);

    // Plain-text source preview (CSS today): fed straight from the asset file
    // into the read-only monospace text view, never through the GPU frame.
    let source_text = css_source_preview_cfg(snapshot);
    panel.set_asset_preview_source(source_text.is_some());
    panel.set_asset_preview_source_text(SharedString::from(
        source_text.unwrap_or_default().as_str(),
    ));
}

/// Feature-gated wrapper so the non-`acacia-ui` build still compiles the setter
/// with no CSS preview text.
#[cfg(feature = "editor-package-acacia-ui")]
fn css_source_preview_cfg(snapshot: &EditorPanelSnapshot) -> Option<String> {
    selected_asset(snapshot).and_then(|asset| css_source_preview(snapshot, asset))
}

#[cfg(not(feature = "editor-package-acacia-ui"))]
fn css_source_preview_cfg(_snapshot: &EditorPanelSnapshot) -> Option<String> {
    None
}
