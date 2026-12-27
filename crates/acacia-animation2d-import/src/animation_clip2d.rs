//! Typed `.acaciadata` importer for `acacia.animation2d.animationclip2d`.

mod timelines;

use std::sync::Arc;

use acacia_animation_core::engine::animation_tag_new;
use acacia_animation_core::{SyncMarker, TagPayload};
use acacia_animation2d::tracks::{
    ANIMATION_CLIP_2D_FORMAT_VERSION, AnimationClip2D, MAX_CLIP_SYNC_MARKERS_2D, MAX_CLIP_TAGS_2D,
    MAX_CLIP_TIMELINES_2D, StoredAnimationClip2D,
};
use acacia_asset::{AssetRegistryError, ImportExecuteRequest, ImportResult};
use acacia_core::{Asset, AssetId};
use acacia_import_core::source::AcaciaDataSource;
use acacia_import_core::typed::write_single_output;
use acacia_import_core::typed_data::{FieldReference, TypedDataImporter, field_error, resolved_reference};
use serde::Deserialize;

use crate::skin_document::{ensure_finite, resolve_document_name};

use timelines::{Timeline2DDocument, build_timeline};

const ANIMATION_CLIP2D_TYPE_NAME: &str = AnimationClip2D::TYPE_NAME;
const ANIMATION_CLIP2D_SCHEMA: &str = "acacia.animation_clip_2d";

pub(crate) fn animation_clip2d() -> Arc<dyn TypedDataImporter> {
    Arc::new(AnimationClip2DImporter)
}

struct AnimationClip2DImporter;

