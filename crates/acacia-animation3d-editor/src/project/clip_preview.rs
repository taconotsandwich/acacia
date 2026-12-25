use std::collections::BTreeMap;

use acacia_asset::{ImportTarget, ProjectImportStore};
use acacia_core::AssetId;
use acacia_curve::Curve;

use super::animation::push_event_lanes;
use super::draft::report_undecodable;
use crate::clip_preview::ClipPreviewPlayer;
use acacia_editor::state::{AnimationKeyView, AnimationLaneView, AnimationPanelView, AssetEntry, EditorState};

/// Keys drawn across all lanes. An imported rig easily has tens of thousands,
/// more than a read-only ruler can show or anyone could pick from.
const DRAWN_KEYS: usize = 512;

pub(crate) fn read_clip_preview(
    state: &EditorState,
    target: &ImportTarget,
    clip_id: AssetId,
    skeleton_choice: Option<AssetId>,
) -> Result<ClipPreviewPlayer, String> {
    let store = ProjectImportStore::open(state.project_path()).map_err(|error| error.to_string())?;
    ClipPreviewPlayer::load(
        clip_id,
        skeleton_choice,
        &mut |id, type_name| {
            let output = store
                .manifest(target)
                .and_then(|manifest| manifest.output(id))
                .ok_or_else(|| {
                    std::io::Error::new(
                        std::io::ErrorKind::NotFound,
                        format!(
                            "Asset {id} has no imported output for {}. Reimport it for the editor target.",
                            target.cache_key()
                        ),
                    )
                })?;
            if output.type_name != type_name {
                return Err(Box::new(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    format!(
                        "Expected {type_name}, found {} in the imported output of {id}.",
                        output.type_name
                    ),
                )));
            }
            store.read_output(target, id)?.ok_or_else(|| {
                Box::new(std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    format!("The imported output of {id} is unavailable. Reimport it."),
                )) as Box<dyn std::error::Error + Send + Sync>
            })
        },
        &mut |id, message| {
            report_undecodable(state, &store, target, id, message);
        },
    )
    .map_err(|error| error.to_string())
}

type CurveKeys = Vec<(f32, String)>;

const BONE_LANE: &str = "bone-";

/// The Animation panel's read-only view of a clip that has no source table to
/// read, such as one imported from a model.
pub(crate) fn imported_clip_view(asset: &AssetEntry, player: &ClipPreviewPlayer) -> AnimationPanelView {
    let clip = player.clip();
    let mut bones: BTreeMap<u16, [CurveKeys; 3]> = BTreeMap::new();
    let mut morphs: BTreeMap<String, CurveKeys> = BTreeMap::new();
    for tracks in player.tracks() {
        for track in &tracks.bones {
            let curves = bones.entry(track.bone_index).or_default();
            append_keys(&track.translations, &mut curves[0], |value| {
                format_values(&value.to_array())
            });
            append_keys(&track.rotations, &mut curves[1], |value| {
                format_values(&value.to_array())
            });
            append_keys(&track.scales, &mut curves[2], |value| format_values(&value.to_array()));
        }
        for track in &tracks.morphs {
            let keys = morphs.entry(track.target_name.clone()).or_default();
            append_keys(&track.weights, keys, |value| format!("{value:.3}"));
        }
    }
    // The lanes a bone's selection leaves in place come first: a rig has more
    // bones than the panel has room for.
    let mut lanes = Vec::new();
    push_event_lanes(
        &mut lanes,
        acacia_animation3d::engine::clip_tags(clip)
            .iter()
            .map(|tag| {
                (
                    tag.name.clone(),
                    acacia_animation_core::engine::animation_tag_start_time(tag),
                    acacia_animation_core::engine::animation_tag_end_time(tag),
                )
            })
            .collect(),
        acacia_animation3d::engine::clip_sync_markers(clip)
            .iter()
            .map(|marker| (marker.name.clone(), marker.time))
            .collect(),
    );
    if let Some(root) = acacia_animation3d::engine::clip_root_motion(clip) {
        let mut translations = CurveKeys::new();
        append_keys(&root.translations, &mut translations, |value| {
            format_values(&value.to_array())
        });
        let mut rotations = CurveKeys::new();
        append_keys(&root.rotations, &mut rotations, |value| {
            format_values(&value.to_array())
        });
        for (field, name, kind, keys) in [
            ("translations", "Translation", "Vec3Curve", translations),
            ("rotations", "Rotation", "QuatCurve", rotations),
        ] {
            let id = format!("root-motion-{field}");
            push_lane(&mut lanes, id, "Root Motion", name, kind, keys);
        }
    }
    for (name, keys) in morphs {
        let id = format!("morph-{name}-weights");
        push_lane(&mut lanes, id, "Morph Targets", &name, "FloatCurve", keys);
    }
    for (bone, [translations, rotations, scales]) in bones {
        let group = player
            .skeleton()
            .and_then(|skeleton| acacia_animation3d::engine::skeleton_bone_names(skeleton).get(usize::from(bone)))
            .map_or_else(|| format!("Bone {bone}"), |name| format!("Bone {bone}: {name}"));
        for (field, name, kind, keys) in [
            ("translations", "Translation", "Vec3Curve", translations),
            ("rotations", "Rotation", "QuatCurve", rotations),
            ("scales", "Scale", "Vec3Curve", scales),
        ] {
            let id = format!("{BONE_LANE}{bone}-{field}");
            push_lane(&mut lanes, id, &group, name, kind, keys);
        }
    }
    AnimationPanelView {
        asset_id: asset.id.clone(),
        asset_name: asset.name.clone(),
        context_label: "Imported Animation Clip3D".to_string(),
        status_label: String::new(),
        clip_kind: asset.kind.clone(),
        editable: false,
        duration: clip.duration(),
        frame_duration: 0.0,
        sample_rate: clip.sample_rate(),
        repeat_count: String::new(),
        loop_mode: format!("{:?}", acacia_animation3d::engine::clip_loop_mode(clip)).to_lowercase(),
        direction: String::new(),
        problems: Vec::new(),
        lanes,
    }
}

