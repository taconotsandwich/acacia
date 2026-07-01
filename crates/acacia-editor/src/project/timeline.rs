#[cfg(feature = "editor-package-acacia-timeline")]
use std::collections::HashMap;

#[cfg(feature = "editor-package-acacia-timeline")]
use crate::state::EditorState;
#[cfg(feature = "editor-package-acacia-timeline")]
use crate::state::NodeDimension;

use super::paths::open_project_dir_from_state;
use super::{
    import_project_asset, normalize_asset_stem, AssetFilesystemOperation, EditorProjectError,
    TIMELINE_DATA_TYPE,
};

/// The timeline document schema id the C# `TimelineTomlLoader` requires
/// (`schema = "acacia.timeline.v1"`); mirrors `TimelineAsset.V1Schema`. Written
/// on creation so an editor-authored timeline loads through the strict runtime
/// loader without a separate migration step.
#[cfg(feature = "editor-package-acacia-timeline")]
const TIMELINE_SCHEMA_V1: &str = "acacia.timeline.v1";

#[cfg(feature = "editor-package-acacia-timeline")]
#[path = "timeline/document.rs"]
mod document;
#[cfg(feature = "editor-package-acacia-timeline")]
#[path = "timeline/sampling.rs"]
mod sampling;
#[cfg(feature = "editor-package-acacia-timeline")]
#[path = "timeline/view.rs"]
mod view;
#[cfg(feature = "editor-package-acacia-timeline")]
pub(super) use document::set_project_timeline_field_journaled;
#[cfg(feature = "editor-package-acacia-timeline")]
use document::{
    edit_timeline_document_journaled, timeline_array_of_tables, timeline_duration_value,
    timeline_find_track, timeline_generate_id, timeline_time_value, timeline_with_clip,
};
#[cfg(all(test, feature = "editor-package-acacia-timeline"))]
pub(super) use sampling::sample_timeline_table;
#[cfg(feature = "editor-package-acacia-timeline")]
pub(crate) use sampling::{apply_timeline_sample, sample_selected_timeline};
#[cfg(all(test, feature = "editor-package-acacia-timeline"))]
pub(super) use view::parse_timeline_tracks;
#[cfg(feature = "editor-package-acacia-timeline")]
pub(crate) use view::selected_timeline_view;
#[cfg(feature = "editor-package-acacia-timeline")]
pub(super) use view::timeline_inspector_fields;

/// Create an empty timeline asset at `assets/timelines/<name>.acaciadata`.
///
/// The document is a typed data asset: a `type = "Timeline"` header followed by
/// the timeline document fields (`schema` + `duration` plus explicit empty
/// `bindings` / `tracks` / `markers` / `groups` arrays) at the top level, the
/// shape consumed by `TimelineTomlText.LoadAsset`. The `schema` key is required
/// by the runtime loader; the empty arrays give the timeline editor stable
/// top-level collections to populate.
#[cfg(feature = "editor-package-acacia-timeline")]
pub fn create_timeline_asset(
    state: &mut EditorState,
    name: &str,
    duration: f32,
) -> Result<String, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let stem = normalize_asset_stem(name)?;
    let relative_path = format!("assets/timelines/{stem}.acaciadata");
    let timeline_path = project_dir.join(&relative_path);
    if timeline_path.exists() {
        return Err(EditorProjectError::AssetPathExists(
            timeline_path.display().to_string(),
        ));
    }
    if let Some(parent) = timeline_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let duration = duration.max(0.0);
    let content = format!(
        "type = \"{TIMELINE_DATA_TYPE}\"\n\
         schema = \"{TIMELINE_SCHEMA_V1}\"\n\
         duration = {duration}\n\
         bindings = []\n\
         tracks = []\n\
         markers = []\n\
         groups = []\n",
    );
    std::fs::write(&timeline_path, content)?;
    // Import through the copy pipeline (not a bare registry reconcile) so the
    // `type = "Timeline"` header is stamped onto the registry `type_name`; that is
    // what gives a built timeline kind `Timeline` rather than the generic `Data`.
    if let Err(err) = import_project_asset(state, &relative_path, false) {
        let _ = std::fs::remove_file(&timeline_path);
        return Err(err);
    }
    state.report_info(format!("Created timeline {stem}."), "assets");
    Ok(relative_path)
}

