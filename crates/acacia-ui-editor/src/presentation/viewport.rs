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

const UI_PREVIEW_REFERENCE_WIDTH: u32 = 960;
const UI_PREVIEW_REFERENCE_HEIGHT: u32 = 448;

const UI_DOCUMENT_VIEWPORT: ViewportPreviewProvider = ViewportPreviewProvider {
    package: "acacia-ui",
    preview,
};

fn preview<'a>(
    selection: &'a AssetPreviewSelection,
    snapshot: &'a EditorPanelSnapshot,
) -> Option<PackageViewportPreview<'a>> {
    let asset =
        preview_target_asset(selection, snapshot).filter(|asset| is_ui_document_asset(asset))?;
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
    let render_size = canvas_settings.render_size();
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

#[derive(Clone, Copy, Debug, PartialEq)]
struct UiDocumentCanvasPreviewSettings {
    reference_resolution: [f32; 2],
    match_width_or_height: f32,
    pixels_per_unit: f32,
    world_size: [f32; 2],
    depth_test: bool,
    face_camera: bool,
}

impl Default for UiDocumentCanvasPreviewSettings {
    fn default() -> Self {
        Self {
            reference_resolution: [
                UI_PREVIEW_REFERENCE_WIDTH as f32,
                UI_PREVIEW_REFERENCE_HEIGHT as f32,
            ],
            match_width_or_height: 0.5,
            pixels_per_unit: 100.0,
            world_size: [1.0, 1.0],
            depth_test: false,
            face_camera: false,
        }
    }
}

impl UiDocumentCanvasPreviewSettings {
    fn render_size(self) -> [u32; 2] {
        [
            self.reference_resolution[0].round().max(1.0) as u32,
            self.reference_resolution[1].round().max(1.0) as u32,
        ]
    }
}

fn ui_document_canvas_preview_settings(
    snapshot: &EditorPanelSnapshot,
    asset_id: &str,
) -> UiDocumentCanvasPreviewSettings {
    snapshot
        .nodes
        .iter()
        .filter_map(|node| {
            node.components
                .get("UICanvas")
                .and_then(acacia_binary::Value::as_table)
        })
        .find_map(|canvas| {
            (canvas
                .get("Document")
                .and_then(acacia_binary::Value::as_str)
                == Some(asset_id))
            .then(|| ui_document_canvas_preview_settings_from_table(canvas))
        })
        .unwrap_or_default()
}

fn ui_document_canvas_preview_settings_from_table(
    canvas: &acacia_binary::Table,
) -> UiDocumentCanvasPreviewSettings {
    let mut settings = UiDocumentCanvasPreviewSettings::default();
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
    if let Some(world_size) = canvas
        .get("WorldSize")
        .and_then(acacia_binary::Value::as_array)
        && let (Some(width), Some(height)) = (
            world_size.first().and_then(toml_value_as_f32),
            world_size.get(1).and_then(toml_value_as_f32),
        )
    {
        settings.world_size = [width.max(0.0001), height.max(0.0001)];
    }
    if let Some(value) = canvas
        .get("DepthTest")
        .and_then(acacia_binary::Value::as_bool)
    {
        settings.depth_test = value;
    }
    if let Some(value) = canvas
        .get("FaceCamera")
        .and_then(acacia_binary::Value::as_bool)
    {
        settings.face_camera = value;
    }
    settings
}

fn toml_value_as_f32(value: &acacia_binary::Value) -> Option<f32> {
    match value {
        acacia_binary::Value::Float(value) => Some(*value as f32),
        acacia_binary::Value::Integer(value) => Some(*value as f32),
        _ => None,
    }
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
            vec![
                acacia_binary::Value::Float(8.0),
                acacia_binary::Value::Float(4.5),
            ]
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
        id: AssetId::from_stable_name("acacia://editor/viewport/ui-preview/world-placement2d")
            .uuid(),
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
