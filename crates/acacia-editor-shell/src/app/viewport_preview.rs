use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use acacia_core::AssetId;
use acacia_editor::host::EditorHost;
use acacia_editor::state::{AssetEntry, EditorPanelSnapshot};
#[cfg(feature = "editor-package-acacia-ui")]
use acacia_node::Transform2DData;
use acacia_node::{NodeData, NodeFile, NodeHeader, NodeSettings, Transform3DData};
use glam::{Quat, Vec3};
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
            window
                .global::<crate::EditorActions>()
                .invoke_select_asset_structure_row(slint::SharedString::from(id.as_str()));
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

mod worlds;
use worlds::asset_preview_world;
#[cfg(feature = "editor-package-acacia-ui")]
#[allow(unused_imports)]
pub(super) use worlds::ui_document_preview_world;

const THUMBNAIL_CAMERA_YAW: f32 = -2.356_194_5; // -135 degrees
const THUMBNAIL_CAMERA_PITCH: f32 = 0.615_479_7; // ~35.26 degrees
const THUMBNAIL_CAMERA_FOV_DEG: f32 = 40.0;
/// Neutral studio background so a model reads against it without matching a
/// common base color.
const THUMBNAIL_CLEAR_COLOR: [f32; 4] = [0.16, 0.17, 0.20, 1.0];

/// A finite camera pose plus depth range that frames an axis-aligned bounds box.
pub(super) struct ThumbnailCameraFraming {
    pub(super) transform: Transform3DData,
    pub(super) near: f32,
    pub(super) far: f32,
}

fn sanitize_vec3(value: [f32; 3], fallback: Vec3) -> Vec3 {
    let value = Vec3::from_array(value);
    if value.is_finite() {
        value
    } else {
        fallback
    }
}

/// Compute a finite, degenerate-safe camera transform + depth range that frames
/// the axis-aligned bounds `[min, max]` at the editor's default 3/4 angle.
/// Inverted, zero-size, or non-finite inputs collapse to a unit box so the
/// result is always finite (the C5 "degenerate/zero bounds without NaN" rule).
pub(super) fn frame_thumbnail_camera(min: [f32; 3], max: [f32; 3]) -> ThumbnailCameraFraming {
    let lo = sanitize_vec3(min, Vec3::splat(-0.5));
    let hi = sanitize_vec3(max, Vec3::splat(0.5));
    // Guard against inverted extents so `center`/`radius` stay well-defined.
    let (lo, hi) = (lo.min(hi), lo.max(hi));
    let center = (lo + hi) * 0.5;
    let mut radius = ((hi - lo) * 0.5).length();
    if !radius.is_finite() || radius <= 1e-4 {
        radius = 0.5;
    }

    let rotation =
        Quat::from_rotation_y(THUMBNAIL_CAMERA_YAW) * Quat::from_rotation_x(THUMBNAIL_CAMERA_PITCH);
    let half_fov = (THUMBNAIL_CAMERA_FOV_DEG.to_radians() * 0.5).max(1e-3);
    // Fit the bounding sphere within the vertical FOV with a small margin, and
    // never let the eye sit on top of the model.
    let distance = ((radius / half_fov.sin()) * 1.2)
        .max(radius * 2.0 + 0.1)
        .max(0.05);
    // Camera3D looks along its local +Z, so the eye sits opposite the view vector.
    let eye = center - rotation * (Vec3::Z * distance);
    let eye = sanitize_vec3(eye.to_array(), Vec3::new(0.0, 1.0, -3.0));

    // Bracket the model: near halfway to the sphere's front, far past its back.
    let near = ((distance - radius) * 0.5).max(distance * 0.02).max(1e-3);
    let far = (distance + radius * 2.0 + 1.0).max(near + 1e-2);

    ThumbnailCameraFraming {
        transform: Transform3DData {
            position: eye.to_array(),
            rotation: rotation.to_array(),
            scale: [1.0, 1.0, 1.0],
        },
        near,
        far,
    }
}

/// A deterministic node id for a thumbnail world, so each reload cleanly replaces
/// the previous one. Returns an [`AssetId`] (its `.uuid()` fills the `NodeData`
/// id/parent fields) to avoid naming the `uuid` crate, which the shell pulls in
/// only as a dev-dependency.
fn thumbnail_node_id(suffix: &str) -> AssetId {
    AssetId::from_stable_name(&format!(
        "acacia://editor/viewport/model-thumbnail/{suffix}"
    ))
}

