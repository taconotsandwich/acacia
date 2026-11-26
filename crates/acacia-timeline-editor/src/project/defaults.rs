use std::collections::HashMap;

use acacia_editor::project::EditorProjectError;
use acacia_editor::state::{EditorState, Node, NodeDimension};
use acacia_node::TransformData2D;

use super::document::timeline_array_of_tables;
use super::fields::TimelineSceneNodes;
use super::schema::TrackTarget;

/// How far a default-authored `TransformPosition` clip lifts its node along +Y
/// over the clip duration. A track/clip added through the editor's `+ Track` /
/// `+ Clip` buttons is otherwise value-less; a visible default ramp makes the
/// new clip immediately previewable when the playhead scrubs across it.
const TIMELINE_DEFAULT_POSITION_RISE: f32 = 2.0;

/// Uniform scale a default-authored `TransformScale` clip grows to over its
/// duration from the node's authored scale.
const TIMELINE_DEFAULT_SCALE_FACTOR: f32 = 1.5;

/// A quarter turn about +Y (x, y, z, w), the end pose of a default-authored
/// `TransformRotation` clip. `sin(45deg) = cos(45deg) = 1/sqrt(2)`.
const TIMELINE_DEFAULT_ROTATION_END: [f32; 4] = [
    0.0,
    std::f32::consts::FRAC_1_SQRT_2,
    0.0,
    std::f32::consts::FRAC_1_SQRT_2,
];

pub(super) struct TimelineSceneTransform {
    position: [f32; 3],
    rotation: [f32; 4],
    scale: [f32; 3],
}

#[derive(Default)]
pub(super) struct TimelineSceneTransforms {
    d3: HashMap<String, TimelineSceneTransform>,
    d2: HashMap<String, TransformData2D>,
}

fn fits(node: &Node, target: TrackTarget) -> bool {
    match target {
        TrackTarget::Nodes2D => node.dimension == NodeDimension::D2,
        TrackTarget::Nodes3D => node.dimension == NodeDimension::D3,
        TrackTarget::AnyNode => true,
    }
}

/// Resolve the scene node a freshly added track should drive. Prefers the
/// currently selected node when the track can drive it, falling back to the
/// first one it can. Returns `None` for a scene with no such node, in which case
/// the caller writes a placeholder slot id.
pub(super) fn timeline_default_binding_target(
    state: &EditorState,
    target: TrackTarget,
) -> Option<String> {
    let snapshot = state.snapshot();
    if !snapshot.selected_node_id.is_empty()
        && let Some(node) = snapshot
            .nodes
            .iter()
            .find(|node| node.id == snapshot.selected_node_id)
        && fits(node, target)
    {
        return Some(node.name.clone());
    }
    snapshot
        .nodes
        .iter()
        .find(|node| fits(node, target))
        .map(|node| node.name.clone())
}

/// The scene's node names, for the panel's binding choices.
pub(super) fn timeline_scene_nodes(state: &EditorState) -> TimelineSceneNodes {
    let mut nodes = TimelineSceneNodes::default();
    for node in &state.snapshot().nodes {
        nodes.all.push(node.name.clone());
        match node.dimension {
            NodeDimension::D2 => nodes.d2.push(node.name.clone()),
            NodeDimension::D3 => nodes.d3.push(node.name.clone()),
            NodeDimension::General => {}
        }
    }
    nodes
}

/// Authored 3D transforms keyed by node name, so a default clip ramp can start
/// from the bound node's rest pose. The first node wins on a duplicate name, the
/// same unique-name assumption the play-mode transform overlay relies on.
pub(super) fn timeline_scene_transforms(state: &EditorState) -> TimelineSceneTransforms {
    let mut transforms = TimelineSceneTransforms::default();
    for node in &state.snapshot().nodes {
        if node.dimension == NodeDimension::D3 {
            transforms
                .d3
                .entry(node.name.clone())
                .or_insert(TimelineSceneTransform {
                    position: node.position,
                    rotation: node.rotation,
                    scale: node.scale,
                });
        } else if let Some(transform) = &node.transform_2d {
            transforms
                .d2
                .entry(node.name.clone())
                .or_insert_with(|| transform.clone());
        }
    }
    transforms
}

