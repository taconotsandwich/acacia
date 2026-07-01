#[cfg(feature = "editor-package-acacia-timeline")]
use std::collections::HashMap;
use std::path::Path;
#[cfg(feature = "editor-package-acacia-timeline")]
use std::path::PathBuf;

#[cfg(feature = "editor-package-acacia-timeline")]
use acacia_asset::registry::AssetRegistry;
#[cfg(feature = "editor-package-acacia-timeline")]
use acacia_core::AssetId;
#[cfg(feature = "editor-package-acacia-timeline")]
use acacia_node::NodeFile;

#[cfg(feature = "editor-package-acacia-timeline")]
use acacia_animation::{AnimationCurve, InterpolationMode, Keyframe};
#[cfg(feature = "editor-package-acacia-timeline")]
use glam::{Quat, Vec3};

use crate::state::{
    AnimationKeyView, AnimationLaneView, AnimationPanelView, AssetEntry, EditorState,
    InspectorField, Node,
};
#[cfg(feature = "editor-package-acacia-timeline")]
use crate::state::{NodeDimension, TimelineClipView, TimelinePanelView, TimelineTrackView};
#[cfg(feature = "editor-package-acacia-timeline")]
use crate::state::{TimelineSampleEdit, TimelineSampleValue};

use super::asset_field_edit::read_data_type_header;
#[cfg(feature = "editor-package-acacia-timeline")]
use super::is_timeline_type;
use super::paths::{
    open_project_dir_from_state, parse_asset_id, source_path_from_registry_path,
    write_project_file_atomically,
};
use super::{
    asset_entries_from_registry, import_project_file, read_asset_registry, read_data_document,
    resolve_asset_source_file, AssetFileRewrite, AssetFilesystemOperation, AssetLifecycleScan,
    EditorProjectError, ProjectImportOptions, ANIMATION_CLIP_2D_DATA_TYPE,
    ANIMATION_CLIP_3D_DATA_TYPE,
};

#[cfg(feature = "editor-package-acacia-timeline")]
pub(super) fn set_project_timeline_field_journaled(
    state: &mut EditorState,
    project_dir: PathBuf,
    registry: AssetRegistry,
    id: AssetId,
    asset_id: &str,
    source_file: PathBuf,
    field_key: &str,
    value: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    if field_key != "duration" {
        return Err(EditorProjectError::UnknownTimelineField(
            field_key.to_string(),
        ));
    }

    let before_bytes = std::fs::read(&source_file)?;
    let text = String::from_utf8(before_bytes.clone())
        .map_err(|_| EditorProjectError::NotEditableAsset(asset_id.to_string()))?;
    let mut document = text.parse::<toml_edit::DocumentMut>().map_err(|err| {
        EditorProjectError::InvalidTimelineFieldValue {
            field: field_key.to_string(),
            message: format!("existing timeline is not valid TOML: {err}"),
        }
    })?;
    let duration = value.trim().parse::<f64>().map_err(|err| {
        EditorProjectError::InvalidTimelineFieldValue {
            field: field_key.to_string(),
            message: err.to_string(),
        }
    })?;
    if !duration.is_finite() || duration < 0.0 {
        return Err(EditorProjectError::InvalidTimelineFieldValue {
            field: field_key.to_string(),
            message: "duration must be a finite non-negative number".to_string(),
        });
    }

    // `duration` is a top-level key of the `.acaciadata` timeline envelope (beside
    // the `type` header), not nested under a `[timeline]` table. `toml_edit`
    // preserves the `type` header, comments, ordering, and untouched keys.
    document["duration"] = toml_edit::value(duration);

    let after_bytes = document.to_string().into_bytes();
    if after_bytes == before_bytes {
        return Ok(AssetFilesystemOperation {
            label: format!("Edit timeline {asset_id}.{field_key}"),
            project_dir,
            before_registry_toml: registry.to_toml()?,
            after_registry_toml: registry.to_toml()?,
            moves: Vec::new(),
            rewrites: Vec::new(),
        });
    }

    write_project_file_atomically(&source_file, &after_bytes)?;
    let registry_toml = registry.to_toml()?;
    state.replace_assets_undoable(
        format!("Edit timeline {asset_id}.{field_key}"),
        asset_entries_from_registry(&project_dir, &registry, AssetLifecycleScan::Fast)?,
    );
    state.report_info(format!("Edited timeline {asset_id}.{field_key}."), "assets");

    Ok(AssetFilesystemOperation {
        label: format!("Edit timeline {asset_id}.{field_key}"),
        project_dir,
        before_registry_toml: registry_toml.clone(),
        after_registry_toml: registry_toml,
        moves: Vec::new(),
        rewrites: vec![AssetFileRewrite {
            file: source_file.clone(),
            reimport_file: source_file,
            asset_id: id,
            created: false,
            before_bytes,
            after_bytes,
        }],
    })
}

/// Generate a stable, unique id for a freshly authored timeline track, clip, or
/// marker. The short uuid suffix keeps the id readable in the source document
/// while guaranteeing it never collides with an existing entry.
#[cfg(feature = "editor-package-acacia-timeline")]
fn timeline_generate_id(prefix: &str) -> String {
    let uuid = uuid::Uuid::new_v4().simple().to_string();
    format!("{prefix}-{}", &uuid[..8])
}

/// Validate a timeline time value (a clip start or marker time): finite and
/// non-negative. Returns the value as the `f64` the document stores.
#[cfg(feature = "editor-package-acacia-timeline")]
fn timeline_time_value(value: f64, field: &str) -> Result<f64, EditorProjectError> {
    if !value.is_finite() || value < 0.0 {
        return Err(EditorProjectError::InvalidTimelineEdit(format!(
            "{field} must be a finite, non-negative number"
        )));
    }
    Ok(value)
}

/// Validate a clip duration: finite and strictly positive (a zero-length clip
/// occupies no time on its lane).
#[cfg(feature = "editor-package-acacia-timeline")]
fn timeline_duration_value(value: f64) -> Result<f64, EditorProjectError> {
    if !value.is_finite() || value <= 0.0 {
        return Err(EditorProjectError::InvalidTimelineEdit(
            "clip duration must be a finite, positive number".to_string(),
        ));
    }
    Ok(value)
}

/// Borrow `key` on `table` as a `toml_edit` array-of-tables, creating it (or
/// upgrading an empty inline `key = []` array, which is how a freshly created
/// timeline writes its collections) so a `[[key]]` entry can be appended. A
/// non-empty value that is not already an array-of-tables is rejected rather
/// than silently reshaped.
///
/// A created/upgraded collection is re-inserted at the END of `table`: TOML
/// requires `[[key]]` sections to follow every scalar/inline key at their level,
/// so leaving the key in place would let the inline keys written after it (e.g.
/// `groups = []`) be captured into the array's tables on the next parse.
#[cfg(feature = "editor-package-acacia-timeline")]
fn timeline_array_of_tables<'a>(
    table: &'a mut toml_edit::Table,
    key: &str,
) -> Result<&'a mut toml_edit::ArrayOfTables, EditorProjectError> {
    let needs_create = match table.get(key) {
        None => true,
        Some(item) => item.as_array().is_some_and(toml_edit::Array::is_empty),
    };
    if needs_create {
        table.remove(key);
        table.insert(
            key,
            toml_edit::Item::ArrayOfTables(toml_edit::ArrayOfTables::new()),
        );
    }
    table
        .get_mut(key)
        .and_then(toml_edit::Item::as_array_of_tables_mut)
        .ok_or_else(|| {
            EditorProjectError::InvalidTimelineEdit(format!("'{key}' is not an array of tables"))
        })
}

