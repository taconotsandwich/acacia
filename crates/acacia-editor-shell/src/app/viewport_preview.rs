use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use acacia_core::AssetId;
use acacia_editor::host::EditorHost;
use acacia_editor::state::{AssetEntry, EditorPanelSnapshot};
#[cfg(feature = "editor-package-acacia-ui")]
use acacia_node::Transform2DData;
use acacia_node::{NodeData, NodeFile, NodeHeader, NodeSettings};
use slint::ComponentHandle;

use crate::thumbnails::is_image_path;
use crate::viewport_contract::ViewportRenderer;
use crate::{EditorBridge, MainWindow};

#[cfg(feature = "editor-package-acacia-ui")]
use super::{UiDocumentPreviewMode, UI_PREVIEW_REFERENCE_HEIGHT, UI_PREVIEW_REFERENCE_WIDTH};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum ViewportPreviewKey {
    World,
    Empty {
        context: &'static str,
    },
    StaticImage {
        asset_id: String,
        source_path: String,
        import_fingerprint: String,
    },
    NodeAsset {
        asset_id: String,
        source_path: String,
        selected_node_id: String,
        source_stamp: ViewportSourceStamp,
    },
    #[cfg(feature = "editor-package-acacia-ui")]
    UiDocument {
        asset_id: String,
        source_path: String,
        preview_mode: &'static str,
        render_size: [u32; 2],
        source_stamp: ViewportSourceStamp,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ViewportSourceStamp {
    len: u64,
    modified_nanos: u128,
}

struct ViewportPreviewWorld {
    key: ViewportPreviewKey,
    world: NodeFile,
    selection: Option<String>,
    #[cfg(feature = "editor-package-acacia-ui")]
    ui_selection: Option<String>,
}

fn preview_content_matches(
    active_key: Option<&ViewportPreviewKey>,
    preview_key: &ViewportPreviewKey,
) -> bool {
    active_key == Some(preview_key)
}

/// Wire click-to-select for the rendered UIDocument Asset Preview.
///
/// The panel converts a click into a normalized preview-texture coordinate and
/// emits `preview-pick-element`; here the preview renderer hit-tests that point
/// against its single canvas and drives the same selection path the Asset
/// Structure outline uses, so a preview click and an outline click are
/// indistinguishable downstream. A miss changes nothing, matching the outline's
/// empty-space left-click.
#[cfg(feature = "editor-package-acacia-ui")]
pub(super) fn wire_asset_preview_input(
    window: &MainWindow,
    asset_preview_renderer: &Rc<RefCell<ViewportRenderer>>,
) {
    let bridge = window.global::<EditorBridge>();
    let renderer = Rc::clone(asset_preview_renderer);
    let weak = window.as_weak();
    bridge.on_preview_pick_element(move |nx, ny| {
        let Some(window) = weak.upgrade() else {
            return;
        };
        let bridge = window.global::<EditorBridge>();
        if !bridge.get_asset_preview_ui_document() {
            return;
        }
        if let Some(id) = renderer
            .borrow()
            .ui_document_element_at_normalized([nx, ny])
        {
            bridge.invoke_select_asset_structure_row(slint::SharedString::from(id.as_str()));
        }
    });
}

#[cfg(feature = "editor-package-acacia-ui")]
#[derive(Clone, Copy, Debug, PartialEq)]
struct UiDocumentCanvasPreviewSettings {
    reference_resolution: [f32; 2],
    match_width_or_height: f32,
    pixels_per_unit: f32,
    world_size: [f32; 2],
    depth_test: bool,
    face_camera: bool,
}

#[cfg(feature = "editor-package-acacia-ui")]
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

#[cfg(feature = "editor-package-acacia-ui")]
impl UiDocumentCanvasPreviewSettings {
    fn render_size(self) -> [u32; 2] {
        [
            self.reference_resolution[0].round().max(1.0) as u32,
            self.reference_resolution[1].round().max(1.0) as u32,
        ]
    }
}

pub(super) fn sync_authoring_viewport_preview(
    host: &Rc<RefCell<EditorHost>>,
    renderer: &mut ViewportRenderer,
    active_key: &Rc<RefCell<Option<ViewportPreviewKey>>>,
) -> Result<bool, String> {
    let snapshot = host.borrow().service().snapshot();
    let world = host
        .borrow()
        .service()
        .to_node_file()
        .map_err(|err| format!("viewport world serialize failed: {err}"))?;
    let preview = ViewportPreviewWorld {
        key: ViewportPreviewKey::World,
        world,
        selection: (!snapshot.selected_node_id.is_empty()).then(|| snapshot.selected_node_id),
        #[cfg(feature = "editor-package-acacia-ui")]
        ui_selection: None,
    };
    renderer.set_selection(preview.selection.clone());
    if preview_content_matches(active_key.borrow().as_ref(), &preview.key) {
        return Ok(false);
    }

    renderer.reload_world(&preview.world)?;
    renderer.set_selection(preview.selection);
    *active_key.borrow_mut() = Some(preview.key);
    Ok(true)
}

pub(super) fn sync_asset_preview(
    window: &MainWindow,
    host: &Rc<RefCell<EditorHost>>,
    renderer: &mut ViewportRenderer,
    active_key: &Rc<RefCell<Option<ViewportPreviewKey>>>,
) -> Result<bool, String> {
    let snapshot = host.borrow().service().snapshot();
    let bridge = window.global::<EditorBridge>();
    let preview = asset_preview_world(&bridge, &snapshot)?;
    renderer.set_selection(preview.selection.clone());
    // Mirror the Asset Structure element selection into the UI-document preview
    // highlight, independent of the node-gizmo selection above. Kept in sync on
    // every call (even when the preview key is unchanged) so switching to a
    // non-UI asset clears any prior element highlight.
    #[cfg(feature = "editor-package-acacia-ui")]
    renderer.set_ui_selection_highlight(preview.ui_selection.clone());
    if preview_content_matches(active_key.borrow().as_ref(), &preview.key) {
        return Ok(false);
    }

    if asset_preview_uses_runtime_surface(&preview.key) {
        renderer.reload_runtime_world(&preview.world)?;
    } else {
        renderer.reload_world(&preview.world)?;
    }
    renderer.set_selection(preview.selection);
    *active_key.borrow_mut() = Some(preview.key);
    Ok(true)
}

pub(super) fn asset_preview_uses_runtime_surface(key: &ViewportPreviewKey) -> bool {
    #[cfg(feature = "editor-package-acacia-ui")]
    {
        matches!(key, ViewportPreviewKey::UiDocument { .. })
    }
    #[cfg(not(feature = "editor-package-acacia-ui"))]
    {
        let _ = key;
        false
    }
}

pub(super) fn asset_preview_runtime_surface_size(key: &ViewportPreviewKey) -> Option<[u32; 2]> {
    #[cfg(feature = "editor-package-acacia-ui")]
    {
        match key {
            ViewportPreviewKey::UiDocument { render_size, .. } => Some(*render_size),
            _ => None,
        }
    }
    #[cfg(not(feature = "editor-package-acacia-ui"))]
    {
        let _ = key;
        None
    }
}

fn selected_asset_preview_asset(snapshot: &EditorPanelSnapshot) -> Option<&AssetEntry> {
    snapshot
        .assets
        .iter()
        .find(|asset| asset.id == snapshot.selected_asset_id)
}

pub(super) fn selected_static_image_preview_asset(
    snapshot: &EditorPanelSnapshot,
) -> Option<&AssetEntry> {
    selected_asset_preview_asset(snapshot).filter(|asset| is_image_path(&asset.path))
}

pub(super) fn static_image_preview_key(asset: &AssetEntry) -> ViewportPreviewKey {
    ViewportPreviewKey::StaticImage {
        asset_id: asset.id.clone(),
        source_path: asset.path.clone(),
        import_fingerprint: asset.import_fingerprint.clone(),
    }
}

fn asset_preview_target_asset<'a>(
    bridge: &EditorBridge,
    snapshot: &'a EditorPanelSnapshot,
) -> Option<&'a AssetEntry> {
    let structure_asset_id = bridge.get_asset_structure_selected_asset_id().to_string();
    if !structure_asset_id.is_empty() {
        if let Some(asset) = snapshot
            .assets
            .iter()
            .find(|asset| asset.id == structure_asset_id && is_asset_preview_asset(asset))
        {
            return Some(asset);
        }
    }
    selected_asset_preview_asset(snapshot).filter(|asset| is_asset_preview_asset(asset))
}

