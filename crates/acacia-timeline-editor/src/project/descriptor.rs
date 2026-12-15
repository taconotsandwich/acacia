use std::fmt;
use std::sync::{Arc, PoisonError, RwLock};

use acacia_editor::project::{AssetFilesystemOperation, EditorProjectError};
use acacia_editor::state::{EditorState, InspectorField};
use acacia_import::ProjectImportService;

use super::document::{
    edit_timeline_document_journaled, timeline_array_of_tables, timeline_find_track, timeline_with_clip,
};
use super::schema::{BUILTIN_TRACK_TYPES, is_retired_track_type, track_schema};

/// Failure creating or editing a clip through a [`TimelineTrackDescriptor`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TimelineTrackError {
    UnknownField {
        field: String,
    },
    InvalidFieldValue {
        field: String,
        value: String,
        reason: String,
    },
    Refused(String),
}

impl fmt::Display for TimelineTrackError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownField { field } => write!(f, "no field '{field}'"),
            Self::InvalidFieldValue { reason, .. } => write!(f, "{reason}"),
            Self::Refused(message) => write!(f, "{message}"),
        }
    }
}

impl std::error::Error for TimelineTrackError {}
/// What a kind of track adds to the timeline. The document, the ruler,
/// selection, move and trim gestures, markers and history hold for any track, so
/// a descriptor supplies only what a clip of its track carries.
pub trait TimelineTrackDescriptor: Send + Sync {
    /// The track `type` this describes, as the document spells it.
    fn type_name(&self) -> &str;
    /// The keys a new clip starts with besides its `id` and timing. The strict
    /// runtime loader rejects a clip with no payload, so this may not be empty.
    fn new_clip(&self, context: &TimelineClipContext<'_>) -> Result<toml_edit::Table, TimelineTrackError>;
    /// Change one field of a clip's payload. A refusal leaves the document as
    /// it was, and so does an edit that reaches the clip's `id` or timing.
    fn edit_clip(&self, clip: &mut toml_edit::Table, field: &str, value: &str) -> Result<(), TimelineTrackError>;
    /// The payload a clip shows. Its lane is labelled with the first row's value
    /// and the inspector lists every row under the clip; a row's `field_key` is
    /// the `field` an edit of it hands [`Self::edit_clip`]. By default a track
    /// shows no payload, and its clips show their id and timing like any other.
    fn clip_fields(&self, _clip: &acacia_binary::Table) -> Vec<InspectorField> {
        Vec::new()
    }
    /// What a clip plays `local_time` seconds in, for a scrub over it. By default
    /// a track does not preview: the playhead moves over its clips and nothing
    /// samples. A sampled value reaches the caller as
    /// [`acacia_editor::state::TimelineSampleValue::Track`], and it moves no transform.
    fn sample_clip(&self, _clip: &acacia_binary::Table, _local_time: f32) -> Option<String> {
        None
    }
}

/// What a new clip is created for.
pub struct TimelineClipContext<'a> {
    /// The binding slot of the clip's track.
    pub binding: Option<&'a str>,
    pub duration: f64,
}

/// The keys of a clip that belong to the timeline, not to its track.
const TIMELINE_CLIP_KEYS: [&str; 3] = ["id", "start", "duration"];

static TIMELINE_TRACKS: RwLock<Vec<Arc<dyn TimelineTrackDescriptor>>> = RwLock::new(Vec::new());

/// Teach the timeline a track `type`, or take over a built-in one. A descriptor
/// then makes its clips and their payload, and the built-in schema still gives
/// the timing every clip has. A keyed track is refused: its clips are keys, which
/// only the timeline edits. A type has one descriptor.
pub fn register_timeline_track(descriptor: Arc<dyn TimelineTrackDescriptor>) -> Result<(), EditorProjectError> {
    let type_name = descriptor.type_name();
    let keyed = BUILTIN_TRACK_TYPES.contains(&type_name) && track_schema(type_name).curve;
    if type_name.trim().is_empty() || keyed || is_retired_track_type(type_name) {
        return Err(EditorProjectError::InvalidTimelineEdit(format!(
            "cannot register a track descriptor for type '{type_name}'"
        )));
    }
    let mut tracks = TIMELINE_TRACKS.write().unwrap_or_else(PoisonError::into_inner);
    if tracks.iter().any(|track| track.type_name() == type_name) {
        return Err(EditorProjectError::InvalidTimelineEdit(format!(
            "track type '{type_name}' already has a descriptor"
        )));
    }
    tracks.push(descriptor);
    Ok(())
}

