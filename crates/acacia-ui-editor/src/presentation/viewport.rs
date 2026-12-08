//! The UI package's viewport preview: the selected UI document mounted on a
//! synthetic canvas, rendered on the runtime surface at the canvas's
//! reference resolution. The Camera2D and World2D modes author Rendering2D
//! nodes, so they need the `rendering2d` feature; without it their canvas
//! names no camera or placement and fails to load.

use acacia_core::AssetId;
use acacia_editor::authoring_source::{is_node_asset, project_source_file};
use acacia_editor::package::{PackageViewportPreview, PreviewSurface, ViewportPreviewProvider};
use acacia_editor::presentation::preview::{AssetPreviewSelection, UiDocumentPreviewMode};
use acacia_editor::state::{AssetEntry, EditorPanelSnapshot};
use acacia_editor_host::viewport_preview_key::viewport_source_stamp;
use acacia_node::{NodeData, NodeFile, NodeHeader, NodeSettings};

use crate::authoring_source::{is_ui_document_asset, ui_document_source_path};
use crate::presentation::preview::{UiDocumentCanvasPreviewSettings, ui_document_canvas_preview_settings};

const UI_DOCUMENT_VIEWPORT: ViewportPreviewProvider = ViewportPreviewProvider {
    package: "acacia-ui",
    preview,
};

fn preview<'a>(
    selection: &'a AssetPreviewSelection,
    snapshot: &'a EditorPanelSnapshot,
) -> Option<PackageViewportPreview<'a>> {
    let asset = preview_target_asset(selection, snapshot).filter(|asset| is_ui_document_asset(asset))?;
    Some(
        ui_document_preview(asset, snapshot, &selection.element_id, selection.ui_mode)
            .unwrap_or_else(PackageViewportPreview::Failed),
    )
}

/// The Asset Structure's asset when it previews in the viewport, else the
/// selected asset when it does. Node assets preview too, so a node asset
/// in the structure keeps the preview from a selected UI document.
fn preview_target_asset<'a>(
    selection: &AssetPreviewSelection,
    snapshot: &'a EditorPanelSnapshot,
) -> Option<&'a AssetEntry> {
    let previews = |asset: &AssetEntry| is_node_asset(asset) || is_ui_document_asset(asset);
    if !selection.asset_id.is_empty()
        && let Some(asset) = snapshot
            .assets
            .iter()
            .find(|asset| asset.id == selection.asset_id && previews(asset))
    {
        return Some(asset);
    }
    snapshot
        .assets
        .iter()
        .find(|asset| asset.id == snapshot.selected_asset_id)
        .filter(|asset| previews(asset))
}

fn preview_render_size(settings: UiDocumentCanvasPreviewSettings) -> [u32; 2] {
    [
        settings.reference_resolution[0].round().max(1.0) as u32,
        settings.reference_resolution[1].round().max(1.0) as u32,
    ]
}

fn ui_document_preview<'a>(
    asset: &AssetEntry,
    snapshot: &EditorPanelSnapshot,
    selected_element_id: &str,
    preview_mode: UiDocumentPreviewMode,
) -> Result<PackageViewportPreview<'a>, String> {
    let source = ui_document_source_path(&asset.path)
        .ok_or_else(|| format!("Asset {} is not a UIDocument source.", asset.id))?;
    let source_file = project_source_file(&snapshot.project_path, &source)
        .ok_or_else(|| format!("UIDocument source '{source}' was not found."))?;
    let canvas_settings = ui_document_canvas_preview_settings(snapshot, asset.id.as_str());
    let render_size = preview_render_size(canvas_settings);
    let source_stamp = viewport_source_stamp(&source_file)?;
    Ok(PackageViewportPreview::World {
        world: "ui-document",
        content: format!(
            "{}\n{source}\n{}\n{render_size:?}\n{source_stamp:?}",
            asset.id,
            preview_mode.key()
        ),
        nodes: ui_document_preview_world(asset, preview_mode, canvas_settings)?,
        surface: PreviewSurface::Runtime { size: render_size },
        highlight: (!selected_element_id.is_empty()).then(|| selected_element_id.to_string()),
    })
}

