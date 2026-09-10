use acacia_editor::authoring_source::node_asset_source_path;
#[cfg(feature = "editor-package-acacia-ui")]
use acacia_editor::authoring_source::project_source_file;
#[cfg(feature = "editor-package-acacia-ui")]
use acacia_editor::authoring_source::ui_document_source_path;
use acacia_editor::presentation::preview::AssetPreviewSelection;
#[cfg(feature = "editor-package-acacia-ui")]
use acacia_editor::presentation::preview::UiDocumentPreviewMode;

use acacia_core::AssetId;
use acacia_editor::session::EditorSession;
use acacia_editor::state::{AssetEntry, EditorPanelSnapshot, EditorStateError};
#[cfg(feature = "editor-package-acacia-ui")]
use acacia_node::TransformData2D;
use acacia_node::{NodeData, NodeFile, NodeHeader, NodeSettings, TransformData3D};
use glam::{Quat, Vec3};

use crate::viewport_contract::ViewportRenderer;
use acacia_editor::authoring_source::is_image_path;

use crate::viewport_preview_key::ViewportPreviewKey;
#[cfg(feature = "editor-package-acacia-ui")]
pub const UI_PREVIEW_REFERENCE_WIDTH: u32 = 960;
#[cfg(feature = "editor-package-acacia-ui")]
pub const UI_PREVIEW_REFERENCE_HEIGHT: u32 = 448;

struct ViewportPreviewWorld {
    key: ViewportPreviewKey,
    world: NodeFile,
    selection: Option<String>,
    #[cfg(all(
        feature = "editor-package-acacia-ui",
        feature = "editor-package-acacia-rendering3d"
    ))]
    ui_selection: Option<String>,
}

fn preview_content_matches(
    active_key: Option<&ViewportPreviewKey>,
    preview_key: &ViewportPreviewKey,
) -> bool {
    active_key == Some(preview_key)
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

pub fn sync_authoring_viewport_preview(
    session: &EditorSession,
    renderer: &mut ViewportRenderer,
    active_key: &mut Option<ViewportPreviewKey>,
) -> Result<bool, String> {
    let snapshot = session.snapshot();
    let preview = match session.to_node_file() {
        Ok(world) => ViewportPreviewWorld {
            key: ViewportPreviewKey::World,
            world,
            selection: (!snapshot.selected_node_id.is_empty()).then_some(snapshot.selected_node_id),
            #[cfg(all(
                feature = "editor-package-acacia-ui",
                feature = "editor-package-acacia-rendering3d"
            ))]
            ui_selection: None,
        },
        Err(EditorStateError::NoWorldDocument) => empty_viewport_preview_world("world"),
        Err(err) => return Err(format!("viewport world serialize failed: {err}")),
    };
    renderer.set_selection(preview.selection.clone());
    if preview_content_matches(active_key.as_ref(), &preview.key) {
        return Ok(false);
    }

    renderer.reload_world(&preview.world)?;
    renderer.set_selection(preview.selection);
    *active_key = Some(preview.key);
    Ok(true)
}