pub(super) fn timeline_track_descriptor(type_name: &str) -> Option<Arc<dyn TimelineTrackDescriptor>> {
    TIMELINE_TRACKS
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .find(|track| track.type_name() == type_name)
        .cloned()
}

pub(crate) fn timeline_track_is_registered(type_name: &str) -> bool {
    timeline_track_descriptor(type_name).is_some()
}

/// The track types a new track can be: the built-in tracks, then each registered
/// type that is not one of them, in the order it was registered.
pub fn timeline_track_types() -> Vec<String> {
    let tracks = TIMELINE_TRACKS.read().unwrap_or_else(PoisonError::into_inner);
    let registered = tracks
        .iter()
        .map(|track| track.type_name())
        .filter(|type_name| !BUILTIN_TRACK_TYPES.contains(type_name));
    BUILTIN_TRACK_TYPES
        .iter()
        .copied()
        .chain(registered)
        .map(str::to_string)
        .collect()
}

/// The inspector key of one payload field of a clip, which carries the track and
/// clip so that a row's commit needs no selection to find its way back.
pub(super) fn timeline_clip_field_key(track: &str, clip: &str, field: &str) -> String {
    format!("tracks[{track}].clips[{clip}].{field}")
}

/// The track, clip and field a [`timeline_clip_field_key`] names.
pub(super) fn timeline_parse_clip_field_key(key: &str) -> Option<(&str, &str, &str)> {
    let (track, rest) = key.strip_prefix("tracks[")?.split_once("].clips[")?;
    let (clip, field) = rest.rsplit_once("].")?;
    Some((track, clip, field))
}

/// Fill a new clip on a track with its descriptor's payload. A descriptor that
/// gives none is refused rather than given a payload-less clip the strict runtime
/// loader would reject.
pub(super) fn timeline_apply_descriptor_payload(
    clip: &mut toml_edit::Table,
    track_type: &str,
    binding: Option<&str>,
    duration: f64,
) -> Result<(), EditorProjectError> {
    let refused = |reason: String| {
        EditorProjectError::InvalidTimelineEdit(format!("cannot author a clip on track type '{track_type}': {reason}"))
    };
    let descriptor =
        timeline_track_descriptor(track_type).ok_or_else(|| refused("no descriptor is registered for it".into()))?;
    let payload = descriptor
        .new_clip(&TimelineClipContext { binding, duration })
        .map_err(|error| refused(error.to_string()))?;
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
pub fn timeline_edit_clip_payload(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
    track_id: &str,
    clip_id: &str,
    field: &str,
    value: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    edit_timeline_document_journaled(
        service,
        state,
        asset_id,
        format!("Edit timeline clip {clip_id}"),
        |document| timeline_edit_clip_in(document, asset_id, track_id, clip_id, field, value),
    )
}

/// Make that change in a timeline document already open for the edit.
pub(super) fn timeline_edit_clip_in(
    document: &mut toml_edit::DocumentMut,
    asset_id: &str,
    track_id: &str,
    clip_id: &str,
    field: &str,
    value: &str,
) -> Result<(), EditorProjectError> {
    let tracks = timeline_array_of_tables(document.as_table_mut(), "tracks")?;
    let track_type = timeline_find_track(tracks, track_id)
        .and_then(|index| tracks.get(index))
        .and_then(|track| track.get("type"))
        .and_then(toml_edit::Item::as_str)
        .unwrap_or_default()
        .to_string();
    let refused = |reason: String| {
        EditorProjectError::InvalidTimelineEdit(format!(
            "cannot edit clip '{clip_id}' on track type '{track_type}': {reason}"
        ))
    };
    let descriptor = timeline_track_descriptor(&track_type);
    let mut edited = Ok(());
    timeline_with_clip(document, asset_id, track_id, clip_id, |clip| {
        edited = match &descriptor {
            None => Err("no descriptor is registered for it".to_string()),
            Some(descriptor) => {
                let timing = timeline_clip_timing(clip);
                descriptor
                    .edit_clip(clip, field, value)
                    .map_err(|error| error.to_string())
                    .and_then(|()| {
                        (timeline_clip_timing(clip) == timing)
                            .then_some(())
                            .ok_or_else(|| "its descriptor changed the clip's id or timing".to_string())
                    })
            }
        };
    })?;
    edited.map_err(refused)
}

fn timeline_clip_timing(clip: &toml_edit::Table) -> [Option<String>; 3] {
    TIMELINE_CLIP_KEYS.map(|key| clip.get(key).map(ToString::to_string))
}