/// Position of the `[[tracks]]` entry whose `id` matches `track_id`.
#[cfg(feature = "editor-package-acacia-timeline")]
fn timeline_find_track(tracks: &toml_edit::ArrayOfTables, track_id: &str) -> Option<usize> {
    tracks
        .iter()
        .position(|track| track.get("id").and_then(toml_edit::Item::as_str) == Some(track_id))
}

/// Locate the clip table `clip_id` on track `track_id` and hand it to `edit` for
/// in-place mutation. Missing track or clip is a typed error; nothing is written
/// unless `edit` mutates the document.
#[cfg(feature = "editor-package-acacia-timeline")]
fn timeline_with_clip(
    document: &mut toml_edit::DocumentMut,
    asset: &str,
    track_id: &str,
    clip_id: &str,
    edit: impl FnOnce(&mut toml_edit::Table),
) -> Result<(), EditorProjectError> {
    let tracks = timeline_array_of_tables(document.as_table_mut(), "tracks")?;
    let track_index = timeline_find_track(tracks, track_id).ok_or_else(|| {
        EditorProjectError::TimelineTrackNotFound {
            asset: asset.to_string(),
            track: track_id.to_string(),
        }
    })?;
    let track = tracks.get_mut(track_index).expect("track index in range");
    let clips = timeline_array_of_tables(track, "clips")?;
    let clip_index = clips
        .iter()
        .position(|clip| clip.get("id").and_then(toml_edit::Item::as_str) == Some(clip_id))
        .ok_or_else(|| EditorProjectError::TimelineClipNotFound {
            asset: asset.to_string(),
            track: track_id.to_string(),
            clip: clip_id.to_string(),
        })?;
    edit(clips.get_mut(clip_index).expect("clip index in range"));
    Ok(())
}

/// Shared engine for the timeline structural-edit commands. Opens the selected
/// asset, verifies it is a `type = "Timeline"` `.acaciadata`, parses it with
/// `toml_edit` (preserving comments, ordering, the `type` header, and untouched
/// keys), runs `mutate` to rewrite the document, then writes it atomically and
/// journals the rewrite for undo/redo exactly like the duration edit. A `mutate`
/// that leaves the bytes unchanged yields a no-effect operation.
#[cfg(feature = "editor-package-acacia-timeline")]
fn edit_timeline_document_journaled(
    state: &mut EditorState,
    asset_id: &str,
    label: String,
    mutate: impl FnOnce(&mut toml_edit::DocumentMut) -> Result<(), EditorProjectError>,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let registry = read_asset_registry(&project_dir.join("assets.registry"))?;
    let id = parse_asset_id(asset_id)?;
    let entry = registry
        .lookup(id)
        .ok_or_else(|| EditorProjectError::AssetNotFound(asset_id.to_string()))?;

    let source_path = source_path_from_registry_path(&entry.path);
    let source_file = resolve_asset_source_file(&project_dir, &source_path)?
        .ok_or_else(|| EditorProjectError::NotEditableDataAsset(asset_id.to_string()))?;
    let extension = source_file
        .extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.to_ascii_lowercase())
        .unwrap_or_default();
    let is_timeline = read_data_type_header(&source_file)
        .map(|header| is_timeline_type(&header))
        .unwrap_or(false);
    if extension != "acaciadata" || !is_timeline {
        return Err(EditorProjectError::NotEditableDataAsset(
            asset_id.to_string(),
        ));
    }

    let before_bytes = std::fs::read(&source_file)?;
    let text = String::from_utf8(before_bytes.clone())
        .map_err(|_| EditorProjectError::NotEditableDataAsset(asset_id.to_string()))?;
    let mut document = text.parse::<toml_edit::DocumentMut>().map_err(|err| {
        EditorProjectError::InvalidTimelineEdit(format!(
            "existing timeline is not valid TOML: {err}"
        ))
    })?;

    mutate(&mut document)?;

    let after_bytes = document.to_string().into_bytes();
    let registry_toml = registry.to_toml()?;
    if after_bytes == before_bytes {
        return Ok(AssetFilesystemOperation {
            label,
            project_dir,
            before_registry_toml: registry_toml.clone(),
            after_registry_toml: registry_toml,
            moves: Vec::new(),
            rewrites: Vec::new(),
        });
    }

    write_project_file_atomically(&source_file, &after_bytes)?;
    state.replace_assets_undoable(
        label.clone(),
        asset_entries_from_registry(&project_dir, &registry, AssetLifecycleScan::Fast)?,
    );
    state.report_info(format!("{label}."), "timeline");

    Ok(AssetFilesystemOperation {
        label,
        project_dir,
        before_registry_toml: registry_toml.clone(),
        after_registry_toml: registry_toml,
        moves: Vec::new(),
        rewrites: vec![AssetFileRewrite {
            file: source_file.clone(),
            reimport_file: source_file,
            asset_id: id,
            created: false,
            before_bytes,
            after_bytes,
        }],
    })
}

fn animation_positive_value(value: &str, field: &str) -> Result<f64, EditorProjectError> {
    let parsed = value.trim().parse::<f64>().map_err(|err| {
        EditorProjectError::InvalidAnimationClipEdit(format!(
            "{field} must be a finite, positive number: {err}"
        ))
    })?;
    if !parsed.is_finite() || parsed <= 0.0 {
        return Err(EditorProjectError::InvalidAnimationClipEdit(format!(
            "{field} must be a finite, positive number"
        )));
    }
    Ok(parsed)
}

fn animation_clip2d_frames_mut(
    document: &mut toml_edit::DocumentMut,
) -> Result<&mut toml_edit::ArrayOfTables, EditorProjectError> {
    document
        .as_table_mut()
        .get_mut("frames")
        .and_then(toml_edit::Item::as_array_of_tables_mut)
        .ok_or_else(|| {
            EditorProjectError::InvalidAnimationClipEdit(
                "AnimationClip2D.frames must be an array of frame tables".to_string(),
            )
        })
}

fn edit_animation_clip_document_journaled(
    state: &mut EditorState,
    asset_id: &str,
    expected_type: &str,
    label: String,
    validate_reimport: bool,
    mutate: impl FnOnce(&mut toml_edit::DocumentMut) -> Result<(), EditorProjectError>,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let registry = read_asset_registry(&project_dir.join("assets.registry"))?;
    let id = parse_asset_id(asset_id)?;
    let entry = registry
        .lookup(id)
        .ok_or_else(|| EditorProjectError::AssetNotFound(asset_id.to_string()))?;

    let source_path = source_path_from_registry_path(&entry.path);
    let source_file = resolve_asset_source_file(&project_dir, &source_path)?
        .ok_or_else(|| EditorProjectError::NotEditableAnimationClip(asset_id.to_string()))?;
    let extension = source_file
        .extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.to_ascii_lowercase())
        .unwrap_or_default();
    let has_expected_type = read_data_type_header(&source_file)
        .map(|header| header == expected_type)
        .unwrap_or(false);
    if extension != "acaciadata" || !has_expected_type {
        return Err(EditorProjectError::NotEditableAnimationClip(
            asset_id.to_string(),
        ));
    }

    let before_bytes = std::fs::read(&source_file)?;
    let text = String::from_utf8(before_bytes.clone())
        .map_err(|_| EditorProjectError::NotEditableAnimationClip(asset_id.to_string()))?;
    let mut document = text.parse::<toml_edit::DocumentMut>().map_err(|err| {
        EditorProjectError::InvalidAnimationClipEdit(format!(
            "existing {expected_type} is not valid TOML: {err}"
        ))
    })?;

    mutate(&mut document)?;

    let after_bytes = document.to_string().into_bytes();
    let registry_toml = registry.to_toml()?;
    if after_bytes == before_bytes {
        return Ok(AssetFilesystemOperation {
            label,
            project_dir,
            before_registry_toml: registry_toml.clone(),
            after_registry_toml: registry_toml,
            moves: Vec::new(),
            rewrites: Vec::new(),
        });
    }

    write_project_file_atomically(&source_file, &after_bytes)?;
    if validate_reimport {
        if let Err(err) =
            import_project_file(&project_dir, &source_file, ProjectImportOptions::new(true))
        {
            write_project_file_atomically(&source_file, &before_bytes)?;
            let _ =
                import_project_file(&project_dir, &source_file, ProjectImportOptions::new(true));
            return Err(err);
        }
    } else {
        let _ = import_project_file(&project_dir, &source_file, ProjectImportOptions::new(true));
    }
    state.replace_assets_undoable(
        label.clone(),
        asset_entries_from_registry(&project_dir, &registry, AssetLifecycleScan::Fast)?,
    );
    state.report_info(format!("{label}."), "animation");

    Ok(AssetFilesystemOperation {
        label,
        project_dir,
        before_registry_toml: registry_toml.clone(),
        after_registry_toml: registry_toml,
        moves: Vec::new(),
        rewrites: vec![AssetFileRewrite {
            file: source_file.clone(),
            reimport_file: source_file,
            asset_id: id,
            created: false,
            before_bytes,
            after_bytes,
        }],
    })
}