pub fn sync_asset_preview(
    selection: &AssetPreviewSelection,
    session: &EditorSession,
    renderer: &mut ViewportRenderer,
    active_key: &mut Option<ViewportPreviewKey>,
) -> Result<bool, String> {
    let snapshot = session.snapshot();
    #[cfg(all(
        feature = "editor-package-acacia-animation3d",
        feature = "editor-package-acacia-rendering3d"
    ))]
    if let Some(view) = snapshot
        .retarget_panel
        .as_ref()
        .filter(|view| view.asset_id.to_string() == snapshot.selected_asset_id)
    {
        let rest = view
            .preview
            .is_none()
            .then(|| view.rest_pose_preview())
            .flatten();
        if view.preview.is_some() || rest.is_some() {
            let clip_id = view.preview.as_ref().map(|preview| preview.clip_id);
            let key = ViewportPreviewKey::Retarget {
                asset_id: view.asset_id,
                clip_id,
                source_skeleton: view.descriptor.source_skeleton,
                target_skeleton: view.descriptor.target_skeleton,
                draft_revision: view.revision,
                preview_revision: view.preview.as_ref().map_or(0, |preview| preview.revision),
            };
            if preview_content_matches(active_key.as_ref(), &key) {
                return Ok(false);
            }
            let frame = !key.preserves_retarget_framing(active_key.as_ref());
            renderer.reload_world(&empty_viewport_preview_world("retarget").world)?;
            renderer.set_selection(None);
            #[cfg(feature = "editor-package-acacia-ui")]
            renderer.set_ui_selection_highlight(None);
            let pose = view
                .preview
                .as_ref()
                .and_then(|preview| preview.pose.as_ref().ok())
                .or(rest.as_ref());
            if let Some(pose) = pose {
                renderer.show_retarget_pose(pose, frame);
            }
            *active_key = Some(key);
            return Ok(true);
        }
    }
    #[cfg(all(
        feature = "editor-package-acacia-animation3d",
        feature = "editor-package-acacia-rendering3d"
    ))]
    if let Some(view) = &snapshot.skeleton_inspection {
        #[cfg(feature = "editor-package-acacia-ui")]
        renderer.set_ui_selection_highlight(None);
        let pose = match &view.data {
            Ok(pose) => pose,
            Err(_) => {
                let empty = empty_viewport_preview_world("skeleton-error");
                if preview_content_matches(active_key.as_ref(), &empty.key) {
                    return Ok(false);
                }
                renderer.reload_world(&empty.world)?;
                renderer.set_selection(None);
                *active_key = Some(empty.key);
                return Ok(true);
            }
        };
        let matching_structure = selection.asset_id == view.asset_id;
        let selected = selection
            .element_id
            .as_str()
            .strip_prefix("bone:")
            .and_then(|index| index.parse::<usize>().ok())
            .filter(|index| matching_structure && *index < pose.bones.len());
        let mode = selection.skeleton_mode;
        let key = ViewportPreviewKey::Skeleton {
            asset_id: view.asset_id.clone(),
            object_sha256: view.object_sha256.clone(),
            selected,
            mode,
        };
        if preview_content_matches(active_key.as_ref(), &key) {
            return Ok(false);
        }
        let frame = !matches!(active_key, Some(ViewportPreviewKey::Skeleton { asset_id, object_sha256, .. })
            if *asset_id == view.asset_id && *object_sha256 == view.object_sha256);
        renderer.reload_world(&empty_viewport_preview_world("skeleton").world)?;
        renderer.show_skeleton_pose(pose, mode, selected, frame);
        *active_key = Some(key);
        return Ok(true);
    }
    let preview = asset_preview_world(selection, &snapshot)?;
    renderer.set_selection(preview.selection.clone());
    // Mirror the Asset Structure element selection into the UI-document preview
    // highlight, independent of the node-gizmo selection above. Kept in sync on
    // every call (even when the preview key is unchanged) so switching to a
    // non-UI asset clears any prior element highlight.
    #[cfg(all(
        feature = "editor-package-acacia-ui",
        feature = "editor-package-acacia-rendering3d"
    ))]
    renderer.set_ui_selection_highlight(preview.ui_selection.clone());
    if preview_content_matches(active_key.as_ref(), &preview.key) {
        return Ok(false);
    }

    if asset_preview_uses_runtime_surface(&preview.key) {
        renderer.reload_runtime_world(&preview.world)?;
    } else {
        renderer.reload_world(&preview.world)?;
    }
    renderer.set_selection(preview.selection);
    *active_key = Some(preview.key);
    Ok(true)
}

pub fn asset_preview_uses_runtime_surface(key: &ViewportPreviewKey) -> bool {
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

pub fn asset_preview_runtime_surface_size(key: &ViewportPreviewKey) -> Option<[u32; 2]> {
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

pub fn selected_static_image_preview_asset(snapshot: &EditorPanelSnapshot) -> Option<&AssetEntry> {
    selected_asset_preview_asset(snapshot).filter(|asset| is_image_path(&asset.path))
}

pub fn static_image_preview_key(asset: &AssetEntry) -> ViewportPreviewKey {
    ViewportPreviewKey::StaticImage {
        asset_id: asset.id.clone(),
        source_path: asset.path.clone(),
        import_action_sha256: asset.import_action_sha256.clone(),
    }
}

fn asset_preview_target_asset<'a>(
    selection: &AssetPreviewSelection,
    snapshot: &'a EditorPanelSnapshot,
) -> Option<&'a AssetEntry> {
    let structure_asset_id = &selection.asset_id;
    if !structure_asset_id.is_empty()
        && let Some(asset) = snapshot
            .assets
            .iter()
            .find(|asset| asset.id == *structure_asset_id && is_asset_preview_asset(asset))
    {
        return Some(asset);
    }
    selected_asset_preview_asset(snapshot).filter(|asset| is_asset_preview_asset(asset))
}

fn is_asset_preview_asset(asset: &AssetEntry) -> bool {
    is_node_preview_asset(asset) || is_ui_document_preview_asset(asset)
}

