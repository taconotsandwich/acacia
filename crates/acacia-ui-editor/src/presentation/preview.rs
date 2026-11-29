use crate::authoring_source::{
    is_css_stylesheet_asset, is_ui_document_asset, read_css_asset_source,
};
use acacia_editor::package::{
    ASSET_PREVIEWS, ASSET_SOURCE_PREVIEWS, AssetPreviewProvider, AssetSourcePreviewProvider,
};
use acacia_editor::presentation::preview::UiDocumentPreviewMode;
use acacia_editor::state::{AssetEntry, EditorPanelSnapshot};
#[linkme::distributed_slice(ASSET_PREVIEWS)]
static PREVIEW: AssetPreviewProvider = AssetPreviewProvider {
    package: "acacia-ui",
    renders: |asset, _| is_ui_document_asset(asset) || is_css_stylesheet_asset(asset),
    context: |snapshot| {
        let asset = acacia_editor::presentation::assets::selected_asset(snapshot)?;
        if !is_ui_document_asset(asset) && !is_css_stylesheet_asset(asset) {
            return None;
        }
        let structure =
            acacia_editor::presentation::asset_structure::AssetStructurePanel::from_snapshot(
                snapshot,
            );
        let (title, detail, _, renders) =
            acacia_editor::presentation::preview::default_asset_preview_context(
                snapshot, &structure,
            );
        Some((
            title,
            detail,
            if is_ui_document_asset(asset) {
                ui_preview_mode_message(snapshot.presentation.ui_preview_mode)
            } else {
                String::new()
            },
            renders,
        ))
    },
};
#[linkme::distributed_slice(ASSET_SOURCE_PREVIEWS)]
static SOURCE: AssetSourcePreviewProvider = AssetSourcePreviewProvider {
    package: "acacia-ui",
    read: css_source_preview,
};
/// Cap the source-text preview so the panel never blocks on a pathologically
/// large stylesheet. No shared project-file read guard exists to reuse, so this
/// local cap keeps the read-only text view bounded; the runtime still parses the
/// full file — only the editor preview is trimmed.
const SOURCE_PREVIEW_BYTE_CAP: usize = 512 * 1024;

/// The plain-text source for a `.css` asset, capped at [`SOURCE_PREVIEW_BYTE_CAP`]
/// with a truncation notice. `None` for any non-CSS asset (images, node assets,
/// UI documents, and kindless assets are left to their existing previews). A read
/// failure is surfaced as the message text so the panel explains itself rather
/// than showing an empty box.
pub(crate) fn css_source_preview(
    snapshot: &EditorPanelSnapshot,
    asset: &AssetEntry,
) -> Option<String> {
    if !is_css_stylesheet_asset(asset) {
        return None;
    }
    let text = match read_css_asset_source(&snapshot.project_path, asset) {
        Ok((_source_file, css)) => truncate_source_preview(css),
        Err(message) => message,
    };
    Some(text)
}

fn truncate_source_preview(mut source: String) -> String {
    if source.len() <= SOURCE_PREVIEW_BYTE_CAP {
        return source;
    }
    let mut cut = SOURCE_PREVIEW_BYTE_CAP;
    while cut > 0 && !source.is_char_boundary(cut) {
        cut -= 1;
    }
    source.truncate(cut);
    source.push_str("\n\n… preview truncated at 512 KiB …\n");
    source
}

fn ui_preview_mode_message(mode: UiDocumentPreviewMode) -> String {
    match mode {
        UiDocumentPreviewMode::Overlay => {
            "Screen-space overlay preview using the asset preview surface.".to_string()
        }
        UiDocumentPreviewMode::Camera2D => {
            "Screen-space camera preview using a synthetic Camera2D target.".to_string()
        }
        UiDocumentPreviewMode::World2D => {
            "World-space preview using a synthetic 2D placement node.".to_string()
        }
        UiDocumentPreviewMode::Document => {
            "Preview using the matching authored UICanvas target when available.".to_string()
        }
    }
}