fn is_asset_preview_asset(asset: &AssetEntry) -> bool {
    is_node_preview_asset(asset) || is_ui_document_preview_asset(asset)
}

fn is_node_preview_asset(asset: &AssetEntry) -> bool {
    asset.kind == "Node" || node_asset_source_path(&asset.path).is_some()
}

#[cfg(feature = "editor-package-acacia-ui")]
pub(super) fn is_ui_document_preview_asset(asset: &AssetEntry) -> bool {
    asset.kind == "UIDocument" || ui_document_source_path(&asset.path).is_some()
}

#[cfg(not(feature = "editor-package-acacia-ui"))]
pub(super) fn is_ui_document_preview_asset(_asset: &AssetEntry) -> bool {
    false
}

fn node_asset_source_path(path: &str) -> Option<String> {
    let source = path.split_once('#').map(|(file, _)| file).unwrap_or(path);
    let ext = Path::new(source)
        .extension()
        .and_then(|value| value.to_str())?;
    matches!(ext, "acacia").then(|| source.to_string())
}

#[cfg(feature = "editor-package-acacia-ui")]
fn ui_document_source_path(path: &str) -> Option<String> {
    let source = path.split_once('#').map(|(file, _)| file).unwrap_or(path);
    let ext = Path::new(source)
        .extension()
        .and_then(|value| value.to_str())?;
    matches!(ext, "html" | "htm").then(|| source.to_string())
}

