//! The animation package's viewport previews: the pose each open animation
//! editor shows, as markers on an empty world. A subject names what the
//! viewport frames, so edits and scrubbing under one keep the orbit; the
//! content names everything the markers are drawn from.

use acacia_core::AssetId;
use acacia_editor::package::{PackageViewportPreview, PreviewMarkers, ViewportPreviewProvider};
use acacia_editor::presentation::preview::AssetPreviewSelection;
use acacia_editor::state::EditorPanelSnapshot;

#[cfg(feature = "graph")]
use crate::ik_authoring::IkPanelView;
use crate::montage_authoring::MontageEditorSnapshot;
use crate::motion_database_authoring::MotionDatabaseEditorSnapshot;
use crate::pose_preview::{PoseGraphPreviewView, PoseMaskView};
use crate::retarget_authoring::RetargetEditorSnapshot;

use super::{clip_preview, markers};

const ANIMATION_VIEWPORT: ViewportPreviewProvider = ViewportPreviewProvider {
    package: "acacia-animation3d",
    preview,
};

/// What a preview frames, then what its markers are drawn from.
type Key = (String, String);

fn shown<'a>(
    world: &'static str,
    (subject, content): Key,
    markers: impl FnOnce() -> Option<PreviewMarkers> + 'a,
) -> Option<PackageViewportPreview<'a>> {
    Some(PackageViewportPreview::Markers {
        world,
        subject,
        content,
        markers: Box::new(markers),
    })
}

/// Edits and solves keep the orbit; another graph or skeleton frames its
/// potentially different model-space bounds.
#[cfg(feature = "graph")]
fn ik_key(
    asset_id: AssetId,
    skeleton: Option<AssetId>,
    node: Option<String>,
    revision: u64,
    preview_revision: u64,
) -> Key {
    (
        format!("ik:{asset_id}:{skeleton:?}"),
        format!("{node:?}:{revision}:{preview_revision}"),
    )
}

/// Draft edits and scrubbing keep the orbit until another asset shows.
fn draft_key(kind: &str, asset_id: AssetId, draft_revision: u64, preview_revision: u64) -> Key {
    (
        format!("{kind}:{asset_id}"),
        format!("{draft_revision}:{preview_revision}"),
    )
}

/// Pose edits and scrubbing keep the orbit; another rig or clip frames its
/// potentially different model-space bounds.
fn retarget_key(
    asset_id: AssetId,
    clip_id: Option<AssetId>,
    source_skeleton: AssetId,
    target_skeleton: AssetId,
    draft_revision: u64,
    preview_revision: u64,
) -> Key {
    (
        format!("retarget:{asset_id}:{clip_id:?}:{source_skeleton}:{target_skeleton}"),
        format!("{draft_revision}:{preview_revision}"),
    )
}

/// A clip's pose moves inside fixed bounds, so only another clip or skeleton
/// frames again.
fn clip_key(
    asset_id: &str,
    skeleton_id: Option<AssetId>,
    revision: u64,
    selected: Option<usize>,
) -> Key {
    (
        format!("clip:{asset_id}:{skeleton_id:?}"),
        format!("{revision}:{selected:?}"),
    )
}