impl TypedDataImporter for AnimationClip2DImporter {
    fn type_name(&self) -> &'static str {
        ANIMATION_CLIP2D_TYPE_NAME
    }

    fn references(&self, source: AcaciaDataSource<'_>) -> Result<Vec<FieldReference>, AssetRegistryError> {
        let doc: AnimationClip2DDocument = source.deserialize()?;
        let mut refs = Vec::new();
        if let Some(skeleton) = doc.skeleton {
            refs.push(FieldReference::new("skeleton", skeleton));
        }
        Ok(refs)
    }

    fn execute(
        &self,
        request: &ImportExecuteRequest,
        source: AcaciaDataSource<'_>,
    ) -> Result<ImportResult, AssetRegistryError> {
        import_animation_clip2d(request, source)
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct AnimationClip2DDocument {
    #[serde(rename = "type")]
    type_name: String,
    schema: String,
    #[serde(default)]
    version: u32,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    skeleton: Option<String>,
    duration: f32,
    #[serde(default)]
    timelines: Vec<Timeline2DDocument>,
    #[serde(default)]
    tags: Vec<AnimationTag2DDocument>,
    #[serde(default)]
    sync_markers: Vec<SyncMarker2DDocument>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SyncMarker2DDocument {
    name: String,
    time: f32,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AnimationTag2DDocument {
    name: String,
    start_time: f32,
    end_time: f32,
    #[serde(default)]
    payload: Option<TagPayload>,
}

fn import_animation_clip2d(
    ctx: &ImportExecuteRequest,
    source: AcaciaDataSource<'_>,
) -> Result<ImportResult, AssetRegistryError> {
    let file: AnimationClip2DDocument = source.deserialize()?;
    if file.type_name != ANIMATION_CLIP2D_TYPE_NAME {
        return Err(field_error("type", "must be AnimationClip2D"));
    }
    if file.schema != ANIMATION_CLIP2D_SCHEMA {
        return Err(field_error("schema", format!("must be {ANIMATION_CLIP2D_SCHEMA}")));
    }
    if file.version != ANIMATION_CLIP_2D_FORMAT_VERSION {
        return Err(field_error(
            "version",
            format!("must be {ANIMATION_CLIP_2D_FORMAT_VERSION}"),
        ));
    }

    let name = resolve_document_name(file.name, ctx.source_path(), "clip")?;
    let skeleton = match file.skeleton {
        Some(reference) => resolved_reference(ctx, "skeleton", &reference)?,
        None => AssetId::NIL,
    };
    if !file.duration.is_finite() || file.duration < 0.0 {
        return Err(field_error("duration", "must be finite and >= 0"));
    }
    if file.timelines.len() > MAX_CLIP_TIMELINES_2D {
        return Err(field_error(
            "timelines",
            format!(
                "timeline count {} exceeds maximum {MAX_CLIP_TIMELINES_2D}",
                file.timelines.len()
            ),
        ));
    }
    if file.tags.len() > MAX_CLIP_TAGS_2D {
        return Err(field_error(
            "tags",
            format!("tag count {} exceeds maximum {MAX_CLIP_TAGS_2D}", file.tags.len()),
        ));
    }
    if file.sync_markers.len() > MAX_CLIP_SYNC_MARKERS_2D {
        return Err(field_error(
            "sync_markers",
            format!(
                "sync marker count {} exceeds maximum {MAX_CLIP_SYNC_MARKERS_2D}",
                file.sync_markers.len()
            ),
        ));
    }

    let mut timelines = Vec::with_capacity(file.timelines.len());
    for (idx, doc) in file.timelines.into_iter().enumerate() {
        timelines.push(build_timeline(doc, &format!("timelines[{idx}]"), file.duration)?);
    }

    let mut tags = Vec::with_capacity(file.tags.len());
    for (idx, tag) in file.tags.into_iter().enumerate() {
        tags.push(build_tag(tag, &format!("tags[{idx}]"), file.duration)?);
    }

    let mut sync_markers = Vec::with_capacity(file.sync_markers.len());
    for (idx, marker) in file.sync_markers.into_iter().enumerate() {
        let prefix = format!("sync_markers[{idx}]");
        if marker.name.trim().is_empty() {
            return Err(field_error(format!("{prefix}.name"), "must not be empty"));
        }
        let time = ensure_finite(marker.time, &format!("{prefix}.time"))?;
        if time < 0.0 || time > file.duration + 1e-6 {
            return Err(field_error(
                format!("{prefix}.time"),
                format!("must lie within 0..={}s", file.duration),
            ));
        }
        sync_markers.push(SyncMarker {
            name: marker.name,
            time,
        });
    }

    let stored = StoredAnimationClip2D {
        version: ANIMATION_CLIP_2D_FORMAT_VERSION,
        name,
        skeleton,
        duration: file.duration,
        timelines,
        tags,
        sync_markers,
    };

    acacia_animation2d::engine::clip_2d_from_stored(stored.clone())
        .map_err(|err| AssetRegistryError::Import(format!("invalid AnimationClip2D: {err}")))?;
    let bytes = acacia_binary::typed_payload::encode(ANIMATION_CLIP2D_TYPE_NAME, &stored)
        .map_err(|err| AssetRegistryError::Import(format!("failed to encode AnimationClip2D: {err}")))?;
    let dependencies = ctx
        .asset_dependencies()
        .iter()
        .map(acacia_asset::ImportAssetDependency::asset_id)
        .collect();
    write_single_output(ctx, ANIMATION_CLIP2D_TYPE_NAME, &bytes, dependencies)
}

fn build_tag(
    tag: AnimationTag2DDocument,
    prefix: &str,
    duration: f32,
) -> Result<acacia_animation_core::AnimationTag, AssetRegistryError> {
    if tag.name.trim().is_empty() {
        return Err(field_error(format!("{prefix}.name"), "must not be empty"));
    }
    let start_time = ensure_finite(tag.start_time, &format!("{prefix}.start_time"))?;
    let end_time = ensure_finite(tag.end_time, &format!("{prefix}.end_time"))?;
    if start_time < 0.0 {
        return Err(field_error(format!("{prefix}.start_time"), "must be >= 0"));
    }
    if end_time < start_time {
        return Err(field_error(format!("{prefix}.end_time"), "must not precede start_time"));
    }
    if end_time > duration + 1e-6 {
        return Err(field_error(
            format!("{prefix}.end_time"),
            format!("must not exceed clip duration {duration}s"),
        ));
    }
    let payload = tag.payload.unwrap_or(TagPayload::None);
    validate_tag_payload(&payload, prefix)?;
    Ok(animation_tag_new(tag.name, start_time, end_time, payload))
}

fn validate_tag_payload(payload: &TagPayload, prefix: &str) -> Result<(), AssetRegistryError> {
    if let TagPayload::Map(values) = payload {
        for (key, value) in values {
            let valid = match value {
                acacia_value::Value::Bool(_) | acacia_value::Value::String(_) | acacia_value::Value::Asset(_) => true,
                acacia_value::Value::Int(n) => i32::try_from(*n).is_ok(),
                acacia_value::Value::Float(v) => (*v as f32).is_finite(),
                acacia_value::Value::Vec3(v) => v.is_finite(),
                _ => false,
            };
            if !valid {
                return Err(field_error(
                    format!("{prefix}.payload.{key}"),
                    format!(
                        "unsupported or non-finite tag payload value `{}`",
                        value.shape().as_str()
                    ),
                ));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "tests/animation_clip2d/mod.rs"]
mod tests;