/// How far a default-authored `TransformPosition` clip lifts its node along +Y
/// over the clip duration. A track/clip added through the editor's `+ Track` /
/// `+ Clip` buttons is otherwise value-less; a visible default ramp makes the
/// new clip immediately previewable when the playhead scrubs across it (M4).
#[cfg(feature = "editor-package-acacia-timeline")]
const TIMELINE_DEFAULT_POSITION_RISE: f32 = 2.0;
/// Uniform scale a default-authored `TransformScale` clip grows to over its
/// duration (from the node's authored scale).
#[cfg(feature = "editor-package-acacia-timeline")]
const TIMELINE_DEFAULT_SCALE_FACTOR: f32 = 1.5;
/// A quarter turn about +Y (x, y, z, w), the end pose of a default-authored
/// `TransformRotation` clip. `sin(45deg) = cos(45deg) = 1/sqrt(2)`.
#[cfg(feature = "editor-package-acacia-timeline")]
const TIMELINE_DEFAULT_ROTATION_END: [f32; 4] = [
    0.0,
    std::f32::consts::FRAC_1_SQRT_2,
    0.0,
    std::f32::consts::FRAC_1_SQRT_2,
];

/// Resolve the scene node a freshly added track should drive. Prefers the
/// currently selected 3D node (Unity's "bind the track to the selected object"
/// model), falling back to the first 3D node in the scene. Returns `None` for a
/// scene with no 3D node, in which case the caller writes a placeholder slot id.
#[cfg(feature = "editor-package-acacia-timeline")]
fn timeline_default_binding_target(state: &EditorState) -> Option<String> {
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
/// from the bound node's rest pose (the node animates from where it sits rather
/// than snapping to the origin). The first node wins on a duplicate name, the
/// same unique-name assumption the play-mode transform overlay relies on.
#[cfg(feature = "editor-package-acacia-timeline")]
fn timeline_scene_transforms(
    state: &EditorState,
) -> HashMap<String, ([f32; 3], [f32; 4], [f32; 3])> {
    let mut transforms = HashMap::new();
    for node in &state.snapshot().nodes {
        if node.dimension == NodeDimension::D3 {
            transforms.entry(node.name.clone()).or_insert((
                node.position,
                node.rotation,
                node.scale,
            ));
        }
    }
    transforms
}

/// Ensure a `[[bindings]]` slot named `slot_id` exists, creating it as an
/// `Entity` binding if absent. Tracks reference a binding slot by id; the editor
/// encodes the target scene node's name *as* the slot id (an allowed key) so the
/// strict C# `TimelineTomlLoader` — which rejects any unknown binding key —
/// still loads the file, and the preview sampler resolves the slot id straight
/// to a scene node by name. Multiple tracks on one node share a single slot.
#[cfg(feature = "editor-package-acacia-timeline")]
fn timeline_ensure_binding_slot(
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
/// 3- or 4-element vector (the C# loader reads `[x,y,z]` for position/scale and
/// `[x,y,z,w]` for rotation).
#[cfg(feature = "editor-package-acacia-timeline")]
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
#[cfg(feature = "editor-package-acacia-timeline")]
fn timeline_ramp_keyframes(t0: f64, v0: &[f32], t1: f64, v1: &[f32]) -> toml_edit::Item {
    let mut keyframes = toml_edit::Array::new();
    keyframes.push(timeline_keyframe_inline(t0, v0));
    keyframes.push(timeline_keyframe_inline(t1, v1));
    toml_edit::Item::Value(toml_edit::Value::Array(keyframes))
}

/// Write a default `interpolation` + two-keyframe `keyframes` ramp onto a freshly
/// added transform clip so it has sampleable values from the moment it is
/// created. The ramp starts at the bound node's authored pose (`base`) and moves
/// it a visible amount over `duration` seconds.
///
/// Returns `true` when a valid payload was written. Only the three transform track
/// types are editor-authorable; any other type yields `false` (no payload), and
/// the caller must reject the clip rather than emit a `{id, start, duration}` table
/// the strict runtime loader would refuse (it requires per-type keys such as
/// `keyframes`/`sound`). Authoring those payloads is out of M4's scope.
#[cfg(feature = "editor-package-acacia-timeline")]
fn timeline_apply_default_keyframes(
    clip: &mut toml_edit::Table,
    track_type: &str,
    binding: Option<&str>,
    transforms: &HashMap<String, ([f32; 3], [f32; 4], [f32; 3])>,
    duration: f64,
) -> bool {
    let base = binding.and_then(|node| transforms.get(node));
    match track_type {
        "TransformPosition" => {
            let start = base.map_or([0.0, 0.0, 0.0], |(position, _, _)| *position);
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
            let start = base.map_or([1.0, 1.0, 1.0], |(_, _, scale)| *scale);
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
            let start = base.map_or([0.0, 0.0, 0.0, 1.0], |(_, rotation, _)| *rotation);
            clip["interpolation"] = toml_edit::value("Linear");
            clip["keyframes"] =
                timeline_ramp_keyframes(0.0, &start, duration, &TIMELINE_DEFAULT_ROTATION_END);
            true
        }
        _ => false,
    }
}

/// Append a new `[[tracks]]` lane to a timeline. Returns the rewrite operation
/// and the generated track id so the caller can focus the new lane.
#[cfg(feature = "editor-package-acacia-timeline")]
pub fn timeline_add_track(
    state: &mut EditorState,
    asset_id: &str,
    name: &str,
    type_name: &str,
) -> Result<(AssetFilesystemOperation, String), EditorProjectError> {
    let track_id = timeline_generate_id("track");
    let inserted = track_id.clone();
    let name = name.to_string();
    let type_name = type_name.to_string();
    // The binding slot id is the target scene node's name; fall back to the
    // track name when the scene has no 3D node to drive (still a valid slot id,
    // just not previewable until a matching node exists).
    let slot_id = timeline_default_binding_target(state).unwrap_or_else(|| name.clone());
    let op = edit_timeline_document_journaled(
        state,
        asset_id,
        format!("Add timeline track {track_id}"),
        move |document| {
            timeline_ensure_binding_slot(document, &slot_id)?;
            let tracks = timeline_array_of_tables(document.as_table_mut(), "tracks")?;
            let mut track = toml_edit::Table::new();
            track["id"] = toml_edit::value(inserted);
            track["name"] = toml_edit::value(name);
            track["type"] = toml_edit::value(type_name);
            track["binding"] = toml_edit::value(slot_id);
            track["muted"] = toml_edit::value(false);
            track["locked"] = toml_edit::value(false);
            tracks.push(track);
            Ok(())
        },
    )?;
    Ok((op, track_id))
}

/// Remove a track (and all of its clips) from a timeline.
#[cfg(feature = "editor-package-acacia-timeline")]
pub fn timeline_remove_track(
    state: &mut EditorState,
    asset_id: &str,
    track_id: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let asset = asset_id.to_string();
    let track_key = track_id.to_string();
    edit_timeline_document_journaled(
        state,
        asset_id,
        format!("Remove timeline track {track_id}"),
        move |document| {
            let tracks = timeline_array_of_tables(document.as_table_mut(), "tracks")?;
            let index = timeline_find_track(tracks, &track_key).ok_or(
                EditorProjectError::TimelineTrackNotFound {
                    asset,
                    track: track_key,
                },
            )?;
            tracks.remove(index);
            Ok(())
        },
    )
}

/// Append a clip to a track lane. Returns the rewrite operation and the
/// generated clip id.
#[cfg(feature = "editor-package-acacia-timeline")]
pub fn timeline_add_clip(
    state: &mut EditorState,
    asset_id: &str,
    track_id: &str,
    start: f64,
    duration: f64,
) -> Result<(AssetFilesystemOperation, String), EditorProjectError> {
    let start = timeline_time_value(start, "clip start")?;
    let duration = timeline_duration_value(duration)?;
    let clip_id = timeline_generate_id("clip");
    let inserted = clip_id.clone();
    let asset = asset_id.to_string();
    let track_key = track_id.to_string();
    // Resolved up front (the journaled mutate closure has no `state`) so a
    // default transform-clip ramp can start from the bound node's rest pose.
    let transforms = timeline_scene_transforms(state);
    let op = edit_timeline_document_journaled(
        state,
        asset_id,
        format!("Add timeline clip {clip_id}"),
        move |document| {
            let tracks = timeline_array_of_tables(document.as_table_mut(), "tracks")?;
            let index = timeline_find_track(tracks, &track_key).ok_or_else(|| {
                EditorProjectError::TimelineTrackNotFound {
                    asset: asset.clone(),
                    track: track_key.clone(),
                }
            })?;
            let track = tracks.get_mut(index).expect("track index in range");
            let track_type = track
                .get("type")
                .and_then(toml_edit::Item::as_str)
                .unwrap_or_default()
                .to_string();
            let binding = track
                .get("binding")
                .and_then(toml_edit::Item::as_str)
                .map(str::to_string);
            let clips = timeline_array_of_tables(track, "clips")?;
            let mut clip = toml_edit::Table::new();
            clip["id"] = toml_edit::value(inserted);
            clip["start"] = toml_edit::value(start);
            clip["duration"] = toml_edit::value(duration);
            if !timeline_apply_default_keyframes(
                &mut clip,
                &track_type,
                binding.as_deref(),
                &transforms,
                duration,
            ) {
                // Refuse to write a payload-less clip the strict runtime loader
                // would reject. The mutated document is discarded on `Err`
                // (`edit_timeline_document_journaled` only writes on `Ok`), so the
                // asset is untouched. Non-transform clip authoring is out of M4's
                // scope.
                return Err(EditorProjectError::InvalidTimelineEdit(format!(
                    "cannot author a clip on track type '{track_type}': \
                     only TransformPosition, TransformScale, and TransformRotation \
                     clips are editor-authorable"
                )));
            }
            clips.push(clip);
            Ok(())
        },
    )?;
    Ok((op, clip_id))
}

/// Remove a single clip from a track.
#[cfg(feature = "editor-package-acacia-timeline")]
pub fn timeline_remove_clip(
    state: &mut EditorState,
    asset_id: &str,
    track_id: &str,
    clip_id: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let asset = asset_id.to_string();
    let track_key = track_id.to_string();
    let clip_key = clip_id.to_string();
    edit_timeline_document_journaled(
        state,
        asset_id,
        format!("Remove timeline clip {clip_id}"),
        move |document| {
            let tracks = timeline_array_of_tables(document.as_table_mut(), "tracks")?;
            let index = timeline_find_track(tracks, &track_key).ok_or_else(|| {
                EditorProjectError::TimelineTrackNotFound {
                    asset: asset.clone(),
                    track: track_key.clone(),
                }
            })?;
            let track = tracks.get_mut(index).expect("track index in range");
            let clips = timeline_array_of_tables(track, "clips")?;
            let clip_index = clips
                .iter()
                .position(|clip| {
                    clip.get("id").and_then(toml_edit::Item::as_str) == Some(clip_key.as_str())
                })
                .ok_or(EditorProjectError::TimelineClipNotFound {
                    asset,
                    track: track_key,
                    clip: clip_key,
                })?;
            clips.remove(clip_index);
            Ok(())
        },
    )
}

/// Move a clip along its lane: set a new `start`, leaving its `duration` intact.
#[cfg(feature = "editor-package-acacia-timeline")]
pub fn timeline_move_clip(
    state: &mut EditorState,
    asset_id: &str,
    track_id: &str,
    clip_id: &str,
    new_start: f64,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let new_start = timeline_time_value(new_start, "clip start")?;
    let asset = asset_id.to_string();
    let track_key = track_id.to_string();
    let clip_key = clip_id.to_string();
    edit_timeline_document_journaled(
        state,
        asset_id,
        format!("Move timeline clip {clip_id}"),
        move |document| {
            timeline_with_clip(document, &asset, &track_key, &clip_key, |clip| {
                clip["start"] = toml_edit::value(new_start);
            })
        },
    )
}

/// Trim a clip: set both a new `start` and `duration` (an edge drag in the
/// clip-lane canvas).
#[cfg(feature = "editor-package-acacia-timeline")]
pub fn timeline_trim_clip(
    state: &mut EditorState,
    asset_id: &str,
    track_id: &str,
    clip_id: &str,
    new_start: f64,
    new_duration: f64,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let new_start = timeline_time_value(new_start, "clip start")?;
    let new_duration = timeline_duration_value(new_duration)?;
    let asset = asset_id.to_string();
    let track_key = track_id.to_string();
    let clip_key = clip_id.to_string();
    edit_timeline_document_journaled(
        state,
        asset_id,
        format!("Trim timeline clip {clip_id}"),
        move |document| {
            timeline_with_clip(document, &asset, &track_key, &clip_key, |clip| {
                clip["start"] = toml_edit::value(new_start);
                clip["duration"] = toml_edit::value(new_duration);
            })
        },
    )
}

/// Append a `[[markers]]` entry to a timeline. Returns the rewrite operation and
/// the generated marker id.
#[cfg(feature = "editor-package-acacia-timeline")]
pub fn timeline_add_marker(
    state: &mut EditorState,
    asset_id: &str,
    name: &str,
    time: f64,
) -> Result<(AssetFilesystemOperation, String), EditorProjectError> {
    let time = timeline_time_value(time, "marker time")?;
    let marker_id = timeline_generate_id("marker");
    let inserted = marker_id.clone();
    let name = name.to_string();
    let op = edit_timeline_document_journaled(
        state,
        asset_id,
        format!("Add timeline marker {marker_id}"),
        move |document| {
            let markers = timeline_array_of_tables(document.as_table_mut(), "markers")?;
            let mut marker = toml_edit::Table::new();
            marker["id"] = toml_edit::value(inserted);
            marker["name"] = toml_edit::value(name);
            marker["time"] = toml_edit::value(time);
            markers.push(marker);
            Ok(())
        },
    )?;
    Ok((op, marker_id))
}

/// Remove a marker from a timeline.
#[cfg(feature = "editor-package-acacia-timeline")]
pub fn timeline_remove_marker(
    state: &mut EditorState,
    asset_id: &str,
    marker_id: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let marker_key = marker_id.to_string();
    edit_timeline_document_journaled(
        state,
        asset_id,
        format!("Remove timeline marker {marker_id}"),
        move |document| {
            let markers = timeline_array_of_tables(document.as_table_mut(), "markers")?;
            let index = markers
                .iter()
                .position(|marker| {
                    marker.get("id").and_then(toml_edit::Item::as_str) == Some(marker_key.as_str())
                })
                .ok_or_else(|| {
                    EditorProjectError::InvalidTimelineEdit(format!(
                        "marker '{marker_key}' not found"
                    ))
                })?;
            markers.remove(index);
            Ok(())
        },
    )
}

fn timeline_number_f64(value: Option<&toml::Value>) -> f64 {
    value
        .and_then(toml::Value::as_float)
        .or_else(|| value.and_then(toml::Value::as_integer).map(|v| v as f64))
        .unwrap_or(0.0)
}

/// `f32` view of [`timeline_number_f64`], for the panel's lane layout (Slint
/// `float` is 32-bit). The inspector formats from the `f64` so the displayed
/// duration always matches the value authored on disk.
fn timeline_number(value: Option<&toml::Value>) -> f32 {
    timeline_number_f64(value) as f32
}