/// The first of an IK solve, a motion database, a pose mask, a montage, a
/// pose graph, a retarget map, a clip and a skeleton the selection opens.
fn preview<'a>(
    selection: &'a AssetPreviewSelection,
    snapshot: &'a EditorPanelSnapshot,
) -> Option<PackageViewportPreview<'a>> {
    let selected = |asset_id: &AssetId| asset_id.to_string() == snapshot.selected_asset_id;
    let views = &snapshot.extensions;
    #[cfg(feature = "graph")]
    if let Some(view) = views
        .get::<IkPanelView>()
        .filter(|view| selected(&view.asset_id))
    {
        return shown(
            "ik",
            ik_key(
                view.asset_id,
                view.skeleton,
                view.node.map(|node| node.to_string()),
                view.revision,
                view.preview_revision,
            ),
            move || view.pose.as_ref().map(markers::ik),
        );
    }
    if let Some(view) = views
        .get::<MotionDatabaseEditorSnapshot>()
        .filter(|view| selected(&view.asset_id))
    {
        let preview = view.preview.as_ref().ok();
        return shown(
            "motion-database",
            draft_key(
                "motion-database",
                view.asset_id,
                view.revision,
                preview.map_or(0, |preview| preview.revision),
            ),
            move || {
                preview
                    .and_then(|preview| preview.pose.as_ref().ok())
                    .map(markers::retarget)
            },
        );
    }
    if let Some(view) = views
        .get::<PoseMaskView>()
        .filter(|view| selected(&view.asset_id))
    {
        let running = views
            .get::<PoseGraphPreviewView>()
            .filter(|preview| preview.asset_id == view.asset_id)
            .and_then(|preview| Some((preview.frame.as_ref()?, preview.revision)));
        let pose = running
            .map(|(pose, _)| pose)
            .or(view.rest.as_ref())
            .filter(|pose| pose.parents.len() == view.bones.len());
        if let Some(pose) = pose {
            let weights: Vec<f64> = view.bones.iter().map(|bone| bone.weight).collect();
            let selected = view
                .bones
                .iter()
                .find(|bone| bone.selected)
                .map(|bone| bone.index);
            let weight_bits: Vec<u64> = weights.iter().map(|weight| weight.to_bits()).collect();
            // An edit under a pose preview keeps the orbit; opening one frames it.
            return shown(
                "pose-mask",
                (
                    format!("pose:{}", view.asset_id),
                    format!(
                        "{}:{weight_bits:?}:{selected:?}:{:?}",
                        view.node,
                        running.map(|(_, revision)| revision)
                    ),
                ),
                move || Some(markers::bone_weights(pose, &weights, selected)),
            );
        }
    }
    if let Some(view) = views
        .get::<MontageEditorSnapshot>()
        .filter(|view| selected(&view.asset_id))
    {
        let preview = view.preview.as_ref().ok();
        return shown(
            "montage",
            draft_key(
                "montage",
                view.asset_id,
                view.revision,
                preview.map_or(0, |preview| preview.revision),
            ),
            move || {
                preview
                    .and_then(|preview| preview.pose.as_ref().ok())
                    .map(markers::retarget)
            },
        );
    }
    if let Some(view) = views
        .get::<PoseGraphPreviewView>()
        .filter(|view| selected(&view.asset_id))
        && let Some(pose) = &view.frame
    {
        // A pose moving under a pose preview keeps the orbit; opening one frames it.
        return shown(
            "pose-graph",
            (format!("pose:{}", view.asset_id), view.revision.to_string()),
            move || Some(markers::pose_frame(pose)),
        );
    }
    if let Some(view) = views
        .get::<RetargetEditorSnapshot>()
        .filter(|view| selected(&view.asset_id))
    {
        let rest = view
            .preview
            .is_none()
            .then(|| view.rest_pose_preview())
            .flatten();
        if view.preview.is_some() || rest.is_some() {
            return shown(
                "retarget",
                retarget_key(
                    view.asset_id,
                    view.preview.as_ref().map(|preview| preview.clip_id),
                    view.descriptor.source_skeleton,
                    view.descriptor.target_skeleton,
                    view.revision,
                    view.preview.as_ref().map_or(0, |preview| preview.revision),
                ),
                move || {
                    view.preview
                        .as_ref()
                        .and_then(|preview| preview.pose.as_ref().ok())
                        .or(rest.as_ref())
                        .map(markers::retarget)
                },
            );
        }
    }
    if let Some(preview) = clip_preview::selected_clip_preview(snapshot) {
        let Ok(pose) = &preview.frame.pose else {
            return Some(PackageViewportPreview::Empty("clip-error"));
        };
        let selected = clip_preview::selected_clip_bone(snapshot, preview);
        return shown(
            "clip",
            clip_key(
                &preview.asset_id,
                preview.facts.skeleton_id,
                preview.revision,
                selected,
            ),
            move || Some(markers::clip(preview, pose, selected)),
        );
    }
    let view = snapshot.skeleton_inspection.as_ref()?;
    let Ok(pose) = &view.data else {
        return Some(PackageViewportPreview::Empty("skeleton-error"));
    };
    let selected = selection
        .element_id
        .as_str()
        .strip_prefix("bone:")
        .and_then(|index| index.parse::<usize>().ok())
        .filter(|index| selection.asset_id == view.asset_id && *index < pose.bones.len());
    let mode = snapshot.presentation.skeleton_preview_mode;
    // Another bone or mode keeps the orbit; another skeleton frames it.
    shown(
        "skeleton",
        (
            format!("skeleton:{}:{}", view.asset_id, view.object_sha256),
            format!("{selected:?}:{mode:?}"),
        ),
        move || Some(markers::skeleton(pose, mode, selected)),
    )
}

#[cfg(test)]
#[path = "../tests/presentation/viewport.rs"]
mod tests;

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(ANIMATION_VIEWPORT);
}
