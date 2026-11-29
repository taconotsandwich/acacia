//! The animation package's say over the Asset Preview and Asset Structure
//! panels: the caption of each open animation preview, and a skeleton's
//! bones as its structure.

use acacia_editor::package::{AssetPreviewContext, AssetPreviewProvider, AssetStructureProvider};
use acacia_editor::state::{AssetEntry, EditorPanelSnapshot};

#[cfg(feature = "graph")]
use crate::ik_authoring::IkPanelView;
use crate::montage_authoring::MontageEditorSnapshot;
use crate::motion_database_authoring::MotionDatabaseEditorSnapshot;
use crate::retarget_authoring::RetargetEditorSnapshot;

use super::{clip_preview, montage, motion_database, skeleton};

const PACKAGE: &str = "acacia-animation3d";

const SCRUB_HINT: &str = "Scrub in Animation. Drag here to orbit.";
const NO_RENDERING: &str = "Preview rendering requires the rendering3d editor package.";

const ANIMATION_PREVIEWS: AssetPreviewProvider = AssetPreviewProvider {
    package: PACKAGE,
    context: preview_context,
    renders: renders_skeleton,
};

const SKELETON_STRUCTURE: AssetStructureProvider = AssetStructureProvider {
    package: PACKAGE,
    panel: skeleton::panel,
    inspector_rows: skeleton::skeleton_inspector_rows,
};

/// A skeleton renders in the panel by itself once 3D previews render.
fn renders_skeleton(asset: &AssetEntry, renders_3d: bool) -> bool {
    renders_3d && asset.kind == "acacia.animation3d.skeleton"
}

fn hint(rendered: &str, renders_3d: bool) -> String {
    if renders_3d { rendered } else { NO_RENDERING }.into()
}

/// The caption of the selected asset's animation preview, the first of a
/// clip, an IK solve, a montage, a motion database and a retarget map.
fn preview_context(snapshot: &EditorPanelSnapshot) -> Option<AssetPreviewContext> {
    let renders_3d = snapshot.presentation.renders_3d;
    let selected =
        |asset_id: &acacia_core::AssetId| asset_id.to_string() == snapshot.selected_asset_id;
    if let Some(preview) = clip_preview::selected_clip_preview(snapshot) {
        return Some((
            "Animation clip preview".into(),
            match &preview.frame.pose {
                Ok(_) => format!(
                    "{:.3} / {:.3} s. Bones: blue. Selected: yellow. Root motion: orange.",
                    preview.frame.time, preview.facts.duration
                ),
                Err(error) => error.clone(),
            },
            hint(SCRUB_HINT, renders_3d),
            renders_3d && preview.frame.pose.is_ok(),
        ));
    }
    #[cfg(feature = "graph")]
    if let Some(view) = snapshot
        .extensions
        .get::<IkPanelView>()
        .filter(|view| selected(&view.asset_id))
    {
        return Some((
            "Inverse kinematics preview".into(),
            view.title.clone(),
            hint(
                "Drag a target to move it. Drag elsewhere to orbit.",
                renders_3d,
            ),
            renders_3d && view.pose.is_some(),
        ));
    }
    if let Some(view) = snapshot
        .extensions
        .get::<MontageEditorSnapshot>()
        .filter(|view| selected(&view.asset_id))
    {
        let (detail, enabled) = match &view.preview {
            Ok(preview) => (montage::preview_status(preview), preview.pose.is_ok()),
            Err(error) => (error.clone(), false),
        };
        return Some((
            "Montage preview".into(),
            detail,
            hint(SCRUB_HINT, renders_3d),
            renders_3d && enabled,
        ));
    }
    if let Some(view) = snapshot
        .extensions
        .get::<MotionDatabaseEditorSnapshot>()
        .filter(|view| selected(&view.asset_id))
    {
        let (detail, enabled) = match &view.preview {
            Ok(preview) => (
                motion_database::preview_status(preview),
                preview.pose.is_ok(),
            ),
            Err(error) => (error.clone(), false),
        };
        return Some((
            "Motion database preview".into(),
            detail,
            hint(SCRUB_HINT, renders_3d),
            renders_3d && enabled,
        ));
    }
    let view = snapshot
        .extensions
        .get::<RetargetEditorSnapshot>()
        .filter(|view| selected(&view.asset_id))?;
    if let Some(preview) = &view.preview {
        return Some((
            "Retarget motion preview".into(),
            match &preview.pose {
                Ok(_) => format!(
                    "{:.3} / {:.3} s. Source: blue. Target: orange.",
                    preview.time, preview.duration
                ),
                Err(error) => error.clone(),
            },
            hint(SCRUB_HINT, renders_3d),
            renders_3d && preview.pose.is_ok(),
        ));
    }
    (view.source_skeleton.is_some() && view.target_skeleton.is_some()).then(|| {
        (
            "Retarget rest-pose comparison".into(),
            "Source: blue. Target: orange. Both show their imported rest pose.".into(),
            hint(
                "Drag to orbit. Choose a source clip in Animation to preview mapped motion.",
                renders_3d,
            ),
            renders_3d,
        )
    })
}

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(ANIMATION_PREVIEWS);
    registry.add(SKELETON_STRUCTURE);
}