fn ui_document_preview_world(
    asset: &AssetEntry,
    preview_mode: UiDocumentPreviewMode,
    settings: UiDocumentCanvasPreviewSettings,
) -> Result<NodeFile, String> {
    let document_id = asset
        .id
        .parse::<AssetId>()
        .map_err(|err| format!("UIDocument asset id '{}' is invalid: {err}", asset.id))?;
    let canvas_id = AssetId::from_stable_name("acacia://editor/viewport/ui-preview/canvas").uuid();
    #[cfg(feature = "rendering2d")]
    let (camera_node, placement_node) = (
        matches!(
            preview_mode,
            UiDocumentPreviewMode::Camera2D | UiDocumentPreviewMode::World2D
        )
        .then(ui_preview_camera_node),
        (preview_mode == UiDocumentPreviewMode::World2D).then(ui_preview_world_placement_node),
    );
    // Without Rendering2D there is no camera or placement to author, so a
    // Camera2D or World2D canvas names none and fails to load.
    #[cfg(not(feature = "rendering2d"))]
    let (camera_node, placement_node): (Option<NodeData>, Option<NodeData>) = (None, None);
    let camera_id = camera_node.as_ref().map(|node| node.id);
    let placement_id = placement_node.as_ref().map(|node| node.id);
    let mut canvas = acacia_binary::Table::new();
    canvas.insert(
        "Document".to_string(),
        acacia_binary::Value::String(document_id.to_string()),
    );
    canvas.insert(
        "RenderMode".to_string(),
        acacia_binary::Value::String(preview_mode.render_mode().to_string()),
    );
    canvas.insert(
        "ScaleMode".to_string(),
        acacia_binary::Value::String("ScaleWithScreenSize".to_string()),
    );
    canvas.insert("TargetWindow".to_string(), acacia_binary::Value::Integer(0));
    canvas.insert("SortLayer".to_string(), acacia_binary::Value::Integer(1));
    canvas.insert("SortOrder".to_string(), acacia_binary::Value::Integer(0));
    canvas.insert(
        "ReferenceResolution".to_string(),
        acacia_binary::Value::Array(vec![
            acacia_binary::Value::Float(settings.reference_resolution[0] as f64),
            acacia_binary::Value::Float(settings.reference_resolution[1] as f64),
        ]),
    );
    canvas.insert(
        "ScreenMatchMode".to_string(),
        acacia_binary::Value::String("MatchWidthOrHeight".to_string()),
    );
    canvas.insert(
        "MatchWidthOrHeight".to_string(),
        acacia_binary::Value::Float(settings.match_width_or_height as f64),
    );
    canvas.insert(
        "PixelsPerUnit".to_string(),
        acacia_binary::Value::Float(settings.pixels_per_unit as f64),
    );
    canvas.insert(
        "WorldSize".to_string(),
        acacia_binary::Value::Array(if preview_mode == UiDocumentPreviewMode::World2D {
            vec![acacia_binary::Value::Float(8.0), acacia_binary::Value::Float(4.5)]
        } else {
            vec![
                acacia_binary::Value::Float(settings.world_size[0] as f64),
                acacia_binary::Value::Float(settings.world_size[1] as f64),
            ]
        }),
    );
    canvas.insert(
        "DepthTest".to_string(),
        acacia_binary::Value::Boolean(settings.depth_test),
    );
    canvas.insert(
        "FaceCamera".to_string(),
        acacia_binary::Value::Boolean(settings.face_camera),
    );
    canvas.insert(
        "TargetCamera".to_string(),
        acacia_binary::Value::String(if preview_mode == UiDocumentPreviewMode::Camera2D {
            camera_id.map(|id| id.to_string()).unwrap_or_default()
        } else {
            String::new()
        }),
    );
    canvas.insert(
        "WorldPlacement".to_string(),
        acacia_binary::Value::String(if preview_mode == UiDocumentPreviewMode::World2D {
            placement_id.map(|id| id.to_string()).unwrap_or_default()
        } else {
            String::new()
        }),
    );

    let mut components = acacia_binary::Table::new();
    components.insert("UICanvas".to_string(), acacia_binary::Value::Table(canvas));

    let mut nodes = Vec::new();
    if let Some(camera_node) = camera_node {
        nodes.push(camera_node);
    }
    if let Some(placement_node) = placement_node {
        nodes.push(placement_node);
    }
    nodes.push(NodeData {
        id: canvas_id,
        name: "UICanvasPreview".into(),
        order: 0,
        parent: None,
        dimension: Some("general".into()),
        transform_3d: None,
        transform_2d: None,
        components,
        scripts: acacia_binary::Table::new(),
        refs: Default::default(),
        instance: None,
        overrides: None,
    });

    Ok(NodeFile {
        header: NodeHeader {
            id: AssetId::from_stable_name("acacia://editor/viewport/ui-preview/header").uuid(),
            name: format!("{} UI Preview", asset.name),
            format_version: acacia_node::NODE_FILE_FORMAT,
            settings: NodeSettings::default(),
        },
        nodes,
    })
}

