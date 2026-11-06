use std::path::PathBuf;

use acacia_asset::{ProjectImportStore, ProjectImportWrite};
use acacia_core::AssetId;
use acacia_import::ProjectImportService;

use crate::state::EditorState;

use super::super::asset_field_edit::read_data_type_header;
use super::super::is_timeline_type;
use super::super::paths::{
    open_project_dir_from_state, parse_asset_id, source_path_from_registry_path,
    write_project_file_atomically,
};
use super::super::{
    AssetFileRewrite, AssetFilesystemOperation, AssetLifecycleScan, EditorProjectError,
    ProjectImportOptions, asset_entries_from_store, begin_journaled_asset_write,
    committed_generation, import_project_file, resolve_asset_source_file,
};

pub(in crate::project) struct TimelineFieldEdit<'a> {
    pub(in crate::project) service: &'a ProjectImportService,
    pub(in crate::project) state: &'a mut EditorState,
    pub(in crate::project) project_dir: PathBuf,
    pub(in crate::project) write: ProjectImportWrite,
    pub(in crate::project) before_generation_sha256: acacia_asset::Sha256Digest,
    pub(in crate::project) id: AssetId,
    pub(in crate::project) asset_id: &'a str,
    pub(in crate::project) source_file: PathBuf,
    pub(in crate::project) field_key: &'a str,
    pub(in crate::project) value: &'a str,
}

pub(in crate::project) fn set_project_timeline_field_journaled(
    edit: TimelineFieldEdit<'_>,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let TimelineFieldEdit {
        service,
        state,
        project_dir,
        write,
        before_generation_sha256,
        id,
        asset_id,
        source_file,
        field_key,
        value,
    } = edit;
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

    // `duration` is a top-level key of the `.acaciadata` timeline envelope
    // beside the `type` header. `toml_edit` preserves comments, ordering, and
    // untouched keys.
    document["duration"] = toml_edit::value(duration);

    let after_bytes = document.to_string().into_bytes();
    if after_bytes == before_bytes {
        return Ok(AssetFilesystemOperation {
            transaction_id: crate::EditorTransactionId::new(),
            label: format!("Edit timeline {asset_id}.{field_key}"),
            project_dir,
            before_generation_sha256: before_generation_sha256.clone(),
            after_generation_sha256: before_generation_sha256,
            moves: Vec::new(),
            rewrites: Vec::new(),
        });
    }

    write_project_file_atomically(&source_file, &after_bytes)?;
    drop(write);
    // Capture the generation for these bytes before a watcher can replay the write.
    // Keep failed source edits undoable, as with other authored data assets.
    if let Err(error) = import_project_file(service, &source_file, ProjectImportOptions::new(true))
    {
        state.report_warn(format!("Timeline import failed: {error}"), "assets");
    }
    let store = ProjectImportStore::open(&project_dir)?;
    let after_generation_sha256 = committed_generation(&store)?;
    let transaction_id = state.record_asset_filesystem_edit(
        format!("Edit timeline {asset_id}.{field_key}"),
        asset_entries_from_store(service, &project_dir, &store, AssetLifecycleScan::Fast)?,
    );
    state.report_info(format!("Edited timeline {asset_id}.{field_key}."), "assets");

    Ok(AssetFilesystemOperation {
        transaction_id,
        label: format!("Edit timeline {asset_id}.{field_key}"),
        project_dir,
        before_generation_sha256,
        after_generation_sha256,
        moves: Vec::new(),
        rewrites: vec![AssetFileRewrite {
            file: source_file.clone(),
            reimport_file: source_file,
            asset_id: id,
            before_bytes,
            after_bytes,
        }],
    })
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
pub(super) fn timeline_find_track(
    tracks: &toml_edit::ArrayOfTables,
    track_id: &str,
) -> Option<usize> {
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
/// `toml_edit`, runs `mutate`, then writes it atomically and journals the rewrite
/// for undo/redo exactly like the duration edit. A `mutate` that leaves the
/// bytes unchanged yields a no-effect operation.
pub(super) fn edit_timeline_document_journaled(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
    label: String,
    mutate: impl FnOnce(&mut toml_edit::DocumentMut) -> Result<(), EditorProjectError>,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let (write, before_generation_sha256) = begin_journaled_asset_write(&project_dir)?;
    let id = parse_asset_id(asset_id)?;
    let entry = write
        .registry()
        .lookup(id)
        .ok_or_else(|| EditorProjectError::AssetNotFound(asset_id.to_string()))?;

    let source_path = source_path_from_registry_path(entry.path());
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
    if after_bytes == before_bytes {
        return Ok(AssetFilesystemOperation {
            transaction_id: crate::EditorTransactionId::new(),
            label,
            project_dir,
            before_generation_sha256: before_generation_sha256.clone(),
            after_generation_sha256: before_generation_sha256,
            moves: Vec::new(),
            rewrites: Vec::new(),
        });
    }

    write_project_file_atomically(&source_file, &after_bytes)?;
    drop(write);
    if let Err(error) = import_project_file(service, &source_file, ProjectImportOptions::new(true))
    {
        state.report_warn(format!("Timeline import failed: {error}"), "assets");
    }
    let store = ProjectImportStore::open(&project_dir)?;
    let after_generation_sha256 = committed_generation(&store)?;
    let transaction_id = state.record_asset_filesystem_edit(
        label.clone(),
        asset_entries_from_store(service, &project_dir, &store, AssetLifecycleScan::Fast)?,
    );
    state.report_info(format!("{label}."), "timeline");

    Ok(AssetFilesystemOperation {
        transaction_id,
        label,
        project_dir,
        before_generation_sha256,
        after_generation_sha256,
        moves: Vec::new(),
        rewrites: vec![AssetFileRewrite {
            file: source_file.clone(),
            reimport_file: source_file,
            asset_id: id,
            before_bytes,
            after_bytes,
        }],
    })
}
