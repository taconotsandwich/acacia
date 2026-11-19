use super::asset_structure::AssetStructurePanel;
use super::assets::selected_asset;
use super::hierarchy::preorder_indices;
#[cfg(feature = "editor-package-acacia-ui")]
use crate::authoring_source::{
    is_css_stylesheet_asset, is_ui_document_asset, read_css_asset_source,
};
use crate::authoring_source::{is_image_path, is_node_asset, read_node_asset_nodes};
use crate::state::{AssetEntry, EditorPanelSnapshot};

pub mod provider;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg(feature = "editor-package-acacia-ui")]
pub enum UiDocumentPreviewMode {
    #[default]
    Document,
    Overlay,
    Camera2D,
    World2D,
}

#[cfg(feature = "editor-package-acacia-ui")]
impl UiDocumentPreviewMode {
    pub fn key(self) -> &'static str {
        match self {
            Self::Document => "document",
            Self::Overlay => "overlay",
            Self::Camera2D => "camera2d",
            Self::World2D => "world2d",
        }
    }

    pub fn render_mode(self) -> &'static str {
        match self {
            Self::Document | Self::Overlay => "ScreenSpaceOverlay",
            Self::Camera2D => "ScreenSpaceCamera",
            Self::World2D => "WorldSpace",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct AssetPreviewSelection {
    pub asset_id: String,
    pub element_id: String,
    #[cfg(feature = "editor-package-acacia-ui")]
    pub ui_mode: UiDocumentPreviewMode,
}

impl AssetPreviewSelection {
    pub fn from_snapshot(snapshot: &EditorPanelSnapshot) -> Self {
        let structure = AssetStructurePanel::from_snapshot(snapshot);
        Self {
            asset_id: structure.asset_id,
            element_id: structure.selected_id,
            #[cfg(feature = "editor-package-acacia-ui")]
            ui_mode: snapshot.presentation.ui_preview_mode,
        }
    }
}

pub fn world_viewport_context(snapshot: &EditorPanelSnapshot) -> (String, String, String, bool) {
    let detail = if snapshot.selected_node_ids.len() > 1 {
        format!("{} selected nodes", snapshot.selected_node_ids.len())
    } else if !snapshot.selected_node_name.is_empty() {
        format!("Selected node: {}", snapshot.selected_node_name)
    } else {
        // NOT `snapshot.viewport_status` -- that is a one-shot per-command
        // message ("Deleted node: X", "World saved.", ...) that a mutating
        // command leaves behind after clearing the selection. Falling back to
        // it here made this caption disagree with the "No selection" the
        // inspector's own status text shows the same instant (finding N4).
        // Transient action feedback belongs on the toast overlay (X1), not
        // recycled as a stale selection caption.
        "No selection".to_string()
    };
    ("World".to_string(), detail, String::new(), true)
}

pub fn asset_preview_context(
    snapshot: &EditorPanelSnapshot,
    structure: &AssetStructurePanel,
) -> (String, String, String, bool) {
    #[cfg(feature = "editor-package-acacia-animation3d")]
    if let Some(preview) = super::clip_preview::selected_clip_preview(snapshot) {
        let rendered = cfg!(feature = "editor-package-acacia-rendering3d");
        return (
            "Animation clip preview".into(),
            match &preview.frame.pose {
                Ok(_) => format!(
                    "{:.3} / {:.3} s. Bones: blue. Selected: yellow. Root motion: orange.",
                    preview.frame.time, preview.facts.duration
                ),
                Err(error) => error.clone(),
            },
            if rendered {
                "Scrub in Animation. Drag here to orbit.".into()
            } else {
                "Preview rendering requires the rendering3d editor package.".into()
            },
            rendered && preview.frame.pose.is_ok(),
        );
    }
    #[cfg(all(
        feature = "editor-package-acacia-animation3d",
        feature = "editor-package-acacia-graph"
    ))]
    if let Some(view) = snapshot
        .ik_panel
        .as_ref()
        .filter(|view| view.asset_id.to_string() == snapshot.selected_asset_id)
    {
        let renders = cfg!(feature = "editor-package-acacia-rendering3d");
        return (
            "Inverse kinematics preview".into(),
            view.title.clone(),
            if renders {
                "Drag a target to move it. Drag elsewhere to orbit.".into()
            } else {
                "Preview rendering requires the rendering3d editor package.".into()
            },
            renders && view.pose.is_some(),
        );
    }
    #[cfg(feature = "editor-package-acacia-animation3d")]
    if let Some(view) = snapshot
        .montage_panel
        .as_ref()
        .filter(|view| view.asset_id.to_string() == snapshot.selected_asset_id)
    {
        let renders = cfg!(feature = "editor-package-acacia-rendering3d");
        let (detail, enabled) = match &view.preview {
            Ok(preview) => (
                super::montage::preview_status(preview),
                preview.pose.is_ok(),
            ),
            Err(error) => (error.clone(), false),
        };
        return (
            "Montage preview".into(),
            detail,
            if renders {
                "Scrub in Animation. Drag here to orbit.".into()
            } else {
                "Preview rendering requires the rendering3d editor package.".into()
            },
            renders && enabled,
        );
    }
    #[cfg(feature = "editor-package-acacia-animation3d")]
    if let Some(view) = snapshot
        .motion_database_panel
        .as_ref()
        .filter(|view| view.asset_id.to_string() == snapshot.selected_asset_id)
    {
        let renders = cfg!(feature = "editor-package-acacia-rendering3d");
        let (detail, enabled) = match &view.preview {
            Ok(preview) => (
                super::motion_database::preview_status(preview),
                preview.pose.is_ok(),
            ),
            Err(error) => (error.clone(), false),
        };
        return (
            "Motion database preview".into(),
            detail,
            if renders {
                "Scrub in Animation. Drag here to orbit.".into()
            } else {
                "Preview rendering requires the rendering3d editor package.".into()
            },
            renders && enabled,
        );
    }
    #[cfg(feature = "editor-package-acacia-animation3d")]
    if let Some(view) = snapshot
        .retarget_panel
        .as_ref()
        .filter(|view| view.asset_id.to_string() == snapshot.selected_asset_id)
    {
        if let Some(preview) = &view.preview {
            return (
                "Retarget motion preview".into(),
                match &preview.pose {
                    Ok(_) => format!(
                        "{:.3} / {:.3} s. Source: blue. Target: orange.",
                        preview.time, preview.duration
                    ),
                    Err(error) => error.clone(),
                },
                if cfg!(feature = "editor-package-acacia-rendering3d") {
                    "Scrub in Animation. Drag here to orbit.".into()
                } else {
                    "Preview rendering requires the rendering3d editor package.".into()
                },
                cfg!(feature = "editor-package-acacia-rendering3d") && preview.pose.is_ok(),
            );
        }
        if view.source_skeleton.is_some() && view.target_skeleton.is_some() {
            return (
                "Retarget rest-pose comparison".into(),
                "Source: blue. Target: orange. Both show their imported rest pose.".into(),
                if cfg!(feature = "editor-package-acacia-rendering3d") {
                    "Drag to orbit. Choose a source clip in Animation to preview mapped motion."
                        .into()
                } else {
                    "Preview rendering requires the rendering3d editor package.".into()
                },
                cfg!(feature = "editor-package-acacia-rendering3d"),
            );
        }
    }
    let Some(asset) = selected_asset(snapshot) else {
        return (
            "Asset Preview".to_string(),
            "Select a structured asset to preview.".to_string(),
            String::new(),
            false,
        );
    };

    let selected_id = &structure.selected_id;
    let selected_name = structure
        .rows
        .iter()
        .find(|row| !selected_id.is_empty() && row.id == *selected_id)
        .map(|row| row.name.clone());
    let status = structure.status.clone();
    let structure_kind = structure.kind.label().to_string();
    let kind = if structure_kind.is_empty() {
        asset.kind.clone()
    } else {
        structure_kind
    };
    if let Some(view) = &snapshot.skeleton_inspection {
        let detail = match &view.data {
            Ok(_) if !cfg!(feature = "editor-package-acacia-rendering3d") =>
                "Skeleton rendering requires the rendering3d editor package. Bone properties remain available in the Inspector.".into(),
            Ok(pose) => format!(
                "{} bones. Select a bone in Asset Structure to inspect its matrices.",
                pose.bones.len()
            ),
            Err(error) => error.clone(),
        };
        return (
            format!("Skeleton: {}", view.asset_name),
            detail,
            "Right-drag to orbit. Rest: blue. Bind: orange. Selected: yellow.".into(),
            cfg!(feature = "editor-package-acacia-rendering3d") && view.data.is_ok(),
        );
    }
    if let Some(preview) = snapshot
        .presentation
        .asset_preview
        .as_ref()
        .filter(|preview| preview.asset_id == asset.id)
    {
        let (detail, message) = preview.panel_text();
        return (format!("{kind}: {}", asset.name), detail, message, false);
    }
    let image_preview = is_image_path(&asset.path);
    let component_summary =
        node_asset_preview_component_summary(snapshot, asset, selected_id.as_str());
    #[cfg(feature = "editor-package-acacia-ui")]
    let ui_preview_message = if is_ui_document_asset(asset) {
        ui_preview_mode_message(snapshot.presentation.ui_preview_mode)
    } else {
        String::new()
    };
    #[cfg(not(feature = "editor-package-acacia-ui"))]
    let ui_preview_message = String::new();
    let detail = if image_preview {
        format!("Image {}", asset.path)
    } else if let Some(name) = selected_name {
        if component_summary.is_empty() {
            format!("Selected structure row: {name}")
        } else {
            format!("Selected structure row: {name} | {component_summary}")
        }
    } else if !status.is_empty() {
        status
    } else {
        format!("Authoring {}", asset.path)
    };
    let has_preview = asset_has_preview(asset);
    (
        format!("{kind}: {}", asset.name),
        detail,
        ui_preview_message,
        has_preview,
    )
}