fn project_source_file(project_path: &str, source: &str) -> Option<PathBuf> {
    let project_dir = Path::new(project_path);
    for candidate in [
        project_dir.join(source),
        project_dir.join("assets").join(source),
    ] {
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn viewport_source_stamp(path: &Path) -> Result<ViewportSourceStamp, String> {
    let metadata = std::fs::metadata(path)
        .map_err(|err| format!("Failed to inspect {}: {err}", path.display()))?;
    let modified_nanos = metadata
        .modified()
        .ok()
        .and_then(|modified| modified.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    Ok(ViewportSourceStamp {
        len: metadata.len(),
        modified_nanos,
    })
}

fn asset_preview_world(
    bridge: &EditorBridge,
    snapshot: &EditorPanelSnapshot,
) -> Result<ViewportPreviewWorld, String> {
    let Some(asset) = asset_preview_target_asset(bridge, snapshot) else {
        return Ok(empty_viewport_preview_world("asset"));
    };

    if is_node_preview_asset(asset) {
        node_asset_preview_world(
            asset,
            snapshot,
            bridge.get_asset_structure_selected_id().as_str(),
        )
    } else {
        #[cfg(feature = "editor-package-acacia-ui")]
        if is_ui_document_preview_asset(asset) {
            return ui_document_preview_surface_world(
                asset,
                snapshot,
                bridge.get_asset_structure_selected_id().as_str(),
                UiDocumentPreviewMode::from_bridge_value(bridge.get_asset_preview_ui_mode()),
            );
        }
        Ok(empty_viewport_preview_world("asset"))
    }
}

fn node_asset_preview_world(
    asset: &AssetEntry,
    snapshot: &EditorPanelSnapshot,
    selected_node_id: &str,
) -> Result<ViewportPreviewWorld, String> {
    if !is_node_preview_asset(asset) {
        return Ok(empty_viewport_preview_world("asset"));
    };

    let source = node_asset_source_path(&asset.path)
        .ok_or_else(|| format!("Asset {} is not a Node asset source.", asset.id))?;
    let source_file = project_source_file(&snapshot.project_path, &source)
        .ok_or_else(|| format!("Node asset source '{source}' was not found."))?;
    let content = std::fs::read_to_string(&source_file)
        .map_err(|err| format!("Failed to read {}: {err}", source_file.display()))?;
    let world: NodeFile = toml::from_str(&content)
        .map_err(|err| format!("Failed to parse {}: {err}", source_file.display()))?;
    let selected_node_id = selected_node_id.to_string();
    Ok(ViewportPreviewWorld {
        key: ViewportPreviewKey::NodeAsset {
            asset_id: asset.id.clone(),
            source_path: source,
            selected_node_id: selected_node_id.clone(),
            source_stamp: viewport_source_stamp(&source_file)?,
        },
        world,
        selection: (!selected_node_id.is_empty()).then_some(selected_node_id),
        #[cfg(feature = "editor-package-acacia-ui")]
        ui_selection: None,
    })
}

#[cfg(feature = "editor-package-acacia-ui")]
fn ui_document_preview_surface_world(
    asset: &AssetEntry,
    snapshot: &EditorPanelSnapshot,
    selected_element_id: &str,
    preview_mode: UiDocumentPreviewMode,
) -> Result<ViewportPreviewWorld, String> {
    if !is_ui_document_preview_asset(asset) {
        return Ok(empty_viewport_preview_world("asset"));
    }

    let source = ui_document_source_path(&asset.path)
        .ok_or_else(|| format!("Asset {} is not a UIDocument source.", asset.id))?;
    let source_file = project_source_file(&snapshot.project_path, &source)
        .ok_or_else(|| format!("UIDocument source '{source}' was not found."))?;
    let canvas_settings = ui_document_canvas_preview_settings(snapshot, asset.id.as_str());
    let render_size = canvas_settings.render_size();
    Ok(ViewportPreviewWorld {
        key: ViewportPreviewKey::UiDocument {
            asset_id: asset.id.clone(),
            source_path: source,
            preview_mode: preview_mode.key(),
            render_size,
            source_stamp: viewport_source_stamp(&source_file)?,
        },
        world: ui_document_preview_world_with_settings(asset, preview_mode, canvas_settings)?,
        selection: None,
        ui_selection: (!selected_element_id.is_empty()).then(|| selected_element_id.to_string()),
    })
}

#[cfg(feature = "editor-package-acacia-ui")]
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
                .and_then(toml::Value::as_table)
        })
        .find_map(|canvas| {
            (canvas.get("Document").and_then(toml::Value::as_str) == Some(asset_id))
                .then(|| ui_document_canvas_preview_settings_from_table(canvas))
        })
        .unwrap_or_default()
}

