use std::sync::Arc;

use acacia_animation2d::{
    PlaybackDirection, StoredSpriteAnimationClip, playback_cycle_duration, playback_repeat_duration,
};
use acacia_asset::{AssetRegistryError, ImportExecuteRequest, ImportResult};
use acacia_import_core::authored_enum::{Variant, deserialize};
use acacia_import_core::source::AcaciaDataSource;
use acacia_import_core::typed::write_single_output;
use acacia_import_core::typed_data::{
    FieldReference, TypedDataImporter, field_error, resolved_reference,
};
use acacia_import_support::sprite_emit::encode_stored;
use serde::Deserialize;

const SPRITE_ANIMATION_CLIP_TYPE_NAME: &str = "acacia.animation2d.spriteanimationclip";
const SPRITE_ANIMATION_CLIP_SCHEMA: &str = "acacia.sprite_animation_clip";

pub(crate) fn sprite_animation_clip() -> Arc<dyn TypedDataImporter> {
    Arc::new(SpriteAnimationClipImporter)
}

struct SpriteAnimationClipImporter;

impl TypedDataImporter for SpriteAnimationClipImporter {
    fn type_name(&self) -> &'static str {
        SPRITE_ANIMATION_CLIP_TYPE_NAME
    }

    fn references(
        &self,
        source: AcaciaDataSource<'_>,
    ) -> Result<Vec<FieldReference>, AssetRegistryError> {
        let document: SpriteAnimationClipDocument = source.deserialize()?;
        Ok(document
            .frames
            .into_iter()
            .enumerate()
            .map(|(index, frame)| {
                FieldReference::new(format!("frames[{index}].sprite"), frame.sprite)
            })
            .collect())
    }

    fn execute(
        &self,
        request: &ImportExecuteRequest,
        source: AcaciaDataSource<'_>,
    ) -> Result<ImportResult, AssetRegistryError> {
        import_sprite_animation_clip(request, source)
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SpriteAnimationClipDocument {
    #[serde(rename = "type")]
    type_name: String,
    schema: String,
    #[serde(default, rename = "name")]
    _name: Option<String>,
    repeat_count: u32,
    #[serde(deserialize_with = "playback_direction")]
    direction: PlaybackDirection,
    frames: Vec<SpriteAnimationClipFrame>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SpriteAnimationClipFrame {
    sprite: String,
    duration: f32,
}

fn playback_direction<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<PlaybackDirection, D::Error> {
    use PlaybackDirection::{Forward, PingPong, PingPongReverse, Reverse};
    let variants: &[Variant<PlaybackDirection>] = &[
        ("Forward", Forward as i64, Forward),
        ("PingPong", PingPong as i64, PingPong),
        ("Reverse", Reverse as i64, Reverse),
        ("PingPongReverse", PingPongReverse as i64, PingPongReverse),
    ];
    deserialize(deserializer, "PlaybackDirection", variants)
}

fn import_sprite_animation_clip(
    ctx: &ImportExecuteRequest,
    source: AcaciaDataSource<'_>,
) -> Result<ImportResult, AssetRegistryError> {
    let file: SpriteAnimationClipDocument = source.deserialize()?;
    if file.type_name != <acacia_animation2d::SpriteAnimationClip as acacia_core::Asset>::TYPE_NAME
    {
        return Err(field_error("type", "must be SpriteAnimationClip"));
    }
    if file.schema != SPRITE_ANIMATION_CLIP_SCHEMA {
        return Err(field_error(
            "schema",
            format!("must be {SPRITE_ANIMATION_CLIP_SCHEMA}"),
        ));
    }
    if file.frames.is_empty() {
        return Err(field_error("frames", "must contain at least one frame"));
    }
    let mut frame_ids = Vec::with_capacity(file.frames.len());
    let mut frame_durations = Vec::with_capacity(file.frames.len());
    for (index, frame) in file.frames.iter().enumerate() {
        frame_ids.push(resolved_reference(
            ctx,
            &format!("frames[{index}].sprite"),
            &frame.sprite,
        )?);
        if !(frame.duration.is_finite() && frame.duration > 0.0) {
            return Err(field_error(
                format!("frames[{index}].duration"),
                "must be finite and > 0",
            ));
        }
        frame_durations.push(frame.duration);
    }
    let mut frame_offsets = Vec::with_capacity(frame_durations.len() + 1);
    frame_offsets.push(0.0);
    let mut elapsed = 0.0;
    for duration in &frame_durations {
        elapsed += *duration;
        frame_offsets.push(elapsed);
    }
    playback_cycle_duration(&frame_offsets, file.direction)
        .ok_or_else(|| field_error("direction", "has no valid playback period"))?;
    if file.repeat_count != 0
        && playback_repeat_duration(&frame_offsets, file.repeat_count, file.direction).is_none()
    {
        return Err(field_error(
            "repeat_count",
            "makes the playback duration infinite",
        ));
    }

    let stored = StoredSpriteAnimationClip {
        frames: frame_ids,
        frame_durations,
        repeat_count: file.repeat_count,
        direction: file.direction,
    };

    let bytes = encode_stored(&stored).map_err(|err| {
        AssetRegistryError::Import(format!("failed to serialize SpriteAnimationClip: {err}"))
    })?;
    let dependencies = ctx
        .asset_dependencies()
        .iter()
        .map(acacia_asset::ImportAssetDependency::asset_id)
        .collect();
    write_single_output(
        ctx,
        <acacia_animation2d::SpriteAnimationClip as acacia_core::Asset>::TYPE_NAME,
        &bytes,
        dependencies,
    )
}

#[cfg(test)]
#[path = "tests/sprite_animation_clip/mod.rs"]
mod tests;
