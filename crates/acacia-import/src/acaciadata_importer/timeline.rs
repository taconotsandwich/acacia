//! Timelines, whose clips name the sounds and keyframe values the runtime
//! reads as assets.

use acacia_asset::{AssetRegistryError, ImportExecuteRequest, ImportResult};
use acacia_binary::Value;
use acacia_core::AssetId;

use acacia_import_core::source::AcaciaDataSource;
use acacia_import_core::typed::write_typed_acaciadata;
use acacia_import_core::typed_data::{FieldReference, TypedDataImporter, resolved_reference};

pub(super) const TIMELINE_TYPE_NAME: &str = "TimelineAsset";

pub(super) struct TimelineImporter;

impl TypedDataImporter for TimelineImporter {
    fn type_name(&self) -> &'static str {
        TIMELINE_TYPE_NAME
    }

    fn references(
        &self,
        source: AcaciaDataSource<'_>,
    ) -> Result<Vec<FieldReference>, AssetRegistryError> {
        let mut document: Value = source.deserialize()?;
        Ok(references(&mut document)
            .into_iter()
            .map(|reference| FieldReference::new(reference.field, reference.value.clone()))
            .collect())
    }

    fn execute(
        &self,
        request: &ImportExecuteRequest,
        source: AcaciaDataSource<'_>,
    ) -> Result<ImportResult, AssetRegistryError> {
        let mut document: Value = source.deserialize()?;
        for reference in references(&mut document) {
            let asset_id = resolved_reference(request, &reference.field, reference.value)?;
            *reference.value = asset_id.to_string();
        }
        write_typed_acaciadata(request, TIMELINE_TYPE_NAME.to_string(), document)
    }
}

/// An asset reference in a timeline, with the path of the field that holds
/// it.
struct Reference<'a> {
    field: String,
    value: &'a mut String,
}

/// The asset references the runtime reads from a timeline: every non-blank `sound` of an
/// `Audio` track clip, and every keyframe value string that is an asset id or an asset key.
/// Enum member names can be neither, so they pass through. Groups list track ids only, so
/// every clip sits under the top-level `tracks`.
fn references(document: &mut Value) -> Vec<Reference<'_>> {
    let mut references = Vec::new();
    let Some(tracks) = document.get_mut("tracks").and_then(Value::as_array_mut) else {
        return references;
    };
    for (track_index, track) in tracks.iter_mut().enumerate() {
        let audio = track.get("type").and_then(Value::as_str) == Some("Audio");
        let Some(clips) = track.get_mut("clips").and_then(Value::as_array_mut) else {
            continue;
        };
        for (clip_index, clip) in clips.iter_mut().enumerate() {
            let site = format!("tracks[{track_index}].clips[{clip_index}]");
            let Some(fields) = clip.as_table_mut() else {
                continue;
            };
            for (field, value) in fields.iter_mut() {
                match value {
                    Value::String(sound)
                        if audio && field == "sound" && !sound.trim().is_empty() =>
                    {
                        references.push(Reference {
                            field: format!("{site}.sound"),
                            value: sound,
                        });
                    }
                    Value::Array(keyframes) if field == "keyframes" => {
                        for (index, keyframe) in keyframes.iter_mut().enumerate() {
                            let Some(Value::String(text)) = keyframe.get_mut("value") else {
                                continue;
                            };
                            if text.parse::<AssetId>().is_ok() || text.contains("://") {
                                references.push(Reference {
                                    field: format!("{site}.keyframes[{index}].value"),
                                    value: text,
                                });
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    references
}