#[cfg(feature = "editor-package-acacia-ui")]
fn ui_document_canvas_preview_settings_from_table(
    canvas: &toml::Table,
) -> UiDocumentCanvasPreviewSettings {
    let mut settings = UiDocumentCanvasPreviewSettings::default();
    if let Some(resolution) = canvas
        .get("ReferenceResolution")
        .and_then(toml::Value::as_array)
    {
        if let (Some(width), Some(height)) = (
            resolution.first().and_then(toml_value_as_f32),
            resolution.get(1).and_then(toml_value_as_f32),
        ) {
            settings.reference_resolution = [width.max(1.0), height.max(1.0)];
        }
    }
    if let Some(value) = canvas.get("MatchWidthOrHeight").and_then(toml_value_as_f32) {
        settings.match_width_or_height = value.clamp(0.0, 1.0);
    }
    if let Some(value) = canvas.get("PixelsPerUnit").and_then(toml_value_as_f32) {
        settings.pixels_per_unit = value.max(0.0001);
    }
    if let Some(world_size) = canvas.get("WorldSize").and_then(toml::Value::as_array) {
        if let (Some(width), Some(height)) = (
            world_size.first().and_then(toml_value_as_f32),
            world_size.get(1).and_then(toml_value_as_f32),
        ) {
            settings.world_size = [width.max(0.0001), height.max(0.0001)];
        }
    }
    if let Some(value) = canvas.get("DepthTest").and_then(toml::Value::as_bool) {
        settings.depth_test = value;
    }
    if let Some(value) = canvas.get("FaceCamera").and_then(toml::Value::as_bool) {
        settings.face_camera = value;
    }
    settings
}

#[cfg(feature = "editor-package-acacia-ui")]
fn toml_value_as_f32(value: &toml::Value) -> Option<f32> {
    match value {
        toml::Value::Float(value) => Some(*value as f32),
        toml::Value::Integer(value) => Some(*value as f32),
        _ => None,
    }
}