/// Ensure a `[[bindings]]` slot named `slot_id` exists, creating it if absent:
/// of `kind`, or `Entity` when any kind will do. A slot of another kind refuses
/// the edit. Tracks reference a binding slot by id; the editor encodes the target
/// scene node's name as the slot id so the strict C# `TimelineTomlLoader` still
/// loads the file, and the preview sampler resolves the slot id straight to a
/// scene node by name.
pub(super) fn timeline_ensure_slot(
    document: &mut toml_edit::DocumentMut,
    slot_id: &str,
    kind: Option<&str>,
) -> Result<(), EditorProjectError> {
    let bindings = timeline_array_of_tables(document.as_table_mut(), "bindings")?;
    let existing = bindings
        .iter()
        .find(|slot| slot.get("id").and_then(toml_edit::Item::as_str) == Some(slot_id));
    if let Some(slot) = existing {
        let held = slot
            .get("kind")
            .and_then(toml_edit::Item::as_str)
            .unwrap_or("Entity");
        return match kind {
            Some(kind) if kind != held => Err(EditorProjectError::InvalidTimelineEdit(format!(
                "binding '{slot_id}' is a {held} slot, not a {kind} slot"
            ))),
            _ => Ok(()),
        };
    }
    let mut slot = toml_edit::Table::new();
    slot["id"] = toml_edit::value(slot_id);
    slot["kind"] = toml_edit::value(kind.unwrap_or("Entity"));
    slot["required"] = toml_edit::value(true);
    bindings.push(slot);
    Ok(())
}

/// The keys of a clip that name a binding slot.
const CLIP_SLOT_KEYS: [&str; 4] = ["binding", "camera", "from_camera", "to_camera"];

/// The slots a clip names.
pub(super) fn timeline_slot_keys(clip: &toml_edit::Table) -> Vec<String> {
    CLIP_SLOT_KEYS
        .iter()
        .filter_map(|key| clip.get(key).and_then(toml_edit::Item::as_str))
        .map(str::to_string)
        .collect()
}

fn slot_referenced(document: &toml_edit::DocumentMut, slot_id: &str) -> bool {
    let names = |table: &toml_edit::Table, key: &str| {
        table.get(key).and_then(toml_edit::Item::as_str) == Some(slot_id)
    };
    let tables = |key: &str| {
        document
            .get(key)
            .and_then(toml_edit::Item::as_array_of_tables)
    };
    let in_tracks = tables("tracks").is_some_and(|tracks| {
        tracks.iter().any(|track| {
            names(track, "binding")
                || track
                    .get("clips")
                    .and_then(toml_edit::Item::as_array_of_tables)
                    .is_some_and(|clips| {
                        clips
                            .iter()
                            .any(|clip| timeline_slot_keys(clip).iter().any(|key| key == slot_id))
                    })
        })
    });
    in_tracks
        || tables("markers")
            .is_some_and(|markers| markers.iter().any(|marker| names(marker, "binding")))
}

/// Remove the slot an edit stopped naming, unless something else still names it.
/// Only that slot: one written by hand and used by nothing yet stays.
pub(super) fn timeline_release_slot(
    document: &mut toml_edit::DocumentMut,
    slot_id: &str,
) -> Result<(), EditorProjectError> {
    if slot_referenced(document, slot_id) {
        return Ok(());
    }
    let bindings = timeline_array_of_tables(document.as_table_mut(), "bindings")?;
    let index = bindings
        .iter()
        .position(|slot| slot.get("id").and_then(toml_edit::Item::as_str) == Some(slot_id));
    if let Some(index) = index {
        bindings.remove(index);
    }
    Ok(())
}

/// Build one `{ time = .., value = [..] }` inline keyframe table. `value` is a
/// 3- or 4-element vector.
fn timeline_keyframe_inline(time: f64, value: &[f32]) -> toml_edit::Value {
    let mut keyframe = toml_edit::InlineTable::new();
    keyframe.insert("time", time.into());
    let mut components = toml_edit::Array::new();
    for &component in value {
        components.push(f64::from(component));
    }
    keyframe.insert("value", toml_edit::Value::Array(components));
    toml_edit::Value::InlineTable(keyframe)
}

/// A two-keyframe ramp `[{time=t0,value=v0}, {time=t1,value=v1}]` as an inline
/// array, the curve payload a `TransformPosition`/`Scale`/`Rotation` clip needs.
fn timeline_ramp_keyframes(t0: f64, v0: &[f32], t1: f64, v1: &[f32]) -> toml_edit::Item {
    let mut keyframes = toml_edit::Array::new();
    keyframes.push(timeline_keyframe_inline(t0, v0));
    keyframes.push(timeline_keyframe_inline(t1, v1));
    toml_edit::Item::Value(toml_edit::Value::Array(keyframes))
}

/// A two-keyframe ramp of a single number.
fn timeline_scalar_ramp(t0: f64, v0: f64, t1: f64, v1: f64) -> toml_edit::Item {
    let mut keyframes = toml_edit::Array::new();
    for (time, value) in [(t0, v0), (t1, v1)] {
        let mut keyframe = toml_edit::InlineTable::new();
        keyframe.insert("time", time.into());
        keyframe.insert("value", value.into());
        keyframes.push(toml_edit::Value::InlineTable(keyframe));
    }
    toml_edit::Item::Value(toml_edit::Value::Array(keyframes))
}

