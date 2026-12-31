use acacia_editor::project::{AssetDocument, AssetFilesystemOperation, EditorProjectError, is_timeline_type};
use acacia_editor::state::EditorState;
use acacia_import::ProjectImportService;

use super::descriptor::{timeline_edit_clip_in, timeline_parse_clip_field_key};
use super::schema::{RetiredTrackSite, format_retired_track_diagnostic, is_retired_track_type};

fn reject_retired_tracks(asset_label: &str, document: &toml_edit::DocumentMut) -> Result<(), EditorProjectError> {
    let Some(tracks) = document.get("tracks").and_then(toml_edit::Item::as_array_of_tables) else {
        return Ok(());
    };
    let mut retired = Vec::new();
    for (track_index, track) in tracks.iter().enumerate() {
        let track_type = track.get("type").and_then(toml_edit::Item::as_str).unwrap_or_default();
        if !is_retired_track_type(track_type) {
            continue;
        }
        let track_id = track
            .get("id")
            .and_then(toml_edit::Item::as_str)
            .map(str::trim)
            .filter(|id| !id.is_empty());
        let clips = track
            .get("clips")
            .and_then(toml_edit::Item::as_array_of_tables)
            .map(|items| {
                items
                    .iter()
                    .enumerate()
                    .map(|(clip_index, clip)| {
                        let clip_id = clip
                            .get("id")
                            .and_then(toml_edit::Item::as_str)
                            .map(str::trim)
                            .filter(|id| !id.is_empty());
                        (clip_index, clip_id)
                    })
                    .collect()
            })
            .unwrap_or_default();
        retired.push(RetiredTrackSite {
            index: track_index,
            id: track_id,
            clips,
        });
    }
    if let Some(diagnostic) = format_retired_track_diagnostic(asset_label, &retired) {
        return Err(EditorProjectError::InvalidTimelineEdit(diagnostic));
    }
    Ok(())
}

/// Set the timeline field `field_key` of the opened timeline `document`: its
/// `duration`, or a payload field of one clip, which that clip's descriptor edits.
pub(in crate::project) fn set_project_timeline_field_journaled(
    service: &ProjectImportService,
    state: &mut EditorState,
    document: AssetDocument,
    asset_id: &str,
    field_key: &str,
    value: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    if let Some((track, clip, field)) = timeline_parse_clip_field_key(field_key) {
        return document.edit(service, state, format!("Edit timeline clip {clip}"), None, |document| {
            reject_retired_tracks(asset_id, document)?;
            timeline_edit_clip_in(document, asset_id, track, clip, field, value)
        });
    }
    if field_key != "duration" {
        return Err(EditorProjectError::UnknownTimelineField(field_key.to_string()));
    }
    let duration = value
        .trim()
        .parse::<f64>()
        .map_err(|err| EditorProjectError::InvalidTimelineFieldValue {
            field: field_key.to_string(),
            message: err.to_string(),
        })?;
    if !duration.is_finite() || duration < 0.0 {
        return Err(EditorProjectError::InvalidTimelineFieldValue {
            field: field_key.to_string(),
            message: "duration must be a finite non-negative number".to_string(),
        });
    }
    // `duration` is a top-level key of the `.acaciadata` timeline envelope
    // beside the `type` header.
    document.edit(
        service,
        state,
        format!("Edit timeline {asset_id}.{field_key}"),
        None,
        |document| {
            reject_retired_tracks(asset_id, document)?;
            document["duration"] = toml_edit::value(duration);
            Ok(())
        },
    )
}

/// Generate a stable, unique id for a freshly authored timeline track, clip, or
/// marker. The short uuid suffix keeps the id readable in the source document
/// while guaranteeing it never collides with an existing entry.
pub(super) fn timeline_generate_id(prefix: &str) -> String {
    let uuid = uuid::Uuid::new_v4().simple().to_string();
    format!("{prefix}-{}", &uuid[..8])
}

/// Validate a timeline time value (a clip start or marker time): finite and
/// non-negative. Returns the value as the `f64` the document stores.
pub(super) fn timeline_time_value(value: f64, field: &str) -> Result<f64, EditorProjectError> {
    if !value.is_finite() || value < 0.0 {
        return Err(EditorProjectError::InvalidTimelineEdit(format!(
            "{field} must be a finite, non-negative number"
        )));
    }
    Ok(value)
}

