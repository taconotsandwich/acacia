#[cfg(feature = "editor-package-acacia-timeline")]
use std::sync::{Arc, PoisonError, RwLock};

#[cfg(feature = "editor-package-acacia-timeline")]
use crate::state::EditorState;
#[cfg(feature = "editor-package-acacia-timeline")]
use acacia_import::ProjectImportService;

use super::paths::open_project_dir_from_state;
use super::{
    AssetFilesystemOperation, EditorProjectError, TIMELINE_DATA_TYPE, import_project_asset,
    normalize_asset_stem,
};

/// The timeline document schema id the C# `TimelineTomlLoader` requires
/// (`schema = "acacia.timeline.v1"`); mirrors `TimelineAsset.V1Schema`. Written
/// on creation so an editor-authored timeline loads through the strict runtime
/// loader without a separate migration step.
#[cfg(feature = "editor-package-acacia-timeline")]
const TIMELINE_SCHEMA_V1: &str = "acacia.timeline.v1";

#[cfg(feature = "editor-package-acacia-timeline")]
#[path = "timeline/defaults.rs"]
mod defaults;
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
use defaults::{
    timeline_apply_default_keyframes, timeline_default_binding_target,
    timeline_ensure_binding_slot, timeline_scene_transforms,
};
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

/// What a kind of track adds to the timeline. The document, the ruler,
/// selection, move and trim gestures, markers and history hold for any track, so
/// a descriptor supplies only what a clip of its track carries.
#[cfg(feature = "editor-package-acacia-timeline")]
#[cfg_attr(not(test), allow(dead_code))]
pub trait TimelineTrackDescriptor: Send + Sync {
    /// The track `type` this describes, as the document spells it.
    fn type_name(&self) -> &str;
    /// The keys a new clip starts with besides its `id` and timing. The strict
    /// runtime loader rejects a clip with no payload, so this may not be empty.
    fn new_clip(&self, context: &TimelineClipContext<'_>) -> Result<toml_edit::Table, String>;
    /// Change one field of a clip's payload. A refusal leaves the document as
    /// it was, and so does an edit that reaches the clip's `id` or timing.
    fn edit_clip(
        &self,
        clip: &mut toml_edit::Table,
        field: &str,
        value: &str,
    ) -> Result<(), String>;
}

/// What a new clip is created for.
#[cfg(feature = "editor-package-acacia-timeline")]
#[cfg_attr(not(test), allow(dead_code))]
pub struct TimelineClipContext<'a> {
    /// The binding slot of the clip's track.
    pub binding: Option<&'a str>,
    pub duration: f64,
}

#[cfg(feature = "editor-package-acacia-timeline")]
const TIMELINE_TRANSFORM_TRACKS: [&str; 3] =
    ["TransformPosition", "TransformScale", "TransformRotation"];

/// The keys of a clip that belong to the timeline, not to its track.
#[cfg(feature = "editor-package-acacia-timeline")]
const TIMELINE_CLIP_KEYS: [&str; 3] = ["id", "start", "duration"];

#[cfg(feature = "editor-package-acacia-timeline")]
static TIMELINE_TRACKS: RwLock<Vec<Arc<dyn TimelineTrackDescriptor>>> = RwLock::new(Vec::new());

/// Teach the timeline a track `type`. The transform tracks are built in, and a
/// type has one descriptor.
#[cfg(feature = "editor-package-acacia-timeline")]
#[cfg_attr(not(test), allow(dead_code))]
pub fn register_timeline_track(
    descriptor: Arc<dyn TimelineTrackDescriptor>,
) -> Result<(), EditorProjectError> {
    let type_name = descriptor.type_name();
    if type_name.trim().is_empty() || TIMELINE_TRANSFORM_TRACKS.contains(&type_name) {
        return Err(EditorProjectError::InvalidTimelineEdit(format!(
            "cannot register a track descriptor for type '{type_name}'"
        )));
    }
    let mut tracks = TIMELINE_TRACKS
        .write()
        .unwrap_or_else(PoisonError::into_inner);
    if tracks.iter().any(|track| track.type_name() == type_name) {
        return Err(EditorProjectError::InvalidTimelineEdit(format!(
            "track type '{type_name}' already has a descriptor"
        )));
    }
    tracks.push(descriptor);
    Ok(())
}

#[cfg(feature = "editor-package-acacia-timeline")]
fn timeline_track_descriptor(type_name: &str) -> Option<Arc<dyn TimelineTrackDescriptor>> {
    TIMELINE_TRACKS
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .find(|track| track.type_name() == type_name)
        .cloned()
}

/// Fill a new clip on a track with a descriptor. A track without one is refused
/// rather than given a payload-less clip the strict runtime loader would reject.
#[cfg(feature = "editor-package-acacia-timeline")]
fn timeline_apply_descriptor_payload(
    clip: &mut toml_edit::Table,
    track_type: &str,
    binding: Option<&str>,
    duration: f64,
) -> Result<(), EditorProjectError> {
    let refused = |reason: String| {
        EditorProjectError::InvalidTimelineEdit(format!(
            "cannot author a clip on track type '{track_type}': {reason}"
        ))
    };
    let descriptor = timeline_track_descriptor(track_type).ok_or_else(|| {
        refused("it is not a transform track and no descriptor is registered for it".into())
    })?;
    let payload = descriptor
        .new_clip(&TimelineClipContext { binding, duration })
        .map_err(&refused)?;
    if payload.is_empty() {
        return Err(refused("its descriptor gave the clip no payload".into()));
    }
    for (key, item) in payload.iter() {
        if TIMELINE_CLIP_KEYS.contains(&key) {
            return Err(refused(format!("its descriptor wrote the clip's '{key}'")));
        }
        clip[key] = item.clone();
    }
    Ok(())
}

