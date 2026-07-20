use std::collections::HashMap;

use crate::state::{EditorState, NodeDimension};

use super::super::EditorProjectError;
use super::document::timeline_array_of_tables;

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

pub(super) type TimelineSceneTransforms = HashMap<String, TimelineSceneTransform>;

/// Resolve the scene node a freshly added track should drive. Prefers the
/// currently selected 3D node, falling back to the first 3D node in the scene.
/// Returns `None` for a scene with no 3D node, in which case the caller writes a
/// placeholder slot id.
pub(super) fn timeline_default_binding_target(state: &EditorState) -> Option<String> {
    let snapshot = state.snapshot();
    if !snapshot.selected_node_id.is_empty() {
        if let Some(node) = snapshot
            .nodes
            .iter()
            .find(|node| node.id == snapshot.selected_node_id)
        {
            if node.dimension == NodeDimension::D3 {
                return Some(node.name.clone());
            }
        }
    }
    snapshot
        .nodes
        .iter()
        .find(|node| node.dimension == NodeDimension::D3)
        .map(|node| node.name.clone())
}

/// Authored 3D transforms keyed by node name, so a default clip ramp can start
/// from the bound node's rest pose. The first node wins on a duplicate name, the
/// same unique-name assumption the play-mode transform overlay relies on.
pub(super) fn timeline_scene_transforms(state: &EditorState) -> TimelineSceneTransforms {
    let mut transforms = HashMap::new();
    for node in &state.snapshot().nodes {
        if node.dimension == NodeDimension::D3 {
            transforms
                .entry(node.name.clone())
                .or_insert(TimelineSceneTransform {
                    position: node.position,
                    rotation: node.rotation,
                    scale: node.scale,
                });
        }
    }
    transforms
}

/// Ensure a `[[bindings]]` slot named `slot_id` exists, creating it as an
/// `Entity` binding if absent. Tracks reference a binding slot by id; the editor
/// encodes the target scene node's name as the slot id so the strict C#
/// `TimelineTomlLoader` still loads the file, and the preview sampler resolves
/// the slot id straight to a scene node by name.
pub(super) fn timeline_ensure_binding_slot(
    document: &mut toml_edit::DocumentMut,
    slot_id: &str,
) -> Result<(), EditorProjectError> {
    let bindings = timeline_array_of_tables(document.as_table_mut(), "bindings")?;
    let exists = bindings
        .iter()
        .any(|slot| slot.get("id").and_then(toml_edit::Item::as_str) == Some(slot_id));
    if !exists {
        let mut slot = toml_edit::Table::new();
        slot["id"] = toml_edit::value(slot_id);
        slot["kind"] = toml_edit::value("Entity");
        slot["required"] = toml_edit::value(true);
        bindings.push(slot);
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

/// Write a default `interpolation` + two-keyframe `keyframes` ramp onto a freshly
/// added transform clip so it has sampleable values from the moment it is
/// created.
pub(super) fn timeline_apply_default_keyframes(
    clip: &mut toml_edit::Table,
    track_type: &str,
    binding: Option<&str>,
    transforms: &TimelineSceneTransforms,
    duration: f64,
) -> bool {
    let base = binding.and_then(|node| transforms.get(node));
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
            true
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
            true
        }
        "TransformRotation" => {
            let start = base.map_or([0.0, 0.0, 0.0, 1.0], |transform| transform.rotation);
            clip["interpolation"] = toml_edit::value("Linear");
            clip["keyframes"] =
                timeline_ramp_keyframes(0.0, &start, duration, &TIMELINE_DEFAULT_ROTATION_END);
            true
        }
        _ => false,
    }
}