/// Validate a clip duration: finite and strictly positive (a zero-length clip
/// occupies no time on its lane).
pub(super) fn timeline_duration_value(value: f64) -> Result<f64, EditorProjectError> {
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
/// A created/upgraded collection is re-inserted at the end of `table`: TOML
/// requires `[[key]]` sections to follow every scalar/inline key at their level,
/// so leaving the key in place would let inline keys written after it be
/// captured into the array's tables on the next parse.
pub(super) fn timeline_array_of_tables<'a>(
    table: &'a mut toml_edit::Table,
    key: &str,
) -> Result<&'a mut toml_edit::ArrayOfTables, EditorProjectError> {
    let needs_create = match table.get(key) {
        None => true,
        Some(item) => item.as_array().is_some_and(toml_edit::Array::is_empty),
    };
    if needs_create {
        table.remove(key);
        table.insert(key, toml_edit::Item::ArrayOfTables(toml_edit::ArrayOfTables::new()));
    }
    table
        .get_mut(key)
        .and_then(toml_edit::Item::as_array_of_tables_mut)
        .ok_or_else(|| EditorProjectError::InvalidTimelineEdit(format!("'{key}' is not an array of tables")))
}

/// Position of the `[[tracks]]` entry whose `id` matches `track_id`.
pub(super) fn timeline_find_track(tracks: &toml_edit::ArrayOfTables, track_id: &str) -> Option<usize> {
    tracks
        .iter()
        .position(|track| track.get("id").and_then(toml_edit::Item::as_str) == Some(track_id))
}

/// Locate the clip table `clip_id` on track `track_id` and hand it to `edit` for
/// in-place mutation. Missing track or clip is a typed error; nothing is written
/// unless `edit` mutates the document.
pub(super) fn timeline_with_clip(
    document: &mut toml_edit::DocumentMut,
    asset: &str,
    track_id: &str,
    clip_id: &str,
    edit: impl FnOnce(&mut toml_edit::Table),
) -> Result<(), EditorProjectError> {
    let (_, clip) = timeline_find_clip_mut(document, asset, track_id, clip_id)?;
    edit(clip);
    Ok(())
}

/// The clip table `clip_id` on track `track_id`, and that track's type.
pub(super) fn timeline_find_clip_mut<'a>(
    document: &'a mut toml_edit::DocumentMut,
    asset: &str,
    track_id: &str,
    clip_id: &str,
) -> Result<(String, &'a mut toml_edit::Table), EditorProjectError> {
    let tracks = timeline_array_of_tables(document.as_table_mut(), "tracks")?;
    let track_index =
        timeline_find_track(tracks, track_id).ok_or_else(|| EditorProjectError::TimelineTrackNotFound {
            asset: asset.to_string(),
            track: track_id.to_string(),
        })?;
    let track = tracks.get_mut(track_index).expect("track index in range");
    let track_type = track
        .get("type")
        .and_then(toml_edit::Item::as_str)
        .unwrap_or_default()
        .to_string();
    let clips = timeline_array_of_tables(track, "clips")?;
    let clip_index = clips
        .iter()
        .position(|clip| clip.get("id").and_then(toml_edit::Item::as_str) == Some(clip_id))
        .ok_or_else(|| EditorProjectError::TimelineClipNotFound {
            asset: asset.to_string(),
            track: track_id.to_string(),
            clip: clip_id.to_string(),
        })?;
    Ok((track_type, clips.get_mut(clip_index).expect("clip index in range")))
}

/// Shared engine for the timeline structural-edit commands: open the
/// `type = "acacia.timeline.timeline"` asset `asset_id` and journal what `mutate` does to it.
pub(super) fn edit_timeline_document_journaled(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
    label: String,
    mutate: impl FnOnce(&mut toml_edit::DocumentMut) -> Result<(), EditorProjectError>,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let document = AssetDocument::open(state, asset_id)?;
    if !document.type_header().is_some_and(|header| is_timeline_type(&header)) {
        return Err(EditorProjectError::NotEditableDataAsset(asset_id.to_string()));
    }
    let asset_label = asset_id.to_string();
    document.edit(service, state, label, None, move |document| {
        reject_retired_tracks(&asset_label, document)?;
        mutate(document)
    })
}
