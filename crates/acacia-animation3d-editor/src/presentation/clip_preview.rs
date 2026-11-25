use acacia_animation3d::{AnimationClip3D, BoneTransform};
use acacia_core::{Asset, AssetId};

use super::skeleton::selected_bone;
use crate::clip_preview::{ClipBoneOutput, ClipPreviewSnapshot};
use acacia_editor::presentation::assets::selected_asset;
use acacia_editor::state::EditorPanelSnapshot;

/// The clip preview, when it shows the selected asset.
pub fn selected_clip_preview(snapshot: &EditorPanelSnapshot) -> Option<&ClipPreviewSnapshot> {
    let preview = snapshot.extensions.get::<ClipPreviewSnapshot>()?;
    (preview.asset_id == snapshot.selected_asset_id).then_some(preview)
}

/// Whether [`sync_clip_preview`](crate::session::ClipPreviewing::sync_clip_preview)
/// would change anything, decided from a published snapshot.
pub fn clip_preview_stale(snapshot: &EditorPanelSnapshot) -> bool {
    let playing = snapshot.play_session_state.is_active();
    match snapshot.extensions.get::<ClipPreviewSnapshot>() {
        Some(preview) => playing || preview.asset_id != snapshot.selected_asset_id,
        None => {
            !playing
                && selected_asset(snapshot).is_some_and(|asset| {
                    asset.kind == AnimationClip3D::TYPE_NAME && asset.id.parse::<AssetId>().is_ok()
                })
        }
    }
}

pub fn selected_clip_bone(
    snapshot: &EditorPanelSnapshot,
    preview: &ClipPreviewSnapshot,
) -> Option<usize> {
    let selection = &snapshot.presentation.structure_selection;
    if selection.asset_id != preview.asset_id {
        return None;
    }
    selected_bone(&selection.element_id, preview.facts.skeleton.as_ref().ok()?)
}

/// The name the preview's skeleton goes by, for its button.
pub fn clip_skeleton_label(
    snapshot: &EditorPanelSnapshot,
    preview: &ClipPreviewSnapshot,
) -> String {
    let Some(id) = preview.facts.skeleton_id else {
        return "None".to_string();
    };
    let id = id.to_string();
    let asset = snapshot.assets.iter().find(|asset| asset.id == id);
    asset.map_or(id, |asset| asset.name.clone())
}

#[derive(Clone, Debug, PartialEq)]
pub struct ClipOutputRow {
    pub id: String,
    pub label: String,
    pub value: String,
}

/// Everything the selected clip's frame hands to what consumes a pose, as rows
/// with stable ids. The rows change as it plays; none of this acts on anything.
pub fn clip_output_rows(snapshot: &EditorPanelSnapshot) -> Vec<ClipOutputRow> {
    let Some(preview) = selected_clip_preview(snapshot) else {
        return Vec::new();
    };
    let (facts, frame) = (&preview.facts, &preview.frame);
    let mut rows = Rows::default();
    if let Err(error) = &frame.pose {
        rows.push("pose-error", "Pose", error.clone());
    }
    for (index, diagnostic) in facts.diagnostics.iter().enumerate() {
        rows.push(
            format!("diagnostic-{index}"),
            "Compatibility",
            diagnostic.clone(),
        );
    }
    for (index, notice) in preview.notices.iter().enumerate() {
        rows.push(format!("notice-{index}"), "Reimport", notice.clone());
    }
    rows.push(
        "clip",
        "Clip",
        format!(
            "{:.3} s at {:.0} Hz, {}",
            facts.duration, facts.sample_rate, facts.loop_label
        ),
    );
    rows.push("storage", "Storage", facts.storage.clone());
    rows.push(
        "tracks",
        "Tracks",
        format!("{} bone, {} morph", facts.bone_tracks, facts.morph_tracks),
    );
    let bone = selected_clip_bone(snapshot, preview).and_then(|index| {
        let pose = frame.pose.as_ref().ok()?;
        let name = facts.skeleton.as_ref().ok()?.bones[index].path.join(" / ");
        Some((name, pose.bones.get(index)?))
    });
    match bone {
        Some((name, bone)) => push_bone(&mut rows, &name, bone),
        None => rows.push(
            "bone",
            "Bone",
            "Select a bone in Asset Structure.".to_string(),
        ),
    }
    for (name, weight) in &frame.morphs {
        rows.push(
            format!("morph-{name}"),
            format!("Morph {name}"),
            format!("{weight:.3}"),
        );
    }
    if let Some(root) = &frame.root_motion {
        rows.push(
            "root-motion",
            "Root motion",
            format!(
                "moved {}, turned {} from the clip's start",
                format_values(&root.translation),
                format_values(&root.rotation)
            ),
        );
    }
    for (index, tag) in facts.tags.iter().enumerate() {
        let active = (tag.start_time..=tag.end_time).contains(&frame.time);
        let payload = if tag.payload_keys.is_empty() {
            String::new()
        } else {
            format!(", payload {}", tag.payload_keys.join(", "))
        };
        rows.push(
            format!("tag-{index}"),
            format!("Tag {}", tag.name),
            format!(
                "{:.3} to {:.3} s, {}{payload}",
                tag.start_time,
                tag.end_time,
                if active {
                    "active here"
                } else {
                    "not active here"
                },
            ),
        );
    }
    for (index, (name, time)) in facts.markers.iter().enumerate() {
        rows.push(
            format!("marker-{index}"),
            format!("Sync marker {name}"),
            format!("{time:.3} s"),
        );
    }
    rows.0
}

fn push_bone(rows: &mut Rows, name: &str, bone: &ClipBoneOutput) {
    rows.push("bone", "Bone", name.to_string());
    rows.push("bone-local", "Local pose", format_transform(&bone.local));
    rows.push("bone-socket", "Socket frame", format_values(&bone.model));
    rows.push(
        "bone-skinning",
        "Skinning matrix",
        format_values(&bone.skinning),
    );
    rows.push(
        "bone-physics",
        "Physics frame",
        match &bone.rigid {
            Ok(rigid) => format_transform(rigid),
            Err(error) => error.clone(),
        },
    );
}

#[derive(Default)]
struct Rows(Vec<ClipOutputRow>);

impl Rows {
    fn push(&mut self, id: impl Into<String>, label: impl Into<String>, value: String) {
        self.0.push(ClipOutputRow {
            id: id.into(),
            label: label.into(),
            value,
        });
    }
}

fn format_transform(transform: &BoneTransform) -> String {
    format!(
        "at {}, turned {}, scaled {}",
        format_values(&transform.translation.to_array()),
        format_values(&transform.rotation.to_array()),
        format_values(&transform.scale.to_array())
    )
}

fn format_values(values: &[f32]) -> String {
    let values: Vec<_> = values.iter().map(|value| format!("{value:.3}")).collect();
    format!("[{}]", values.join(", "))
}