pub(crate) fn animation_clip2d_set_sample_rate(
    state: &mut EditorState,
    asset_id: &str,
    sample_rate: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let sample_rate = animation_positive_value(sample_rate, "sample rate")?;
    let frame_duration = 1.0 / sample_rate;
    edit_animation_clip_document_journaled(
        state,
        asset_id,
        ANIMATION_CLIP_2D_DATA_TYPE,
        format!("Edit animation clip {asset_id}.sample_rate"),
        false,
        move |document| {
            document["frame_duration"] = toml_edit::value(frame_duration);
            Ok(())
        },
    )
}

pub(crate) fn animation_clip3d_set_sample_rate(
    state: &mut EditorState,
    asset_id: &str,
    sample_rate: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let sample_rate = animation_positive_value(sample_rate, "sample rate")?;
    edit_animation_clip_document_journaled(
        state,
        asset_id,
        ANIMATION_CLIP_3D_DATA_TYPE,
        format!("Edit animation clip {asset_id}.sample_rate"),
        true,
        move |document| {
            document["sample_rate"] = toml_edit::value(sample_rate);
            Ok(())
        },
    )
}

pub(crate) fn animation_clip2d_set_key_duration(
    state: &mut EditorState,
    asset_id: &str,
    key_index: usize,
    duration: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let duration = animation_positive_value(duration, "key duration")?;
    edit_animation_clip_document_journaled(
        state,
        asset_id,
        ANIMATION_CLIP_2D_DATA_TYPE,
        format!("Edit animation clip {asset_id}.frames[{key_index}].duration"),
        false,
        move |document| {
            let frames = animation_clip2d_frames_mut(document)?;
            let frame = frames.get_mut(key_index).ok_or_else(|| {
                EditorProjectError::InvalidAnimationClipEdit(format!(
                    "frame index {key_index} is outside the AnimationClip2D frame range"
                ))
            })?;
            frame["duration"] = toml_edit::value(duration);
            Ok(())
        },
    )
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

pub(super) fn animation_clip_inspector_fields(
    project_dir: &Path,
    registry_path: &str,
) -> Vec<InspectorField> {
    let Some((type_header, table)) = read_data_document(project_dir, registry_path) else {
        return Vec::new();
    };
    match type_header.as_str() {
        ANIMATION_CLIP_2D_DATA_TYPE => animation_clip2d_inspector_fields(&table),
        ANIMATION_CLIP_3D_DATA_TYPE => animation_clip3d_inspector_fields(&table),
        _ => Vec::new(),
    }
}

fn animation_clip2d_inspector_fields(table: &toml::Table) -> Vec<InspectorField> {
    let frames = table
        .get("frames")
        .and_then(toml::Value::as_array)
        .cloned()
        .unwrap_or_default();
    let frame_duration = timeline_number_f64(table.get("frame_duration"));
    let duration = animation_clip2d_duration(&frames, frame_duration);
    let mut rows = vec![
        InspectorField::new("Animation Clip", "Status", "Sprite clip"),
        InspectorField::new(
            "Animation Clip",
            "Schema",
            toml_string_or_empty(table, "schema"),
        ),
        InspectorField::new(
            "Animation Clip",
            "Name",
            toml_string_or_empty(table, "name"),
        ),
        InspectorField::new(
            "Animation Clip",
            "Frame Duration",
            format_seconds(frame_duration),
        ),
        InspectorField::new("Animation Clip", "Frames", frames.len().to_string()),
        InspectorField::new("Animation Clip", "Duration", format_seconds(duration)),
        InspectorField::new(
            "Animation Clip",
            "Loop Mode",
            toml_string_or_empty(table, "loop_mode"),
        ),
        InspectorField::new(
            "Animation Clip",
            "Direction",
            toml_string_or_empty(table, "direction"),
        ),
    ];
    for (index, frame) in frames.iter().enumerate() {
        let Some(frame) = frame.as_table() else {
            continue;
        };
        let sprite = frame
            .get("sprite")
            .and_then(toml::Value::as_str)
            .unwrap_or_default();
        let custom_duration = frame
            .get("duration")
            .map(|value| format!(" ({})", format_seconds(timeline_number_f64(Some(value)))));
        rows.push(InspectorField::new(
            "Animation Clip",
            format!("Frame {index}"),
            format!("{}{}", sprite, custom_duration.unwrap_or_default()),
        ));
    }
    rows
}

fn animation_clip3d_inspector_fields(table: &toml::Table) -> Vec<InspectorField> {
    let bone_tracks = table
        .get("tracks")
        .and_then(toml::Value::as_array)
        .map_or(0, Vec::len);
    let morph_tracks = table
        .get("morph_tracks")
        .and_then(toml::Value::as_array)
        .map_or(0, Vec::len);
    vec![
        InspectorField::new("Animation Clip", "Status", "Editable animation clip"),
        InspectorField::new(
            "Animation Clip",
            "Schema",
            toml_string_or_empty(table, "schema"),
        ),
        InspectorField::new(
            "Animation Clip",
            "Name",
            toml_string_or_empty(table, "name"),
        ),
        InspectorField::new(
            "Animation Clip",
            "Duration",
            format_seconds(timeline_number_f64(table.get("duration"))),
        ),
        InspectorField::new(
            "Animation Clip",
            "Sample Rate",
            format!(
                "{} Hz",
                trim_float(timeline_number_f64(table.get("sample_rate")))
            ),
        ),
        InspectorField::new(
            "Animation Clip",
            "Loop Mode",
            toml_string_or_empty(table, "loop_mode"),
        ),
        InspectorField::new(
            "Animation Clip",
            "Skeleton",
            toml_scalar_string(table.get("skeleton")),
        ),
        InspectorField::new("Animation Clip", "Bone Tracks", bone_tracks.to_string()),
        InspectorField::new("Animation Clip", "Morph Tracks", morph_tracks.to_string()),
    ]
}

fn animation_clip2d_duration(frames: &[toml::Value], frame_duration: f64) -> f64 {
    if frames.is_empty() {
        return 0.0;
    }
    frames
        .iter()
        .filter_map(toml::Value::as_table)
        .map(|frame| {
            frame
                .get("duration")
                .map(|value| timeline_number_f64(Some(value)))
                .unwrap_or(frame_duration.max(0.0))
        })
        .sum()
}

fn toml_string_or_empty(table: &toml::Table, key: &str) -> String {
    table
        .get(key)
        .and_then(toml::Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn toml_scalar_string(value: Option<&toml::Value>) -> String {
    match value {
        Some(toml::Value::String(value)) => value.clone(),
        Some(toml::Value::Integer(value)) => value.to_string(),
        Some(toml::Value::Float(value)) => trim_float(*value),
        Some(toml::Value::Boolean(value)) => value.to_string(),
        _ => String::new(),
    }
}

fn format_seconds(value: f64) -> String {
    format!("{} s", trim_float(value))
}

fn trim_float(value: f64) -> String {
    let mut text = format!("{value:.6}");
    while text.contains('.') && text.ends_with('0') {
        text.pop();
    }
    if text.ends_with('.') {
        text.pop();
    }
    if text == "-0" {
        "0".to_string()
    } else {
        text
    }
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

/// Parse the `[[tracks]]` structure out of a timeline `.acaciadata` document
/// table into flat track and clip lists (clips carry their lane's track id). Each
/// track reads `id`/`name`/`type`/`muted`/`locked`; each clip reads
/// `id`/`start`/`duration`. Shared by the Timeline inspector counts and the
/// Timeline panel view so both see exactly the same structure.
#[cfg(feature = "editor-package-acacia-timeline")]
pub(super) fn parse_timeline_tracks(
    table: &toml::Table,
) -> (Vec<TimelineTrackView>, Vec<TimelineClipView>) {
    let mut tracks = Vec::new();
    let mut clips = Vec::new();
    let Some(track_items) = table.get("tracks").and_then(toml::Value::as_array) else {
        return (tracks, clips);
    };
    for (index, track_value) in track_items.iter().enumerate() {
        let Some(track) = track_value.as_table() else {
            continue;
        };
        let id = track
            .get("id")
            .and_then(toml::Value::as_str)
            .unwrap_or_default()
            .to_string();
        // A track that omits its id still needs a stable lane key for its clips.
        let lane_id = if id.is_empty() {
            format!("track-{index}")
        } else {
            id
        };
        // Count only clips we actually surface (table entries), so the gutter
        // badge agrees with the clip list and the inspector's "Clips" total even
        // when a hand-edited document mixes non-table junk into the `clips` array.
        let clips_before = clips.len();
        if let Some(items) = track.get("clips").and_then(toml::Value::as_array) {
            for clip_value in items {
                let Some(clip) = clip_value.as_table() else {
                    continue;
                };
                clips.push(TimelineClipView {
                    id: clip
                        .get("id")
                        .and_then(toml::Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                    track_id: lane_id.clone(),
                    start: timeline_number(clip.get("start")),
                    duration: timeline_number(clip.get("duration")),
                });
            }
        }
        tracks.push(TimelineTrackView {
            id: lane_id,
            name: track
                .get("name")
                .and_then(toml::Value::as_str)
                .unwrap_or_default()
                .to_string(),
            type_name: track
                .get("type")
                .and_then(toml::Value::as_str)
                .unwrap_or_default()
                .to_string(),
            binding: track
                .get("binding")
                .and_then(toml::Value::as_str)
                .unwrap_or_default()
                .to_string(),
            binding_label: track
                .get("binding")
                .and_then(toml::Value::as_str)
                .filter(|binding| !binding.trim().is_empty())
                .map_or_else(
                    || "Unbound".to_string(),
                    |binding| format!("Bound: {binding}"),
                ),
            muted: track
                .get("muted")
                .and_then(toml::Value::as_bool)
                .unwrap_or(false),
            locked: track
                .get("locked")
                .and_then(toml::Value::as_bool)
                .unwrap_or(false),
            clip_count: clips.len() - clips_before,
        });
    }
    (tracks, clips)
}

/// Build the read-only "Timeline" inspector section for a timeline `.acaciadata`
/// (an editable `duration` row plus track/clip/marker/group counts). The fields
/// live at the top level of the data envelope, beside the `type = "Timeline"`
/// header. Returns no rows for any non-timeline asset so the generic Asset/Data
/// sections own those.
#[cfg(feature = "editor-package-acacia-timeline")]
pub(super) fn timeline_inspector_fields(
    project_dir: &Path,
    registry_path: &str,
) -> Vec<InspectorField> {
    let Some((type_header, table)) = read_data_document(project_dir, registry_path) else {
        return Vec::new();
    };
    if !is_timeline_type(&type_header) {
        return Vec::new();
    }

    let duration = timeline_number_f64(table.get("duration"));
    let (tracks, clips) = parse_timeline_tracks(&table);
    let markers = table
        .get("markers")
        .and_then(toml::Value::as_array)
        .map_or(0, Vec::len);
    let groups = table
        .get("groups")
        .and_then(toml::Value::as_array)
        .map_or(0, Vec::len);

    let mut duration_row = InspectorField::new("Timeline", "Duration", duration.to_string());
    duration_row.editable = true;
    duration_row.field_key = "duration".to_string();
    duration_row.editor_kind = "text".to_string();

    vec![
        InspectorField::new("Timeline", "Status", "Ready"),
        duration_row,
        InspectorField::new("Timeline", "Tracks", tracks.len().to_string()),
        InspectorField::new("Timeline", "Clips", clips.len().to_string()),
        InspectorField::new("Timeline", "Markers", markers.to_string()),
        InspectorField::new("Timeline", "Groups", groups.to_string()),
    ]
}

#[cfg(feature = "editor-package-acacia-timeline")]
fn selected_timeline_asset_view(
    asset: &AssetEntry,
    project_dir: &Path,
) -> Option<TimelinePanelView> {
    let (type_header, table) = read_data_document(project_dir, &asset.path)?;
    if !is_timeline_type(&type_header) {
        return None;
    }
    let (tracks, clips) = parse_timeline_tracks(&table);
    Some(TimelinePanelView {
        asset_id: asset.id.clone(),
        asset_name: asset.name.clone(),
        context_label: "Timeline Asset".to_string(),
        status_label: "Editable timeline asset; no live bindings selected".to_string(),
        editable: true,
        playback_enabled: false,
        duration: timeline_number(table.get("duration")),
        tracks,
        clips,
    })
}

fn animation_curve_key_value(value: Option<&toml::Value>) -> String {
    match value {
        Some(toml::Value::Array(items)) => {
            let values = items
                .iter()
                .map(|item| match item {
                    toml::Value::Float(value) => trim_float(*value),
                    toml::Value::Integer(value) => value.to_string(),
                    toml::Value::String(value) => value.clone(),
                    toml::Value::Boolean(value) => value.to_string(),
                    _ => String::new(),
                })
                .collect::<Vec<_>>();
            format!("[{}]", values.join(", "))
        }
        Some(toml::Value::Float(value)) => trim_float(*value),
        Some(toml::Value::Integer(value)) => value.to_string(),
        Some(toml::Value::String(value)) => value.clone(),
        Some(toml::Value::Boolean(value)) => value.to_string(),
        _ => String::new(),
    }
}

fn animation_clip3d_curve_keys(
    curve: Option<&toml::Table>,
    lane_index: usize,
    source_prefix: &str,
) -> Vec<AnimationKeyView> {
    let Some(curve) = curve else {
        return Vec::new();
    };
    let Some(keyframes) = curve.get("keyframes").and_then(toml::Value::as_array) else {
        return Vec::new();
    };
    let mut parsed = keyframes
        .iter()
        .enumerate()
        .filter_map(|(source_index, keyframe)| {
            let keyframe = keyframe.as_table()?;
            Some((
                source_index,
                timeline_number(keyframe.get("time")),
                animation_curve_key_value(keyframe.get("value")),
            ))
        })
        .collect::<Vec<_>>();
    parsed.sort_by(|left, right| left.1.total_cmp(&right.1));

    parsed
        .iter()
        .enumerate()
        .map(|(index, (source_index, time, value))| {
            let next_time = parsed
                .get(index + 1)
                .map(|(_, next_time, _)| *next_time)
                .unwrap_or(*time);
            AnimationKeyView {
                index,
                lane_index,
                label: format!("Key {index}"),
                value: value.clone(),
                source: format!("{source_prefix}.keyframes[{source_index}]"),
                time: *time,
                duration: (next_time - *time).max(0.0),
            }
        })
        .collect()
}

fn animation_clip3d_push_curve_lane(
    lanes: &mut Vec<AnimationLaneView>,
    id: String,
    group: String,
    name: String,
    value_kind: String,
    curve: Option<&toml::Table>,
    source_prefix: String,
) {
    let lane_index = lanes.len();
    let keys = animation_clip3d_curve_keys(curve, lane_index, &source_prefix);
    lanes.push(AnimationLaneView {
        index: lane_index,
        id,
        group,
        name,
        value_kind,
        summary: format!("{} keys", keys.len()),
        keys,
    });
}

fn animation_clip3d_lanes(table: &toml::Table) -> Vec<AnimationLaneView> {
    let mut lanes = Vec::new();

    if let Some(tracks) = table.get("tracks").and_then(toml::Value::as_array) {
        for (track_index, track) in tracks.iter().enumerate() {
            let Some(track) = track.as_table() else {
                continue;
            };
            let bone_index = track
                .get("bone_index")
                .and_then(toml::Value::as_integer)
                .unwrap_or(track_index as i64);
            let group = format!("Bone {bone_index}");
            for (field, label, kind) in [
                ("translations", "Translation", "Vec3Curve"),
                ("rotations", "Rotation", "QuatCurve"),
                ("scales", "Scale", "Vec3Curve"),
            ] {
                animation_clip3d_push_curve_lane(
                    &mut lanes,
                    format!("bone-{bone_index}-{field}"),
                    group.clone(),
                    label.to_string(),
                    kind.to_string(),
                    track.get(field).and_then(toml::Value::as_table),
                    format!("tracks[{track_index}].{field}"),
                );
            }
        }
    }

    if let Some(morph_tracks) = table.get("morph_tracks").and_then(toml::Value::as_array) {
        for (track_index, track) in morph_tracks.iter().enumerate() {
            let Some(track) = track.as_table() else {
                continue;
            };
            let target_name = track
                .get("target_name")
                .and_then(toml::Value::as_str)
                .unwrap_or("Morph");
            animation_clip3d_push_curve_lane(
                &mut lanes,
                format!("morph-{track_index}-weights"),
                "Morph Targets".to_string(),
                target_name.to_string(),
                "FloatCurve".to_string(),
                track.get("weights").and_then(toml::Value::as_table),
                format!("morph_tracks[{track_index}].weights"),
            );
        }
    }

    if let Some(root_motion) = table.get("root_motion").and_then(toml::Value::as_table) {
        for (field, label, kind) in [
            ("translations", "Translation", "Vec3Curve"),
            ("rotations", "Rotation", "QuatCurve"),
        ] {
            animation_clip3d_push_curve_lane(
                &mut lanes,
                format!("root-motion-{field}"),
                "Root Motion".to_string(),
                label.to_string(),
                kind.to_string(),
                root_motion.get(field).and_then(toml::Value::as_table),
                format!("root_motion.{field}"),
            );
        }
    }

    lanes
}

fn selected_animation_clip3d_view(
    asset: &AssetEntry,
    project_dir: &Path,
) -> Option<AnimationPanelView> {
    let (type_header, table) = read_data_document(project_dir, &asset.path)?;
    if type_header != ANIMATION_CLIP_3D_DATA_TYPE {
        return None;
    }
    let bone_tracks = table
        .get("tracks")
        .and_then(toml::Value::as_array)
        .map_or(0, Vec::len);
    let morph_tracks = table
        .get("morph_tracks")
        .and_then(toml::Value::as_array)
        .map_or(0, Vec::len);
    let sample_rate = timeline_number(table.get("sample_rate"));
    let duration = timeline_number(table.get("duration"));
    let mut lanes = animation_clip3d_lanes(&table);
    if lanes.is_empty() {
        lanes = vec![
            AnimationLaneView {
                index: 0,
                id: "bone-tracks".to_string(),
                group: "Skeleton".to_string(),
                name: "Bone Tracks".to_string(),
                value_kind: "AnimationTrack3D".to_string(),
                summary: format!("{bone_tracks} tracks"),
                keys: Vec::new(),
            },
            AnimationLaneView {
                index: 1,
                id: "morph-tracks".to_string(),
                group: "Curves".to_string(),
                name: "Morph Tracks".to_string(),
                value_kind: "AnimationCurve3D".to_string(),
                summary: format!("{morph_tracks} tracks"),
                keys: Vec::new(),
            },
        ];
    }
    let key_count = lanes.iter().map(|lane| lane.keys.len()).sum::<usize>();
    Some(AnimationPanelView {
        asset_id: asset.id.clone(),
        asset_name: asset.name.clone(),
        context_label: "Animation Clip3D".to_string(),
        status_label: format!(
            "Editable animation clip · {bone_tracks} bone tracks · {morph_tracks} morph tracks · {key_count} keys · {sample_rate} Hz"
        ),
        clip_kind: ANIMATION_CLIP_3D_DATA_TYPE.to_string(),
        editable: true,
        duration,
        frame_duration: 0.0,
        sample_rate,
        loop_mode: toml_string_or_empty(&table, "loop_mode"),
        direction: String::new(),
        lanes,
    })
}

fn selected_animation_clip2d_view(
    asset: &AssetEntry,
    project_dir: &Path,
) -> Option<AnimationPanelView> {
    let (type_header, table) = read_data_document(project_dir, &asset.path)?;
    if type_header != ANIMATION_CLIP_2D_DATA_TYPE {
        return None;
    }
    let frames = table
        .get("frames")
        .and_then(toml::Value::as_array)
        .cloned()
        .unwrap_or_default();
    let frame_duration = timeline_number_f64(table.get("frame_duration"));
    let duration = animation_clip2d_duration(&frames, frame_duration) as f32;
    let mut start = 0.0_f32;
    let keys = frames
        .iter()
        .enumerate()
        .filter_map(|(index, frame)| {
            let frame = frame.as_table()?;
            let duration = frame
                .get("duration")
                .map(|value| timeline_number_f64(Some(value)))
                .unwrap_or(frame_duration.max(0.0)) as f32;
            let source = frame
                .get("sprite")
                .and_then(toml::Value::as_str)
                .unwrap_or_default()
                .to_string();
            let key = AnimationKeyView {
                index,
                lane_index: 0,
                label: format!("Frame {index}"),
                value: animation_sprite_value_label(&source),
                source,
                time: start,
                duration,
            };
            start += duration;
            Some(key)
        })
        .collect::<Vec<_>>();
    let lanes = vec![AnimationLaneView {
        index: 0,
        id: "sprite".to_string(),
        group: "SpriteRenderer2D".to_string(),
        name: "Sprite".to_string(),
        value_kind: "AssetRef<Sprite>".to_string(),
        summary: format!("{} sprite keys", keys.len()),
        keys,
    }];
    let key_count = lanes.iter().map(|lane| lane.keys.len()).sum::<usize>();
    Some(AnimationPanelView {
        asset_id: asset.id.clone(),
        asset_name: asset.name.clone(),
        context_label: "Animation Clip2D".to_string(),
        status_label: format!("Editable sprite clip · {key_count} keys"),
        clip_kind: ANIMATION_CLIP_2D_DATA_TYPE.to_string(),
        editable: true,
        duration,
        frame_duration: frame_duration as f32,
        sample_rate: if frame_duration > 0.0 {
            (1.0 / frame_duration) as f32
        } else {
            0.0
        },
        loop_mode: toml_string_or_empty(&table, "loop_mode"),
        direction: toml_string_or_empty(&table, "direction"),
        lanes,
    })
}

fn animation_sprite_value_label(source: &str) -> String {
    source
        .rsplit_once("#sprite/")
        .map(|(_, name)| name)
        .or_else(|| source.rsplit('/').next())
        .unwrap_or(source)
        .to_string()
}

fn selected_animation_asset_view(
    asset: &AssetEntry,
    project_dir: &Path,
) -> Option<AnimationPanelView> {
    selected_animation_clip2d_view(asset, project_dir)
        .or_else(|| selected_animation_clip3d_view(asset, project_dir))
}

fn node_label(node: &Node) -> String {
    if node.name.is_empty() {
        node.id.clone()
    } else {
        node.name.clone()
    }
}

fn animator2d_clip_id(node: &Node) -> Option<&str> {
    node.components
        .get("Animator2D")
        .and_then(toml::Value::as_table)
        .and_then(|component| component.get("Clip"))
        .and_then(toml::Value::as_str)
        .map(str::trim)
        .filter(|clip| !clip.is_empty())
}

fn animation_node_error_view(
    node: &Node,
    clip_id: impl Into<String>,
    status_label: impl Into<String>,
) -> AnimationPanelView {
    AnimationPanelView {
        asset_id: clip_id.into(),
        asset_name: node_label(node),
        context_label: "Animator2D".to_string(),
        status_label: status_label.into(),
        clip_kind: ANIMATION_CLIP_2D_DATA_TYPE.to_string(),
        editable: false,
        duration: 0.0,
        frame_duration: 0.0,
        sample_rate: 0.0,
        loop_mode: String::new(),
        direction: String::new(),
        lanes: Vec::new(),
    }
}

fn selected_animation_node_view(
    state: &EditorState,
    project_dir: &Path,
) -> Option<AnimationPanelView> {
    let node = state.selected_node()?;
    let clip_id = animator2d_clip_id(node)?;
    let node_label = node_label(node);
    let Some(asset) = state.assets().iter().find(|asset| asset.id == clip_id) else {
        return Some(animation_node_error_view(
            node,
            clip_id,
            format!("Animator2D clip asset not found: {clip_id}"),
        ));
    };

    let Some(mut view) = selected_animation_clip2d_view(asset, project_dir) else {
        return Some(animation_node_error_view(
            node,
            asset.id.clone(),
            format!("Animator2D clip is not AnimationClip2D: {}", asset.path),
        ));
    };

    let key_count = view.lanes.iter().map(|lane| lane.keys.len()).sum::<usize>();
    view.context_label = format!("Animator2D: {node_label}");
    view.status_label = format!("Node-bound sprite clip · {key_count} keys");
    view.editable = false;
    Some(view)
}

/// Parse the active asset selection into a [`TimelinePanelView`] when it is a
/// timeline asset. Returns `None` for any other selection (no asset, an unrelated
/// asset, an animation clip, or an unreadable file), in which case the Timeline
/// panel shows its empty state. Called by the service snapshot.
#[cfg(feature = "editor-package-acacia-timeline")]
pub(crate) fn selected_timeline_view(state: &EditorState) -> Option<TimelinePanelView> {
    let asset = state.selected_asset()?;
    let project_dir = open_project_dir_from_state(state).ok()?;
    selected_timeline_asset_view(asset, &project_dir)
}

/// Parse the active selection into an [`AnimationPanelView`]. Direct
/// `AnimationClip2D`/`AnimationClip3D` asset selection opens the clip asset;
/// selected world nodes with an explicit `Animator2D.Clip` binding open the
/// bound `AnimationClip2D` in node context.
pub(crate) fn selected_animation_view(state: &EditorState) -> Option<AnimationPanelView> {
    let project_dir = open_project_dir_from_state(state).ok()?;
    state
        .selected_asset()
        .and_then(|asset| selected_animation_asset_view(asset, &project_dir))
        .or_else(|| selected_animation_node_view(state, &project_dir))
}

// ---------------------------------------------------------------------------
// Edit-time scrub preview sampler (M4)
//
// Given the selected timeline and a scrub time, produce the concrete transform
// values its tracks drive, so the shell can overlay them onto the editor's
// preview scene non-destructively. Evaluation is a pure function of (document,
// time): it mirrors the C# `TimelineSampler` clip-selection + local-time + blend
// math and reuses `acacia_animation::AnimationCurve` for the curve sampling, so
// the editor preview matches what `TimelinePlayer` produces at runtime without
// running CoreCLR. Only the three transform track types are previewed; other
// track types (activation, audio, method-call, ...) carry no transform value.
// ---------------------------------------------------------------------------

/// A clip parsed for sampling: its placement on the lane plus the value curve.
#[cfg(feature = "editor-package-acacia-timeline")]
struct TimelineSampleClip<V>
where
    V: serde::Serialize,
{
    start: f32,
    duration: f32,
    speed: f32,
    blend_in: f32,
    blend_out: f32,
    curve: AnimationCurve<V>,
}

/// Local time inside a clip after its speed multiplier (C# `ClipLocalTime`).
/// Zero-duration event clips report local time 0.
#[cfg(feature = "editor-package-acacia-timeline")]
fn timeline_clip_local_time(start: f32, duration: f32, speed: f32, time: f32) -> f32 {
    if duration <= 0.0 {
        0.0
    } else {
        (time - start) * speed
    }
}

/// Equality within the C# runtime's relative tolerance (`AcaciaMath.Approximately`:
/// `|a - b| < max(1e-6 * max(|a|, |b|), f32::EPSILON * 8)`). Used for zero-duration
/// clip membership so it agrees with `TimelineSampler` at non-trivial start times,
/// where an absolute `f32::EPSILON` would diverge (e.g. start = 5.0).
#[cfg(feature = "editor-package-acacia-timeline")]
fn timeline_approximately(a: f32, b: f32) -> bool {
    (a - b).abs() < (1e-6_f32 * a.abs().max(b.abs())).max(f32::EPSILON * 8.0)
}

/// Whether `time` falls within a clip's half-open `[start, start + duration)`
/// span (C# `FindActiveClips` membership). A zero-duration event clip is active
/// only at its exact start time (within the runtime's relative tolerance).
#[cfg(feature = "editor-package-acacia-timeline")]
fn timeline_clip_is_active(start: f32, duration: f32, time: f32) -> bool {
    if duration <= 0.0 {
        timeline_approximately(time, start)
    } else {
        time >= start && time < start + duration
    }
}

/// Blend weight a clip contributes at `time` (C# `ClipBlendWeight`): 1 inside the
/// clip, lifted/dropped by linear in/out ramps. The editor cannot yet author
/// non-linear blend-curve ramps, so ramps are sampled linearly here; once a clip
/// has no ramps (the default) the weight is exactly 1 and this is moot.
#[cfg(feature = "editor-package-acacia-timeline")]
fn timeline_clip_blend_weight(
    start: f32,
    duration: f32,
    blend_in: f32,
    blend_out: f32,
    time: f32,
) -> f32 {
    if duration <= 0.0 {
        return if timeline_approximately(time, start) {
            1.0
        } else {
            0.0
        };
    }
    let end = start + duration;
    if time < start || time >= end {
        return 0.0;
    }
    let mut weight = 1.0_f32;
    if blend_in > 0.0 {
        let into_clip = time - start;
        if into_clip < blend_in {
            weight = weight.min(into_clip / blend_in);
        }
    }
    if blend_out > 0.0 {
        let until_end = end - time;
        if until_end < blend_out {
            weight = weight.min(until_end / blend_out);
        }
    }
    weight
}

/// Parse a clip's `interpolation` key into a curve interpolation mode, defaulting
/// to `Linear` (the C# loader's default).
#[cfg(feature = "editor-package-acacia-timeline")]
fn timeline_interpolation_mode(clip: &toml::Table) -> InterpolationMode {
    match clip.get("interpolation").and_then(toml::Value::as_str) {
        Some("Step") => InterpolationMode::Step,
        Some("CubicSpline") => InterpolationMode::CubicSpline,
        _ => InterpolationMode::Linear,
    }
}

/// Read a fixed-length float vector from a keyframe `value` array.
#[cfg(feature = "editor-package-acacia-timeline")]
fn timeline_value_components(value: Option<&toml::Value>, expected: usize) -> Option<Vec<f32>> {
    let array = value?.as_array()?;
    if array.len() != expected {
        return None;
    }
    Some(
        array
            .iter()
            .map(|item| timeline_number(Some(item)))
            .collect(),
    )
}

/// Shared placement fields for a sample clip (everything but the typed curve).
#[cfg(feature = "editor-package-acacia-timeline")]
fn timeline_sample_clip_timing(clip: &toml::Table) -> (f32, f32, f32, f32, f32) {
    let start = timeline_number(clip.get("start"));
    let duration = timeline_number(clip.get("duration"));
    let speed = clip
        .get("speed")
        .and_then(toml::Value::as_float)
        .map_or(1.0, |speed| speed as f32);
    let blend_in = timeline_number(clip.get("blend_in"));
    let blend_out = timeline_number(clip.get("blend_out"));
    (start, duration, speed, blend_in, blend_out)
}

/// Parse a `TransformPosition`/`TransformScale` clip into a Vec3 sample clip.
#[cfg(feature = "editor-package-acacia-timeline")]
fn timeline_parse_vec3_clip(clip: &toml::Table) -> Option<TimelineSampleClip<Vec3>> {
    let keyframes_array = clip.get("keyframes")?.as_array()?;
    let mut keyframes = Vec::new();
    for keyframe in keyframes_array {
        let table = keyframe.as_table()?;
        let time = timeline_number(table.get("time"));
        let components = timeline_value_components(table.get("value"), 3)?;
        keyframes.push(Keyframe {
            time,
            value: Vec3::new(components[0], components[1], components[2]),
        });
    }
    if keyframes.is_empty() {
        return None;
    }
    let (start, duration, speed, blend_in, blend_out) = timeline_sample_clip_timing(clip);
    Some(TimelineSampleClip {
        start,
        duration,
        speed,
        blend_in,
        blend_out,
        curve: AnimationCurve::new(keyframes, timeline_interpolation_mode(clip)),
    })
}

/// Parse a `TransformRotation` clip into a quaternion sample clip.
#[cfg(feature = "editor-package-acacia-timeline")]
fn timeline_parse_quat_clip(clip: &toml::Table) -> Option<TimelineSampleClip<Quat>> {
    let keyframes_array = clip.get("keyframes")?.as_array()?;
    let mut keyframes = Vec::new();
    for keyframe in keyframes_array {
        let table = keyframe.as_table()?;
        let time = timeline_number(table.get("time"));
        let components = timeline_value_components(table.get("value"), 4)?;
        keyframes.push(Keyframe {
            time,
            value: Quat::from_xyzw(components[0], components[1], components[2], components[3]),
        });
    }
    if keyframes.is_empty() {
        return None;
    }
    let (start, duration, speed, blend_in, blend_out) = timeline_sample_clip_timing(clip);
    Some(TimelineSampleClip {
        start,
        duration,
        speed,
        blend_in,
        blend_out,
        curve: AnimationCurve::new(keyframes, timeline_interpolation_mode(clip)),
    })
}

/// Collect the (≤2) clips active on a track at `time`, in lane order, paired with
/// each clip's blend weight. The spec caps simultaneous overlap at two clips.
#[cfg(feature = "editor-package-acacia-timeline")]
fn timeline_active_clips<V>(
    clips: &[toml::Value],
    time: f32,
    parse: impl Fn(&toml::Table) -> Option<TimelineSampleClip<V>>,
) -> Vec<(TimelineSampleClip<V>, f32)>
where
    V: serde::Serialize,
{
    let mut active = Vec::new();
    for clip_value in clips {
        let Some(clip_table) = clip_value.as_table() else {
            continue;
        };
        let Some(clip) = parse(clip_table) else {
            continue;
        };
        if !timeline_clip_is_active(clip.start, clip.duration, time) {
            continue;
        }
        let weight = timeline_clip_blend_weight(
            clip.start,
            clip.duration,
            clip.blend_in,
            clip.blend_out,
            time,
        );
        // A clip ramped to weight 0 contributes nothing at runtime (the C#
        // blend pool early-returns on `weight <= 0`, leaving the prior pose), so
        // it must not emit a preview sample either. Dropping it here also keeps
        // the pooled total weight strictly positive downstream.
        if weight <= 0.0 {
            continue;
        }
        active.push((clip, weight));
        if active.len() == 2 {
            break;
        }
    }
    active
}

/// The `(sampled value, blend weight)` contributions a Vec3 (position/scale)
/// track posts at `time`: one per active clip (≤2), mirroring how the C# runtime
/// posts each clip to the per-`(entity, property)` blend pool. Empty when no clip
/// is active, so the node keeps its authored value.
#[cfg(feature = "editor-package-acacia-timeline")]
fn timeline_vec3_contributions(clips: &[toml::Value], time: f32) -> Vec<(Vec3, f32)> {
    timeline_active_clips(clips, time, timeline_parse_vec3_clip)
        .into_iter()
        .map(|(clip, weight)| {
            let local = timeline_clip_local_time(clip.start, clip.duration, clip.speed, time);
            (clip.curve.sample(local), weight)
        })
        .collect()
}

/// The `(sampled value, blend weight)` contributions a quaternion (rotation)
/// track posts at `time`. See [`timeline_vec3_contributions`].
#[cfg(feature = "editor-package-acacia-timeline")]
fn timeline_quat_contributions(clips: &[toml::Value], time: f32) -> Vec<(Quat, f32)> {
    timeline_active_clips(clips, time, timeline_parse_quat_clip)
        .into_iter()
        .map(|(clip, weight)| {
            let local = timeline_clip_local_time(clip.start, clip.duration, clip.speed, time);
            (clip.curve.sample(local), weight)
        })
        .collect()
}

/// Weighted-mean accumulator for Vec3 (position/scale) contributions, mirroring
/// the C# `TimelineBlendCoordinator` Vec3 pool (`Sum(v * w) / Sum(w)`).
#[derive(Default)]
#[cfg(feature = "editor-package-acacia-timeline")]
struct TimelineVec3Pool {
    sum: Vec3,
    total: f32,
}

#[cfg(feature = "editor-package-acacia-timeline")]
impl TimelineVec3Pool {
    fn add(&mut self, value: Vec3, weight: f32) {
        self.sum += value * weight;
        self.total += weight;
    }

    fn value(&self) -> Option<Vec3> {
        (self.total > 0.0).then(|| self.sum / self.total)
    }
}

/// Chained weighted-slerp accumulator for quaternion (rotation) contributions,
/// mirroring the C# `TimelineBlendCoordinator` quaternion pool: each contribution
/// slerps the running result toward it by `w / (accum_w + w)`, in post order.
#[derive(Default)]
#[cfg(feature = "editor-package-acacia-timeline")]
struct TimelineQuatPool {
    accum: Quat,
    total: f32,
    seeded: bool,
}

#[cfg(feature = "editor-package-acacia-timeline")]
impl TimelineQuatPool {
    fn add(&mut self, value: Quat, weight: f32) {
        if !self.seeded {
            self.accum = value;
            self.total = weight;
            self.seeded = true;
        } else {
            let new_total = self.total + weight;
            // `new_total > 0`: weight-0 contributions are dropped upstream.
            self.accum = self.accum.slerp(value, weight / new_total);
            self.total = new_total;
        }
    }

    fn value(&self) -> Option<Quat> {
        self.seeded.then_some(self.accum)
    }
}

/// Find (or create, preserving first-seen order) the per-node pool for `node`.
#[cfg(feature = "editor-package-acacia-timeline")]
fn timeline_pool_for<'pools, P: Default>(
    pools: &'pools mut Vec<(String, P)>,
    node: &str,
) -> &'pools mut P {
    if let Some(index) = pools.iter().position(|(name, _)| name == node) {
        &mut pools[index].1
    } else {
        pools.push((node.to_string(), P::default()));
        &mut pools.last_mut().expect("just pushed").1
    }
}

/// Sample every transform track of a parsed timeline document at `time`, pooling
/// all same-`(node, component)` tracks exactly like the C# runtime's
/// `TimelineBlendCoordinator` -- position/scale take a weighted Vec3 mean, rotation
/// a chained weighted slerp in document (track-then-clip) order -- so two tracks
/// driving the same transform component of one node blend in the preview the way
/// they do at runtime instead of last-write-wins. Yields at most one edit per
/// `(node, component)`. Muted tracks and tracks without a binding are skipped.
#[cfg(feature = "editor-package-acacia-timeline")]
pub(super) fn sample_timeline_table(table: &toml::Table, time: f32) -> Vec<TimelineSampleEdit> {
    let mut edits = Vec::new();
    let Some(tracks) = table.get("tracks").and_then(toml::Value::as_array) else {
        return edits;
    };
    let mut positions: Vec<(String, TimelineVec3Pool)> = Vec::new();
    let mut scales: Vec<(String, TimelineVec3Pool)> = Vec::new();
    let mut rotations: Vec<(String, TimelineQuatPool)> = Vec::new();
    for track_value in tracks {
        let Some(track) = track_value.as_table() else {
            continue;
        };
        if track
            .get("muted")
            .and_then(toml::Value::as_bool)
            .unwrap_or(false)
        {
            continue;
        }
        let Some(node) = track.get("binding").and_then(toml::Value::as_str) else {
            continue;
        };
        let Some(clips) = track.get("clips").and_then(toml::Value::as_array) else {
            continue;
        };
        match track
            .get("type")
            .and_then(toml::Value::as_str)
            .unwrap_or_default()
        {
            "TransformPosition" => {
                let pool = timeline_pool_for(&mut positions, node);
                for (value, weight) in timeline_vec3_contributions(clips, time) {
                    pool.add(value, weight);
                }
            }
            "TransformScale" => {
                let pool = timeline_pool_for(&mut scales, node);
                for (value, weight) in timeline_vec3_contributions(clips, time) {
                    pool.add(value, weight);
                }
            }
            "TransformRotation" => {
                let pool = timeline_pool_for(&mut rotations, node);
                for (value, weight) in timeline_quat_contributions(clips, time) {
                    pool.add(value, weight);
                }
            }
            _ => {}
        }
    }
    for (node, pool) in positions {
        if let Some(value) = pool.value() {
            edits.push(TimelineSampleEdit {
                node,
                value: TimelineSampleValue::Position(value.to_array()),
            });
        }
    }
    for (node, pool) in scales {
        if let Some(value) = pool.value() {
            edits.push(TimelineSampleEdit {
                node,
                value: TimelineSampleValue::Scale(value.to_array()),
            });
        }
    }
    for (node, pool) in rotations {
        if let Some(value) = pool.value() {
            edits.push(TimelineSampleEdit {
                node,
                value: TimelineSampleValue::Rotation(value.to_array()),
            });
        }
    }
    edits
}

/// Sample the currently selected timeline asset at scrub time `time` (seconds),
/// returning the transform edits its tracks drive. Returns an empty vector when
/// the selection is not a timeline `.acaciadata` or cannot be read. Read-only:
/// it never mutates the editor state or the asset file.
#[cfg(feature = "editor-package-acacia-timeline")]
pub(crate) fn sample_selected_timeline(state: &EditorState, time: f32) -> Vec<TimelineSampleEdit> {
    let Some(asset) = state.selected_asset() else {
        return Vec::new();
    };
    let Ok(project_dir) = open_project_dir_from_state(state) else {
        return Vec::new();
    };
    let Some((type_header, table)) = read_data_document(&project_dir, &asset.path) else {
        return Vec::new();
    };
    if !is_timeline_type(&type_header) {
        return Vec::new();
    }
    sample_timeline_table(&table, time)
}

/// Fold sampled timeline values onto an authoring scene so the viewport can show
/// the scrubbed pose without mutating editor state. Each edit patches only its
/// own transform component (a position track leaves rotation/scale alone), so two
/// tracks driving different components of the same node compose; same-component
/// tracks are already weight-blended into one edit upstream by
/// [`sample_timeline_table`], so each `(node, component)` is patched once. Mirrors
/// the unique-name safety of
/// [`crate::host::overlay_live_transforms`]: a value is only applied to a node
/// whose name is unique in the scene AND that already carries a `transform_3d`
/// table, so an ambiguous binding never moves the wrong node and a 3D table is
/// never forced onto a general/2D node.
#[cfg(feature = "editor-package-acacia-timeline")]
pub(crate) fn apply_timeline_sample(scene: &mut NodeFile, edits: &[TimelineSampleEdit]) {
    if edits.is_empty() {
        return;
    }
    let mut name_counts: HashMap<&str, usize> = HashMap::new();
    for node in &scene.nodes {
        *name_counts.entry(node.name.as_str()).or_insert(0) += 1;
    }
    // Owned copy so the count lookup does not borrow `scene` across the mutation.
    let unique: HashMap<String, ()> = name_counts
        .iter()
        .filter(|(_, count)| **count == 1)
        .map(|(name, _)| ((*name).to_string(), ()))
        .collect();
    for node in &mut scene.nodes {
        if !unique.contains_key(node.name.as_str()) {
            continue;
        }
        let Some(transform) = node.transform_3d.as_mut() else {
            continue;
        };
        for edit in edits {
            if edit.node != node.name {
                continue;
            }
            match &edit.value {
                TimelineSampleValue::Position(position) => transform.position = *position,
                TimelineSampleValue::Rotation(rotation) => transform.rotation = *rotation,
                TimelineSampleValue::Scale(scale) => transform.scale = *scale,
            }
        }
    }
}