/// Change one field of a clip's payload through its track's descriptor.
#[cfg(feature = "editor-package-acacia-timeline")]
#[cfg_attr(not(test), allow(dead_code))]
pub fn timeline_edit_clip_payload(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
    track_id: &str,
    clip_id: &str,
    field: &str,
    value: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let asset = asset_id.to_string();
    let track_key = track_id.to_string();
    let clip_key = clip_id.to_string();
    edit_timeline_document_journaled(
        service,
        state,
        asset_id,
        format!("Edit timeline clip {clip_id}"),
        move |document| {
            let tracks = timeline_array_of_tables(document.as_table_mut(), "tracks")?;
            let track_type = timeline_find_track(tracks, &track_key)
                .and_then(|index| tracks.get(index))
                .and_then(|track| track.get("type"))
                .and_then(toml_edit::Item::as_str)
                .unwrap_or_default()
                .to_string();
            let refused = |reason: String| {
                EditorProjectError::InvalidTimelineEdit(format!(
                    "cannot edit clip '{clip_key}' on track type '{track_type}': {reason}"
                ))
            };
            let descriptor = timeline_track_descriptor(&track_type);
            let mut edited = Ok(());
            timeline_with_clip(document, &asset, &track_key, &clip_key, |clip| {
                edited = match &descriptor {
                    None => Err("no descriptor is registered for it".to_string()),
                    Some(descriptor) => {
                        let timing = timeline_clip_timing(clip);
                        descriptor.edit_clip(clip, field, value).and_then(|()| {
                            (timeline_clip_timing(clip) == timing)
                                .then_some(())
                                .ok_or_else(|| {
                                    "its descriptor changed the clip's id or timing".to_string()
                                })
                        })
                    }
                };
            })?;
            edited.map_err(refused)
        },
    )
}

#[cfg(feature = "editor-package-acacia-timeline")]
#[cfg_attr(not(test), allow(dead_code))]
fn timeline_clip_timing(clip: &toml_edit::Table) -> [Option<String>; 3] {
    TIMELINE_CLIP_KEYS.map(|key| clip.get(key).map(ToString::to_string))
}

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
    service: &ProjectImportService,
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
    if let Err(err) = import_project_asset(service, state, &relative_path, false) {
        let _ = std::fs::remove_file(&timeline_path);
        return Err(err);
    }
    state.report_info(format!("Created timeline {stem}."), "assets");
    Ok(relative_path)
}

/// Append a new `[[tracks]]` lane to a timeline. Returns the rewrite operation
/// and the generated track id so the caller can focus the new lane.
#[cfg(feature = "editor-package-acacia-timeline")]
pub fn timeline_add_track(
    service: &ProjectImportService,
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
        service,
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
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
    track_id: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let asset = asset_id.to_string();
    let track_key = track_id.to_string();
    edit_timeline_document_journaled(
        service,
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
    service: &ProjectImportService,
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
        service,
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
                timeline_apply_descriptor_payload(
                    &mut clip,
                    &track_type,
                    binding.as_deref(),
                    duration,
                )?;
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
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
    track_id: &str,
    clip_id: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let asset = asset_id.to_string();
    let track_key = track_id.to_string();
    let clip_key = clip_id.to_string();
    edit_timeline_document_journaled(
        service,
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
    service: &ProjectImportService,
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
        service,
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
    service: &ProjectImportService,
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
        service,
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

/// Append a `[[markers]]` entry of marker type `type_name` (`Signal` or a
/// registered marker type) to a timeline. The entry carries only the keys the
/// strict runtime loader reads: the authored `id`, `type` and `time`. Returns the
/// rewrite operation and the generated marker id.
#[cfg(feature = "editor-package-acacia-timeline")]
pub fn timeline_add_marker(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
    type_name: &str,
    time: f64,
) -> Result<(AssetFilesystemOperation, String), EditorProjectError> {
    let time = timeline_time_value(time, "marker time")?;
    if type_name.trim().is_empty() {
        return Err(EditorProjectError::InvalidTimelineEdit(
            "marker type must not be empty".to_string(),
        ));
    }
    let marker_id = timeline_generate_id("marker");
    let inserted = marker_id.clone();
    let type_name = type_name.to_string();
    let op = edit_timeline_document_journaled(
        service,
        state,
        asset_id,
        format!("Add timeline marker {marker_id}"),
        move |document| {
            let markers = timeline_array_of_tables(document.as_table_mut(), "markers")?;
            let mut marker = toml_edit::Table::new();
            marker["id"] = toml_edit::value(inserted);
            marker["type"] = toml_edit::value(type_name);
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
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
    marker_id: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let marker_key = marker_id.to_string();
    edit_timeline_document_journaled(
        service,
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

fn timeline_number_f64(value: Option<&acacia_binary::Value>) -> f64 {
    value
        .and_then(acacia_binary::Value::as_float)
        .or_else(|| {
            value
                .and_then(acacia_binary::Value::as_integer)
                .map(|v| v as f64)
        })
        .unwrap_or(0.0)
}

/// `f32` view of [`timeline_number_f64`], for the panel's lane layout (Slint
/// `float` is 32-bit). The inspector formats from the `f64` so the displayed
/// duration always matches the value authored on disk.
fn timeline_number(value: Option<&acacia_binary::Value>) -> f32 {
    timeline_number_f64(value) as f32
}