/// Which assets the Asset Preview panel can render. Depends only on the asset,
/// not on bridge/view state, so it is exercised directly by the sink tests.
pub fn asset_has_preview(asset: &AssetEntry) -> bool {
    is_image_path(&asset.path)
        || (cfg!(all(
            feature = "editor-package-acacia-animation3d",
            feature = "editor-package-acacia-rendering3d"
        )) && asset.kind == "acacia.animation3d.skeleton")
        || is_node_asset(asset)
        || is_ui_document_preview_asset_cfg(asset)
        || is_css_stylesheet_preview_asset_cfg(asset)
}

fn node_asset_preview_component_summary(
    snapshot: &EditorPanelSnapshot,
    asset: &AssetEntry,
    selected_node_id: &str,
) -> String {
    if !is_node_asset(asset) {
        return String::new();
    }
    let Ok(nodes) = read_node_asset_nodes(&snapshot.project_path, asset) else {
        return String::new();
    };
    let selected_id = if nodes.iter().any(|node| node.id == selected_node_id) {
        selected_node_id.to_string()
    } else {
        preorder_indices(&nodes)
            .first()
            .map(|index| nodes[*index].id.clone())
            .unwrap_or_default()
    };
    let Some(node) = nodes.iter().find(|node| node.id == selected_id) else {
        return String::new();
    };
    let component_count = node.components.len();
    let script_count = node.scripts.len();
    match (component_count, script_count) {
        (0, 0) => "No components or scripts".to_string(),
        (_, 0) => format!("{component_count} components"),
        (0, _) => format!("{script_count} scripts"),
        _ => format!("{component_count} components, {script_count} scripts"),
    }
}