/// What the panel draws of an imported clip. Selecting a bone puts its curves
/// in the place of every other bone's, and drawing stops at [`DRAWN_KEYS`].
pub(crate) fn focused_clip_view(view: &AnimationPanelView, bone: Option<usize>) -> AnimationPanelView {
    let total: usize = view.lanes.iter().map(|lane| lane.keys.len()).sum();
    let focus = bone.map(|bone| format!("{BONE_LANE}{bone}-"));
    let mut drawn = 0;
    let lanes = view
        .lanes
        .iter()
        .filter(|lane| !lane.id.starts_with(BONE_LANE) || focus.as_ref().is_none_or(|focus| lane.id.starts_with(focus)))
        .map(|lane| {
            let count = lane.keys.len();
            let fits = drawn + count <= DRAWN_KEYS;
            if fits {
                drawn += count;
            }
            AnimationLaneView {
                index: lane.index,
                id: lane.id.clone(),
                group: lane.group.clone(),
                name: lane.name.clone(),
                value_kind: lane.value_kind.clone(),
                interpolation: lane.interpolation.clone(),
                summary: if fits {
                    lane.summary.clone()
                } else {
                    format!("{count} keys, not drawn")
                },
                keys: if fits { lane.keys.clone() } else { Vec::new() },
            }
        })
        .collect();
    let drawn_note = if drawn < total {
        format!(" ({drawn} drawn)")
    } else {
        String::new()
    };
    AnimationPanelView {
        asset_id: view.asset_id.clone(),
        asset_name: view.asset_name.clone(),
        context_label: view.context_label.clone(),
        status_label: format!("Read-only imported clip · {total} keys{drawn_note}"),
        clip_kind: view.clip_kind.clone(),
        editable: view.editable,
        duration: view.duration,
        frame_duration: view.frame_duration,
        sample_rate: view.sample_rate,
        repeat_count: view.repeat_count.clone(),
        loop_mode: view.loop_mode.clone(),
        direction: view.direction.clone(),
        problems: view.problems.clone(),
        lanes,
    }
}

fn push_lane(lanes: &mut Vec<AnimationLaneView>, id: String, group: &str, name: &str, kind: &str, keys: CurveKeys) {
    if keys.is_empty() {
        return;
    }
    let index = lanes.len();
    lanes.push(AnimationLaneView {
        index,
        group: group.to_string(),
        name: name.to_string(),
        value_kind: kind.to_string(),
        summary: format!("{} keys", keys.len()),
        interpolation: String::new(),
        keys: key_views(&id, index, &keys),
        id,
    });
}

fn key_views(id: &str, lane_index: usize, keys: &CurveKeys) -> Vec<AnimationKeyView> {
    keys.iter()
        .enumerate()
        .map(|(index, (time, value))| AnimationKeyView {
            index,
            lane_index,
            label: format!("Key {index}"),
            value: value.clone(),
            source: format!("{id}[{index}]"),
            time: *time,
            duration: keys.get(index + 1).map_or(0.0, |(next, _)| (next - time).max(0.0)),
            problem: String::new(),
            sprite_asset: String::new(),
        })
        .collect()
}

/// Add a curve's keys after those already read. Neighbouring segments share
/// their boundary key.
fn append_keys<T: Clone>(curve: &Curve<T>, keys: &mut CurveKeys, format: impl Fn(T) -> String) {
    for key in curve.keyframes() {
        if keys.last().is_none_or(|(time, _)| *time < key.time) {
            keys.push((key.time, format(key.value)));
        }
    }
}

fn format_values(values: &[f32]) -> String {
    let values: Vec<_> = values.iter().map(|value| format!("{value:.3}")).collect();
    format!("[{}]", values.join(", "))
}