fn is_node_preview_asset(asset: &AssetEntry) -> bool {
    asset.kind == "acacia.node.nodeasset" || node_asset_source_path(&asset.path).is_some()
}

#[cfg(feature = "editor-package-acacia-ui")]
pub fn is_ui_document_preview_asset(asset: &AssetEntry) -> bool {
    asset.kind == "acacia.uicore.compileduidocument"
        || ui_document_source_path(&asset.path).is_some()
}

#[cfg(not(feature = "editor-package-acacia-ui"))]
pub fn is_ui_document_preview_asset(_asset: &AssetEntry) -> bool {
    false
}

mod worlds;
use worlds::asset_preview_world;
#[cfg(feature = "editor-package-acacia-ui")]
#[allow(unused_imports)]
pub use worlds::ui_document_preview_world;

const THUMBNAIL_CAMERA_YAW: f32 = -2.356_194_5; // -135 degrees
const THUMBNAIL_CAMERA_PITCH: f32 = 0.615_479_7; // ~35.26 degrees
const THUMBNAIL_CAMERA_FOV_DEG: f32 = 40.0;
/// Neutral studio background so a model reads against it without matching a
/// common base color.
const THUMBNAIL_CLEAR_COLOR: [f32; 4] = [0.16, 0.17, 0.20, 1.0];

/// A finite camera pose plus depth range that frames an axis-aligned bounds box.
pub struct ThumbnailCameraFraming {
    pub transform: TransformData3D,
    pub near: f32,
    pub far: f32,
}

fn sanitize_vec3(value: [f32; 3], fallback: Vec3) -> Vec3 {
    let value = Vec3::from_array(value);
    if value.is_finite() { value } else { fallback }
}

