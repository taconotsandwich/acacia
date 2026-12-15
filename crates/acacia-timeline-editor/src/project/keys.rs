use acacia_editor::project::{AssetFilesystemOperation, CurveKeyEdit, CurveRules, EditorProjectError, apply_key_edit};
use acacia_editor::state::EditorState;
use acacia_import::ProjectImportService;

use super::document::{edit_timeline_document_journaled, timeline_find_clip_mut};
use super::schema::track_schema;

/// Key times are in clip-local time, which runs at the clip's speed.
pub(super) fn clip_local_length(clip: &toml_edit::Table) -> f64 {
    let number = |key: &str, absent: f64| {
        clip.get(key)
            .and_then(toml_edit::Item::as_value)
            .and_then(|value| {
                value
                    .as_float()
                    .or_else(|| value.as_integer().map(|value| value as f64))
            })
            .unwrap_or(absent)
    };
    number("duration", 0.0) * number("speed", 1.0)
}

/// Edit one key of a clip, or its interpolation. Returns the index of the key
/// the edit left selected.
pub fn timeline_edit_key(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
    track_id: &str,
    clip_id: &str,
    edit: &CurveKeyEdit,
) -> Result<(AssetFilesystemOperation, usize), EditorProjectError> {
    let mut selected = 0;
    let asset = asset_id.to_string();
    let operation = edit_timeline_document_journaled(
        service,
        state,
        asset_id,
        format!("Edit timeline keys of {clip_id}"),
        |document| {
            let (track_type, clip) = timeline_find_clip_mut(document, &asset, track_id, clip_id)?;
            let schema = track_schema(&track_type);
            if !schema.curve {
                return Err(EditorProjectError::InvalidTimelineEdit(format!(
                    "a {track_type} clip holds no keys"
                )));
            }
            let rules = CurveRules {
                kind: schema.kind,
                limit: clip_local_length(clip),
                minimum: 0,
            };
            selected = apply_key_edit(clip, &rules, edit)
                .map_err(|error| EditorProjectError::InvalidTimelineEdit(error.to_string()))?;
            Ok(())
        },
    )?;
    Ok((operation, selected))
}