#[cfg(feature = "rendering2d")]
fn ui_preview_camera_node() -> NodeData {
    let mut camera = acacia_binary::Table::new();
    camera.insert("BackgroundA".to_string(), acacia_binary::Value::Float(1.0));
    camera.insert("BackgroundB".to_string(), acacia_binary::Value::Float(0.02));
    camera.insert("BackgroundG".to_string(), acacia_binary::Value::Float(0.02));
    camera.insert("BackgroundR".to_string(), acacia_binary::Value::Float(0.02));
    camera.insert("Priority".to_string(), acacia_binary::Value::Integer(0));
    camera.insert("Zoom".to_string(), acacia_binary::Value::Float(1.0));
    let mut components = acacia_binary::Table::new();
    components.insert("Camera2D".to_string(), acacia_binary::Value::Table(camera));
    NodeData {
        id: AssetId::from_stable_name("acacia://editor/viewport/ui-preview/camera2d").uuid(),
        name: "UIPreviewCamera2D".into(),
        order: 0,
        parent: None,
        dimension: Some("2d".into()),
        transform_3d: None,
        transform_2d: Some(acacia_node::TransformData2D::default()),
        components,
        scripts: acacia_binary::Table::new(),
        refs: Default::default(),
        instance: None,
        overrides: None,
    }
}

#[cfg(feature = "rendering2d")]
fn ui_preview_world_placement_node() -> NodeData {
    NodeData {
        id: AssetId::from_stable_name("acacia://editor/viewport/ui-preview/world-placement2d").uuid(),
        name: "UIPreviewPlacement2D".into(),
        order: 0,
        parent: None,
        dimension: Some("2d".into()),
        transform_3d: None,
        transform_2d: Some(acacia_node::TransformData2D::default()),
        components: acacia_binary::Table::new(),
        scripts: acacia_binary::Table::new(),
        refs: Default::default(),
        instance: None,
        overrides: None,
    }
}

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(UI_DOCUMENT_VIEWPORT);
}

#[cfg(all(test, feature = "rendering2d"))]
mod tests {
    use acacia_core::AssetId;
    use acacia_editor::{presentation::preview::UiDocumentPreviewMode, state::AssetEntry};

    use super::ui_document_preview_world;
    use crate::presentation::preview::UiDocumentCanvasPreviewSettings;

    #[test]
    fn preview_world_sets_world_placement_only_for_world2d_mode() {
        let asset = AssetEntry::new(
            AssetId::new().to_string(),
            "hud.html",
            "UIDocument",
            "assets/ui/hud.html",
        );
        let overlay = ui_document_preview_world(
            &asset,
            UiDocumentPreviewMode::Overlay,
            UiDocumentCanvasPreviewSettings::default(),
        )
        .unwrap();
        let overlay_canvas = overlay
            .nodes
            .iter()
            .find_map(|node| node.components.get("UICanvas").and_then(acacia_binary::Value::as_table))
            .unwrap();
        assert_eq!(
            overlay_canvas.get("WorldPlacement"),
            Some(&acacia_binary::Value::String(String::new()))
        );

        let world2d = ui_document_preview_world(
            &asset,
            UiDocumentPreviewMode::World2D,
            UiDocumentCanvasPreviewSettings::default(),
        )
        .unwrap();
        let world2d_canvas = world2d
            .nodes
            .iter()
            .find_map(|node| node.components.get("UICanvas").and_then(acacia_binary::Value::as_table))
            .unwrap();
        let placement = world2d_canvas
            .get("WorldPlacement")
            .and_then(acacia_binary::Value::as_str)
            .unwrap();
        assert!(!placement.is_empty());
    }
}