/// Compute a finite, degenerate-safe camera transform + depth range that frames
/// the axis-aligned bounds `[min, max]` at the editor's default 3/4 angle.
/// Inverted, zero-size, or non-finite inputs collapse to a unit box so the
/// result is always finite (the C5 "degenerate/zero bounds without NaN" rule).
pub fn frame_thumbnail_camera(min: [f32; 3], max: [f32; 3]) -> ThumbnailCameraFraming {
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
        transform: TransformData3D {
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
pub fn thumbnail_camera_node(parent: AssetId, min: [f32; 3], max: [f32; 3]) -> NodeData {
    let framing = frame_thumbnail_camera(min, max);
    let mut camera = acacia_binary::Table::new();
    camera.insert(
        "ProjectionType".to_string(),
        acacia_binary::Value::String("Perspective".to_string()),
    );
    camera.insert(
        "Fov".to_string(),
        acacia_binary::Value::Float(THUMBNAIL_CAMERA_FOV_DEG as f64),
    );
    camera.insert(
        "Near".to_string(),
        acacia_binary::Value::Float(framing.near as f64),
    );
    camera.insert(
        "Far".to_string(),
        acacia_binary::Value::Float(framing.far as f64),
    );
    camera.insert("Priority".to_string(), acacia_binary::Value::Integer(100));
    camera.insert(
        "ClearMode".to_string(),
        acacia_binary::Value::String("SolidColor".to_string()),
    );
    camera.insert(
        "ClearColorR".to_string(),
        acacia_binary::Value::Float(THUMBNAIL_CLEAR_COLOR[0] as f64),
    );
    camera.insert(
        "ClearColorG".to_string(),
        acacia_binary::Value::Float(THUMBNAIL_CLEAR_COLOR[1] as f64),
    );
    camera.insert(
        "ClearColorB".to_string(),
        acacia_binary::Value::Float(THUMBNAIL_CLEAR_COLOR[2] as f64),
    );
    camera.insert(
        "ClearColorA".to_string(),
        acacia_binary::Value::Float(THUMBNAIL_CLEAR_COLOR[3] as f64),
    );
    let mut components = acacia_binary::Table::new();
    components.insert("Camera3D".to_string(), acacia_binary::Value::Table(camera));
    NodeData {
        id: thumbnail_node_id("camera").uuid(),
        name: "ModelThumbnailCamera".into(),
        order: 3,
        parent: Some(parent.uuid()),
        dimension: Some("3d".into()),
        transform_3d: Some(framing.transform),
        transform_2d: None,
        components,
        scripts: acacia_binary::Table::new(),
        refs: Default::default(),
        instance: None,
        overrides: None,
    }
}

/// A `DirectionalLight3D` keyed to the camera's view direction so the model's
/// camera-facing faces are lit. The 140,000 lux key is deliberately brighter
/// than daylight (1.4x) because the lit shader has no ambient term, keeping the
/// thumbnail from going black. Extra pitch tilts the key above the view axis for
/// a little form. Ignored by unlit materials.
pub fn thumbnail_light_node(parent: AssetId) -> NodeData {
    let mut light = acacia_binary::Table::new();
    light.insert(
        "color".to_string(),
        acacia_binary::Value::Array(vec![
            acacia_binary::Value::Float(1.0),
            acacia_binary::Value::Float(1.0),
            acacia_binary::Value::Float(1.0),
        ]),
    );
    light.insert(
        "intensity".to_string(),
        acacia_binary::Value::Float(140000.0),
    );
    light.insert(
        "casts_shadows".to_string(),
        acacia_binary::Value::Boolean(true),
    );
    light.insert(
        "contact_shadows".to_string(),
        acacia_binary::Value::Boolean(false),
    );
    light.insert(
        "angular_diameter".to_string(),
        acacia_binary::Value::Float(0.53),
    );
    light.insert(
        "shadow_resolution".to_string(),
        acacia_binary::Value::Integer(1024),
    );
    let mut components = acacia_binary::Table::new();
    components.insert(
        "DirectionalLight3D".to_string(),
        acacia_binary::Value::Table(light),
    );
    let rotation = Quat::from_rotation_y(THUMBNAIL_CAMERA_YAW)
        * Quat::from_rotation_x(THUMBNAIL_CAMERA_PITCH + 0.3);
    NodeData {
        id: thumbnail_node_id("light").uuid(),
        name: "ModelThumbnailLight".into(),
        order: 2,
        parent: Some(parent.uuid()),
        dimension: Some("3d".into()),
        transform_3d: Some(TransformData3D {
            position: [0.0, 0.0, 0.0],
            rotation: rotation.to_array(),
            scale: [1.0, 1.0, 1.0],
        }),
        transform_2d: None,
        components,
        scripts: acacia_binary::Table::new(),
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
pub fn thumbnail_preview_world(
    instance_path: &str,
    bounds: Option<([f32; 3], [f32; 3])>,
) -> NodeFile {
    let root_id = thumbnail_node_id("root");
    let mut nodes = vec![
        NodeData {
            id: root_id.uuid(),
            name: "ModelThumbnailRoot".into(),
            order: 0,
            parent: None,
            dimension: Some("3d".into()),
            transform_3d: Some(TransformData3D::default()),
            transform_2d: None,
            components: acacia_binary::Table::new(),
            scripts: acacia_binary::Table::new(),
            refs: Default::default(),
            instance: None,
            overrides: None,
        },
        NodeData {
            id: thumbnail_node_id("model").uuid(),
            name: "ModelThumbnail".into(),
            order: 1,
            parent: Some(root_id.uuid()),
            dimension: Some("3d".into()),
            transform_3d: Some(TransformData3D::default()),
            transform_2d: None,
            components: acacia_binary::Table::new(),
            scripts: acacia_binary::Table::new(),
            refs: Default::default(),
            instance: Some(instance_path.into()),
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
            format_version: acacia_node::NODE_FILE_FORMAT,
            settings: NodeSettings::default(),
        },
        nodes,
    }
}

pub(crate) fn empty_authoring_world() -> NodeFile {
    empty_viewport_preview_world("world").world
}

fn empty_viewport_preview_world(context: &'static str) -> ViewportPreviewWorld {
    ViewportPreviewWorld {
        key: ViewportPreviewKey::Empty { context },
        world: NodeFile {
            header: NodeHeader {
                id: AssetId::from_stable_name("acacia://editor/viewport/empty-preview").uuid(),
                name: "Empty Viewport Preview".to_string(),
                format_version: acacia_node::NODE_FILE_FORMAT,
                settings: NodeSettings::default(),
            },
            nodes: vec![NodeData {
                id: AssetId::from_stable_name("acacia://editor/viewport/empty-preview/root").uuid(),
                name: "EmptyPreviewRoot".into(),
                order: 0,
                parent: None,
                dimension: Some("general".into()),
                transform_3d: None,
                transform_2d: None,
                components: acacia_binary::Table::new(),
                scripts: acacia_binary::Table::new(),
                refs: Default::default(),
                instance: None,
                overrides: None,
            }],
        },
        selection: None,
        #[cfg(all(
            feature = "editor-package-acacia-ui",
            feature = "editor-package-acacia-rendering3d"
        ))]
        ui_selection: None,
    }
}

#[cfg(all(test, feature = "editor-package-acacia-ui"))]
#[path = "tests/viewport_preview.rs"]
mod tests;