#[cfg(feature = "editor-package-acacia-ui")]
fn is_ui_document_preview_asset_cfg(asset: &AssetEntry) -> bool {
    is_ui_document_asset(asset)
}

#[cfg(not(feature = "editor-package-acacia-ui"))]
fn is_ui_document_preview_asset_cfg(_asset: &AssetEntry) -> bool {
    false
}

#[cfg(feature = "editor-package-acacia-ui")]
fn is_css_stylesheet_preview_asset_cfg(asset: &AssetEntry) -> bool {
    is_css_stylesheet_asset(asset)
}

#[cfg(not(feature = "editor-package-acacia-ui"))]
fn is_css_stylesheet_preview_asset_cfg(_asset: &AssetEntry) -> bool {
    false
}

/// Cap the source-text preview so the panel never blocks on a pathologically
/// large stylesheet. No shared project-file read guard exists to reuse, so this
/// local cap keeps the read-only text view bounded; the runtime still parses the
/// full file — only the editor preview is trimmed.
#[cfg(feature = "editor-package-acacia-ui")]
const SOURCE_PREVIEW_BYTE_CAP: usize = 512 * 1024;

/// The plain-text source for a `.css` asset, capped at [`SOURCE_PREVIEW_BYTE_CAP`]
/// with a truncation notice. `None` for any non-CSS asset (images, node assets,
/// UI documents, and kindless assets are left to their existing previews). A read
/// failure is surfaced as the message text so the panel explains itself rather
/// than showing an empty box.
#[cfg(feature = "editor-package-acacia-ui")]
pub fn css_source_preview(snapshot: &EditorPanelSnapshot, asset: &AssetEntry) -> Option<String> {
    if !is_css_stylesheet_asset(asset) {
        return None;
    }
    let text = match read_css_asset_source(&snapshot.project_path, asset) {
        Ok((_source_file, css)) => truncate_source_preview(css),
        Err(message) => message,
    };
    Some(text)
}

#[cfg(feature = "editor-package-acacia-ui")]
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

#[cfg(feature = "editor-package-acacia-ui")]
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