#[cfg(feature = "editor-package-acacia-ui")]
#[cfg_attr(not(test), allow(dead_code))]
pub(super) fn ui_document_preview_world(
    asset: &AssetEntry,
    preview_mode: UiDocumentPreviewMode,
) -> Result<NodeFile, String> {
    ui_document_preview_world_with_settings(
        asset,
        preview_mode,
        UiDocumentCanvasPreviewSettings::default(),
    )
}

#[cfg(feature = "editor-package-acacia-ui")]
fn ui_document_preview_world_with_settings(
    asset: &AssetEntry,
    preview_mode: UiDocumentPreviewMode,
    settings: UiDocumentCanvasPreviewSettings,
) -> Result<NodeFile, String> {
    let document_id = asset
        .id
        .parse::<AssetId>()
        .map_err(|err| format!("UIDocument asset id '{}' is invalid: {err}", asset.id))?;
    let canvas_id = AssetId::from_stable_name("acacia://editor/viewport/ui-preview/canvas").uuid();
    let camera_node = matches!(
        preview_mode,
        UiDocumentPreviewMode::Camera2D | UiDocumentPreviewMode::World2D
    )
    .then(ui_preview_camera_node);
    let placement_node =
        (preview_mode == UiDocumentPreviewMode::World2D).then(ui_preview_world_placement_node);
    let camera_id = camera_node.as_ref().map(|node| node.id);
    let placement_id = placement_node.as_ref().map(|node| node.id);
    let mut canvas = toml::Table::new();
    canvas.insert(
        "Document".to_string(),
        toml::Value::String(document_id.to_string()),
    );
    canvas.insert(
        "RenderMode".to_string(),
        toml::Value::String(preview_mode.render_mode().to_string()),
    );
    canvas.insert(
        "ScaleMode".to_string(),
        toml::Value::String("ScaleWithScreenSize".to_string()),
    );
    canvas.insert("TargetWindow".to_string(), toml::Value::Integer(0));
    canvas.insert("SortOrder".to_string(), toml::Value::Integer(0));
    canvas.insert(
        "ReferenceResolution".to_string(),
        toml::Value::Array(vec![
            toml::Value::Float(settings.reference_resolution[0] as f64),
            toml::Value::Float(settings.reference_resolution[1] as f64),
        ]),
    );
    canvas.insert(
        "ScreenMatchMode".to_string(),
        toml::Value::String("MatchWidthOrHeight".to_string()),
    );
    canvas.insert(
        "MatchWidthOrHeight".to_string(),
        toml::Value::Float(settings.match_width_or_height as f64),
    );
    canvas.insert(
        "PixelsPerUnit".to_string(),
        toml::Value::Float(settings.pixels_per_unit as f64),
    );
    canvas.insert(
        "WorldSize".to_string(),
        toml::Value::Array(if preview_mode == UiDocumentPreviewMode::World2D {
            vec![toml::Value::Float(8.0), toml::Value::Float(4.5)]
        } else {
            vec![
                toml::Value::Float(settings.world_size[0] as f64),
                toml::Value::Float(settings.world_size[1] as f64),
            ]
        }),
    );
    canvas.insert(
        "DepthTest".to_string(),
        toml::Value::Boolean(settings.depth_test),
    );
    canvas.insert(
        "FaceCamera".to_string(),
        toml::Value::Boolean(settings.face_camera),
    );
    canvas.insert(
        "TargetCamera".to_string(),
        toml::Value::String(if preview_mode == UiDocumentPreviewMode::Camera2D {
            camera_id.map(|id| id.to_string()).unwrap_or_default()
        } else {
            String::new()
        }),
    );
    canvas.insert(
        "WorldPlacement".to_string(),
        toml::Value::String(if preview_mode == UiDocumentPreviewMode::World2D {
            placement_id.map(|id| id.to_string()).unwrap_or_default()
        } else {
            String::new()
        }),
    );

    let mut components = toml::Table::new();
    components.insert("UICanvas".to_string(), toml::Value::Table(canvas));

    let mut nodes = Vec::new();
    if let Some(camera_node) = camera_node {
        nodes.push(camera_node);
    }
    if let Some(placement_node) = placement_node {
        nodes.push(placement_node);
    }
    nodes.push(NodeData {
        id: canvas_id,
        name: "UICanvasPreview".to_string(),
        order: 0,
        parent: None,
        dimension: Some("general".to_string()),
        transform_3d: None,
        transform_2d: None,
        components,
        scripts: toml::Table::new(),
        refs: Default::default(),
        instance: None,
        overrides: None,
    });

    Ok(NodeFile {
        header: NodeHeader {
            id: AssetId::from_stable_name("acacia://editor/viewport/ui-preview/header").uuid(),
            name: format!("{} UI Preview", asset.name),
            format_version: 1,
            settings: NodeSettings::default(),
        },
        nodes,
    })
}