/// Write what a freshly added clip of `track_type` needs to load: a curve clip
/// gets a visible ramp so it has sampleable values from the moment it is created,
/// and every other clip valid defaults. Returns the binding slots the clip names,
/// as `(id, kind)`, for the caller to ensure.
pub(super) fn timeline_apply_default_payload(
    clip: &mut toml_edit::Table,
    track_type: &str,
    binding: Option<&str>,
    transforms: &TimelineSceneTransforms,
    duration: f64,
) -> Vec<(String, &'static str)> {
    let base = binding.and_then(|node| transforms.d3.get(node));
    let base_2d = binding.and_then(|node| transforms.d2.get(node));
    let target = binding.unwrap_or("target").to_string();
    let mut slots = Vec::new();
    match track_type {
        "TransformPosition" => {
            let start = base.map_or([0.0, 0.0, 0.0], |transform| transform.position);
            let end = [
                start[0],
                start[1] + TIMELINE_DEFAULT_POSITION_RISE,
                start[2],
            ];
            clip["interpolation"] = toml_edit::value("Linear");
            clip["keyframes"] = timeline_ramp_keyframes(0.0, &start, duration, &end);
        }
        "TransformScale" => {
            let start = base.map_or([1.0, 1.0, 1.0], |transform| transform.scale);
            let end = [
                start[0] * TIMELINE_DEFAULT_SCALE_FACTOR,
                start[1] * TIMELINE_DEFAULT_SCALE_FACTOR,
                start[2] * TIMELINE_DEFAULT_SCALE_FACTOR,
            ];
            clip["interpolation"] = toml_edit::value("Linear");
            clip["keyframes"] = timeline_ramp_keyframes(0.0, &start, duration, &end);
        }
        "TransformRotation" => {
            let start = base.map_or([0.0, 0.0, 0.0, 1.0], |transform| transform.rotation);
            clip["interpolation"] = toml_edit::value("Linear");
            clip["keyframes"] =
                timeline_ramp_keyframes(0.0, &start, duration, &TIMELINE_DEFAULT_ROTATION_END);
        }
        "Transform2DPosition" => {
            let start = base_2d.map_or([0.0, 0.0], |transform| transform.position);
            let end = [start[0], start[1] + TIMELINE_DEFAULT_POSITION_RISE];
            clip["interpolation"] = toml_edit::value("Linear");
            clip["keyframes"] = timeline_ramp_keyframes(0.0, &start, duration, &end);
        }
        "Transform2DScale" => {
            let start = base_2d.map_or([1.0, 1.0], |transform| transform.scale);
            let end = start.map(|axis| axis * TIMELINE_DEFAULT_SCALE_FACTOR);
            clip["interpolation"] = toml_edit::value("Linear");
            clip["keyframes"] = timeline_ramp_keyframes(0.0, &start, duration, &end);
        }
        "Transform2DRotation" => {
            let start = f64::from(base_2d.map_or(0.0, |transform| transform.rotation));
            let end = start + std::f64::consts::FRAC_PI_2;
            clip["interpolation"] = toml_edit::value("Linear");
            clip["keyframes"] = timeline_scalar_ramp(0.0, start, duration, end);
        }
        "AnimationOverride" => {
            clip["interpolation"] = toml_edit::value("Linear");
            clip["keyframes"] = timeline_scalar_ramp(0.0, 0.0, duration, 1.0);
        }
        "Activation" => clip["active_when_in_clip"] = toml_edit::value(true),
        "Audio" => clip["sound"] = toml_edit::value(""),
        "MethodCall" => {}
        "Control" => {
            clip["binding"] = toml_edit::value(target.as_str());
            clip["mode"] = toml_edit::value("EnableEntity");
            slots.push((target, "Entity"));
        }
        "NestedTimeline" => {
            clip["binding"] = toml_edit::value("time-control");
            slots.push(("time-control".to_string(), "TimeControl"));
        }
        "CameraCut" => {
            clip["camera"] = toml_edit::value("camera");
            slots.push(("camera".to_string(), "CameraRig"));
        }
        "CameraBlend" => {
            clip["from_camera"] = toml_edit::value("camera");
            clip["to_camera"] = toml_edit::value("camera");
            slots.push(("camera".to_string(), "CameraRig"));
        }
        "Playable" => {
            clip["binding"] = toml_edit::value(target.as_str());
            slots.push((target, "Entity"));
        }
        // A property track: its value type shows with the first key typed in.
        _ => {
            clip["keyframes"] =
                toml_edit::Item::Value(toml_edit::Value::Array(toml_edit::Array::new()));
        }
    }
    slots
}