/// The framed `Camera3D` node for a model thumbnail, parented to `parent`.
pub(super) fn thumbnail_camera_node(parent: AssetId, min: [f32; 3], max: [f32; 3]) -> NodeData {
    let framing = frame_thumbnail_camera(min, max);
    let mut camera = toml::Table::new();
    camera.insert(
        "ProjectionType".to_string(),
        toml::Value::String("Perspective".to_string()),
    );
    camera.insert(
        "Fov".to_string(),
        toml::Value::Float(THUMBNAIL_CAMERA_FOV_DEG as f64),
    );
    camera.insert("Near".to_string(), toml::Value::Float(framing.near as f64));
    camera.insert("Far".to_string(), toml::Value::Float(framing.far as f64));
    camera.insert("Priority".to_string(), toml::Value::Integer(100));
    camera.insert("Enabled".to_string(), toml::Value::Boolean(true));
    camera.insert(
        "ClearMode".to_string(),
        toml::Value::String("SolidColor".to_string()),
    );
    camera.insert(
        "ClearColorR".to_string(),
        toml::Value::Float(THUMBNAIL_CLEAR_COLOR[0] as f64),
    );
    camera.insert(
        "ClearColorG".to_string(),
        toml::Value::Float(THUMBNAIL_CLEAR_COLOR[1] as f64),
    );
    camera.insert(
        "ClearColorB".to_string(),
        toml::Value::Float(THUMBNAIL_CLEAR_COLOR[2] as f64),
    );
    camera.insert(
        "ClearColorA".to_string(),
        toml::Value::Float(THUMBNAIL_CLEAR_COLOR[3] as f64),
    );
    let mut components = toml::Table::new();
    components.insert("Camera3D".to_string(), toml::Value::Table(camera));
    NodeData {
        id: thumbnail_node_id("camera").uuid(),
        name: "ModelThumbnailCamera".to_string(),
        order: 3,
        parent: Some(parent.uuid()),
        dimension: Some("3d".to_string()),
        transform_3d: Some(framing.transform),
        transform_2d: None,
        components,
        scripts: toml::Table::new(),
        refs: Default::default(),
        instance: None,
        overrides: None,
    }
}

/// A `DirectionalLight3D` keyed to the camera's view direction so the model's
/// camera-facing faces are lit (the lit shader has no ambient term, so a
/// front-lit key keeps the thumbnail from going black). Extra pitch tilts the
/// key above the view axis for a little form. Ignored by unlit materials.
pub(super) fn thumbnail_light_node(parent: AssetId) -> NodeData {
    let mut light = toml::Table::new();
    light.insert(
        "color".to_string(),
        toml::Value::Array(vec![
            toml::Value::Float(1.0),
            toml::Value::Float(1.0),
            toml::Value::Float(1.0),
        ]),
    );
    light.insert("intensity".to_string(), toml::Value::Float(1.4));
    light.insert("enabled".to_string(), toml::Value::Boolean(true));
    let mut components = toml::Table::new();
    components.insert("DirectionalLight3D".to_string(), toml::Value::Table(light));
    let rotation = Quat::from_rotation_y(THUMBNAIL_CAMERA_YAW)
        * Quat::from_rotation_x(THUMBNAIL_CAMERA_PITCH + 0.3);
    NodeData {
        id: thumbnail_node_id("light").uuid(),
        name: "ModelThumbnailLight".to_string(),
        order: 2,
        parent: Some(parent.uuid()),
        dimension: Some("3d".to_string()),
        transform_3d: Some(Transform3DData {
            position: [0.0, 0.0, 0.0],
            rotation: rotation.to_array(),
            scale: [1.0, 1.0, 1.0],
        }),
        transform_2d: None,
        components,
        scripts: toml::Table::new(),
        refs: Default::default(),
        instance: None,
        overrides: None,
    }
}

/// Assemble the preview world for a model thumbnail: a root, an `instance` of the
/// model's `#node.acacia` fragment (real materials), a `DirectionalLight3D`, and,
/// when `bounds` are known, a framed `Camera3D`. Ids are deterministic, so each
/// reload cleanly replaces the previous thumbnail world. The bounds-less form is
/// the probe world used to measure the model before framing.
pub(super) fn thumbnail_preview_world(
    instance_path: &str,
    bounds: Option<([f32; 3], [f32; 3])>,
) -> NodeFile {
    let root_id = thumbnail_node_id("root");
    let mut nodes = vec![
        NodeData {
            id: root_id.uuid(),
            name: "ModelThumbnailRoot".to_string(),
            order: 0,
            parent: None,
            dimension: Some("3d".to_string()),
            transform_3d: Some(Transform3DData::default()),
            transform_2d: None,
            components: toml::Table::new(),
            scripts: toml::Table::new(),
            refs: Default::default(),
            instance: None,
            overrides: None,
        },
        NodeData {
            id: thumbnail_node_id("model").uuid(),
            name: "ModelThumbnail".to_string(),
            order: 1,
            parent: Some(root_id.uuid()),
            dimension: Some("3d".to_string()),
            transform_3d: Some(Transform3DData::default()),
            transform_2d: None,
            components: toml::Table::new(),
            scripts: toml::Table::new(),
            refs: Default::default(),
            instance: Some(instance_path.to_string()),
            overrides: None,
        },
        thumbnail_light_node(root_id),
    ];
    if let Some((min, max)) = bounds {
        nodes.push(thumbnail_camera_node(root_id, min, max));
    }
    NodeFile {
        header: NodeHeader {
            id: thumbnail_node_id("header").uuid(),
            name: "Model Thumbnail".to_string(),
            format_version: acacia_node::NODE_FILE_FORMAT_V1,
            settings: NodeSettings::default(),
        },
        nodes,
    }
}

fn empty_viewport_preview_world(context: &'static str) -> ViewportPreviewWorld {
    ViewportPreviewWorld {
        key: ViewportPreviewKey::Empty { context },
        world: NodeFile {
            header: NodeHeader {
                id: AssetId::from_stable_name("acacia://editor/viewport/empty-preview").uuid(),
                name: "Empty Viewport Preview".to_string(),
                format_version: acacia_node::NODE_FILE_FORMAT_V1,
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
mod tests;