#[cfg(feature = "editor-package-acacia-ui")]
fn ui_preview_camera_node() -> NodeData {
    let mut camera = toml::Table::new();
    camera.insert("BackgroundA".to_string(), toml::Value::Float(1.0));
    camera.insert("BackgroundB".to_string(), toml::Value::Float(0.02));
    camera.insert("BackgroundG".to_string(), toml::Value::Float(0.02));
    camera.insert("BackgroundR".to_string(), toml::Value::Float(0.02));
    camera.insert("Priority".to_string(), toml::Value::Integer(0));
    camera.insert("Zoom".to_string(), toml::Value::Float(1.0));
    let mut components = toml::Table::new();
    components.insert("Camera2D".to_string(), toml::Value::Table(camera));
    NodeData {
        id: AssetId::from_stable_name("acacia://editor/viewport/ui-preview/camera2d").uuid(),
        name: "UIPreviewCamera2D".to_string(),
        order: 0,
        parent: None,
        dimension: Some("2d".to_string()),
        transform_3d: None,
        transform_2d: Some(Transform2DData::default()),
        components,
        scripts: toml::Table::new(),
        refs: Default::default(),
        instance: None,
        overrides: None,
    }
}

#[cfg(feature = "editor-package-acacia-ui")]
fn ui_preview_world_placement_node() -> NodeData {
    NodeData {
        id: AssetId::from_stable_name("acacia://editor/viewport/ui-preview/world-placement2d")
            .uuid(),
        name: "UIPreviewPlacement2D".to_string(),
        order: 0,
        parent: None,
        dimension: Some("2d".to_string()),
        transform_3d: None,
        transform_2d: Some(Transform2DData::default()),
        components: toml::Table::new(),
        scripts: toml::Table::new(),
        refs: Default::default(),
        instance: None,
        overrides: None,
    }
}

fn empty_viewport_preview_world(context: &'static str) -> ViewportPreviewWorld {
    ViewportPreviewWorld {
        key: ViewportPreviewKey::Empty { context },
        world: NodeFile {
            header: NodeHeader {
                id: AssetId::from_stable_name("acacia://editor/viewport/empty-preview").uuid(),
                name: "Empty Viewport Preview".to_string(),
                format_version: 1,
                settings: NodeSettings::default(),
            },
            nodes: vec![NodeData {
                id: AssetId::from_stable_name("acacia://editor/viewport/empty-preview/root").uuid(),
                name: "EmptyPreviewRoot".to_string(),
                order: 0,
                parent: None,
                dimension: Some("general".to_string()),
                transform_3d: None,
                transform_2d: None,
                components: toml::Table::new(),
                scripts: toml::Table::new(),
                refs: Default::default(),
                instance: None,
                overrides: None,
            }],
        },
        selection: None,
        #[cfg(feature = "editor-package-acacia-ui")]
        ui_selection: None,
    }
}

#[cfg(all(test, feature = "editor-package-acacia-ui"))]
mod tests {
    use super::*;

    #[test]
    fn ui_document_selection_change_keeps_preview_content_current() {
        let mut preview = empty_viewport_preview_world("asset");
        preview.key = ViewportPreviewKey::UiDocument {
            asset_id: "document-id".to_string(),
            source_path: "ui/hud.html".to_string(),
            preview_mode: "document",
            render_size: [1920, 1080],
            source_stamp: ViewportSourceStamp {
                len: 42,
                modified_nanos: 7,
            },
        };
        preview.ui_selection = Some("first".to_string());
        let active_key = preview.key.clone();

        preview.ui_selection = Some("second".to_string());

        assert_eq!(preview.ui_selection.as_deref(), Some("second"));
        assert!(preview_content_matches(Some(&active_key), &preview.key));
    }
}
