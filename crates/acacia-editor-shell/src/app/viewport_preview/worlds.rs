use super::super::viewport_preview_key::{viewport_source_stamp, ViewportPreviewKey};
use super::*;

pub(super) fn asset_preview_world(
    preview: &AssetPreviewContract,
    structure: &AssetStructureContract,
    snapshot: &EditorPanelSnapshot,
) -> Result<ViewportPreviewWorld, String> {
    let Some(asset) = asset_preview_target_asset(structure, snapshot) else {
        return Ok(empty_viewport_preview_world("asset"));
    };

    if is_node_preview_asset(asset) {
        node_asset_preview_world(
            asset,
            snapshot,
            structure.get_asset_structure_selected_id().as_str(),
        )
    } else {
        #[cfg(feature = "editor-package-acacia-ui")]
        if is_ui_document_preview_asset(asset) {
            return ui_document_preview_surface_world(
                asset,
                snapshot,
                structure.get_asset_structure_selected_id().as_str(),
                UiDocumentPreviewMode::from_bridge_value(preview.get_asset_preview_ui_mode()),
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
    let world = acacia_node::parse_node_file(&content)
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
        #[cfg(all(
            feature = "editor-package-acacia-ui",
            feature = "editor-package-acacia-rendering3d"
        ))]
        ui_selection: None,
    })
}

#[cfg(feature = "editor-package-acacia-ui")]
fn ui_document_preview_surface_world(
    asset: &AssetEntry,
    snapshot: &EditorPanelSnapshot,
    _selected_element_id: &str,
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
        #[cfg(all(
            feature = "editor-package-acacia-ui",
            feature = "editor-package-acacia-rendering3d"
        ))]
        ui_selection: (!_selected_element_id.is_empty()).then(|| _selected_element_id.to_string()),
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

#[cfg(feature = "editor-package-acacia-ui")]
fn ui_document_canvas_preview_settings_from_table(
    canvas: &acacia_binary::Table,
) -> UiDocumentCanvasPreviewSettings {
    let mut settings = UiDocumentCanvasPreviewSettings::default();
    if let Some(resolution) = canvas
        .get("ReferenceResolution")
        .and_then(acacia_binary::Value::as_array)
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
    if let Some(world_size) = canvas
        .get("WorldSize")
        .and_then(acacia_binary::Value::as_array)
    {
        if let (Some(width), Some(height)) = (
            world_size.first().and_then(toml_value_as_f32),
            world_size.get(1).and_then(toml_value_as_f32),
        ) {
            settings.world_size = [width.max(0.0001), height.max(0.0001)];
        }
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

#[cfg(feature = "editor-package-acacia-ui")]
fn toml_value_as_f32(value: &acacia_binary::Value) -> Option<f32> {
    match value {
        acacia_binary::Value::Float(value) => Some(*value as f32),
        acacia_binary::Value::Integer(value) => Some(*value as f32),
        _ => None,
    }
}

#[cfg(feature = "editor-package-acacia-ui")]
#[cfg_attr(not(test), allow(dead_code))]
pub(in crate::app) fn ui_document_preview_world(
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

#[cfg(feature = "editor-package-acacia-ui")]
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
        transform_2d: Some(TransformData2D::default()),
        components,
        scripts: acacia_binary::Table::new(),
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
        name: "UIPreviewPlacement2D".into(),
        order: 0,
        parent: None,
        dimension: Some("2d".into()),
        transform_3d: None,
        transform_2d: Some(TransformData2D::default()),
        components: acacia_binary::Table::new(),
        scripts: acacia_binary::Table::new(),
        refs: Default::default(),
        instance: None,
        overrides: None,
    }
}

// ===========================================================================
// Model thumbnail preview world (C5)
//
// A rendered asset-browser thumbnail is produced by loading the model's
// `<source>#node.acacia` fragment (with its real materials) as an `instance`
// node into a dedicated 128x128 renderer and capturing a single Game View
// frame. The synthetic preview world below assembles that instance under a
// framed authored `Camera3D` and a `DirectionalLight3D`, so `render_runtime`
// draws the model exactly the way the drag-to-instantiate path would.
//
// A bare `MeshFilter3D`/`MeshRenderer3D` node (the literal C5 sketch) renders
// blank here because a mesh with no loaded material is skipped by the draw-list
// pass, and a synthetic mesh carries no material — hence the instance-of-node
// approach, which hydrates the model's authored materials.
// ===========================================================================
