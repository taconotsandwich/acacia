use crate::authoring_source::{is_css_stylesheet_asset, is_ui_document_asset, read_css_asset_source};
use acacia_editor::package::{AssetPreviewPanelProvider, AssetSourcePreviewProvider};
use acacia_editor::presentation::preview::UIDocumentPreviewMode;
use acacia_editor::state::{AssetEntry, EditorPanelSnapshot};
const PREVIEW: AssetPreviewPanelProvider = AssetPreviewPanelProvider {
    package: "acacia-ui",
    renders: |asset, _| is_ui_document_asset(asset) || is_css_stylesheet_asset(asset),
    context: |snapshot| {
        let asset = acacia_editor::presentation::assets::selected_asset(snapshot)?;
        if !is_ui_document_asset(asset) && !is_css_stylesheet_asset(asset) {
            return None;
        }
        let structure = acacia_editor::presentation::asset_structure::AssetStructurePanel::from_snapshot(snapshot);
        let (title, detail, _, renders) =
            acacia_editor::presentation::preview::default_asset_preview_context(snapshot, &structure);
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
const SOURCE: AssetSourcePreviewProvider = AssetSourcePreviewProvider {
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
pub(crate) fn css_source_preview(snapshot: &EditorPanelSnapshot, asset: &AssetEntry) -> Option<String> {
    if !is_css_stylesheet_asset(asset) {
        return None;
    }
    let text = match read_css_asset_source(&snapshot.project_path, asset) {
        Ok((_source_file, css)) => truncate_source_preview(css),
        Err(error) => error.to_string(),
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

fn ui_preview_mode_message(mode: UIDocumentPreviewMode) -> String {
    match mode {
        UIDocumentPreviewMode::Overlay => "Screen-space overlay preview using the asset preview surface.".to_string(),
        UIDocumentPreviewMode::Camera2D => "Screen-space camera preview using a synthetic Camera2D target.".to_string(),
        UIDocumentPreviewMode::World2D => "World-space preview using a synthetic 2D placement node.".to_string(),
        UIDocumentPreviewMode::Document => {
            "Preview using the matching authored UICanvas target when available.".to_string()
        }
    }
}

#[cfg(any(feature = "shell", feature = "world-view"))]
pub(crate) const UI_PREVIEW_REFERENCE_WIDTH: u32 = 960;
#[cfg(any(feature = "shell", feature = "world-view"))]
pub(crate) const UI_PREVIEW_REFERENCE_HEIGHT: u32 = 448;

#[cfg(any(feature = "shell", feature = "world-view"))]
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct UIDocumentCanvasPreviewSettings {
    pub reference_resolution: [f32; 2],
    pub match_width_or_height: f32,
    pub pixels_per_unit: f32,
    pub world_size: [f32; 2],
    pub depth_test: bool,
    pub face_camera: bool,
}

#[cfg(any(feature = "shell", feature = "world-view"))]
impl Default for UIDocumentCanvasPreviewSettings {
    fn default() -> Self {
        Self {
            reference_resolution: [UI_PREVIEW_REFERENCE_WIDTH as f32, UI_PREVIEW_REFERENCE_HEIGHT as f32],
            match_width_or_height: 0.5,
            pixels_per_unit: 100.0,
            world_size: [1.0, 1.0],
            depth_test: false,
            face_camera: false,
        }
    }
}

#[cfg(any(feature = "shell", feature = "world-view"))]
pub(crate) fn ui_document_canvas_preview_settings(
    snapshot: &EditorPanelSnapshot,
    asset_id: &str,
) -> UIDocumentCanvasPreviewSettings {
    snapshot
        .nodes
        .iter()
        .filter_map(|node| node.components.get("UICanvas").and_then(acacia_binary::Value::as_table))
        .find_map(|canvas| {
            (canvas.get("Document").and_then(acacia_binary::Value::as_str) == Some(asset_id))
                .then(|| ui_document_canvas_preview_settings_from_table(canvas))
        })
        .unwrap_or_default()
}

#[cfg(any(feature = "shell", feature = "world-view"))]
fn ui_document_canvas_preview_settings_from_table(canvas: &acacia_binary::Table) -> UIDocumentCanvasPreviewSettings {
    let mut settings = UIDocumentCanvasPreviewSettings::default();
    if let Some(resolution) = canvas
        .get("ReferenceResolution")
        .and_then(acacia_binary::Value::as_array)
        && let (Some(width), Some(height)) = (
            resolution.first().and_then(toml_value_as_f32),
            resolution.get(1).and_then(toml_value_as_f32),
        )
    {
        settings.reference_resolution = [width.max(1.0), height.max(1.0)];
    }
    if let Some(value) = canvas.get("MatchWidthOrHeight").and_then(toml_value_as_f32) {
        settings.match_width_or_height = value.clamp(0.0, 1.0);
    }
    if let Some(value) = canvas.get("PixelsPerUnit").and_then(toml_value_as_f32) {
        settings.pixels_per_unit = value.max(0.0001);
    }
    if let Some(world_size) = canvas.get("WorldSize").and_then(acacia_binary::Value::as_array)
        && let (Some(width), Some(height)) = (
            world_size.first().and_then(toml_value_as_f32),
            world_size.get(1).and_then(toml_value_as_f32),
        )
    {
        settings.world_size = [width.max(0.0001), height.max(0.0001)];
    }
    if let Some(value) = canvas.get("DepthTest").and_then(acacia_binary::Value::as_bool) {
        settings.depth_test = value;
    }
    if let Some(value) = canvas.get("FaceCamera").and_then(acacia_binary::Value::as_bool) {
        settings.face_camera = value;
    }
    settings
}

#[cfg(any(feature = "shell", feature = "world-view"))]
fn toml_value_as_f32(value: &acacia_binary::Value) -> Option<f32> {
    match value {
        acacia_binary::Value::Float(value) => Some(*value as f32),
        acacia_binary::Value::Integer(value) => Some(*value as f32),
        _ => None,
    }
}

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(PREVIEW);
    registry.add(SOURCE);
}
