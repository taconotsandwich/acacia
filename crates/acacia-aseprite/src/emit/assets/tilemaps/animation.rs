use acacia_asset::{ImportExecuteRequest, ImportOutput};
use acacia_core::AssetId;
use acacia_import_support::sprite_emit::{cache_path_for_subasset, encode_stored};
use acacia_render2d::sprite_asset::PlaybackDirection;
use acacia_tilemap::{StoredTilemapAnimationClip, StoredTilemapAnimationFrame};

use super::super::{map_direction, write_file};
use super::EmittedTilemapFrame;
use crate::emit::derived_asset_id;
use crate::{AsepriteDocument, AsepriteError};

pub(crate) fn emit_tilemap_animations(
    ctx: &ImportExecuteRequest,
    document: &AsepriteDocument,
    emitted_frames: &[EmittedTilemapFrame],
) -> Result<(Vec<ImportOutput>, Vec<AssetId>), AsepriteError> {
    let durations = document
        .frames
        .iter()
        .map(|frame| f32::from(frame.duration_ms) / 1000.0)
        .collect::<Vec<_>>();
    let mut outputs = Vec::new();
    let mut asset_ids = Vec::new();
    for (layer_index, layer) in document.layers.iter().enumerate() {
        if !matches!(layer.kind, crate::LayerKind::Tilemap { .. }) {
            continue;
        }
        let layer_frames = emitted_frames
            .iter()
            .filter(|frame| frame.layer == layer_index)
            .copied()
            .collect::<Vec<_>>();
        if layer_frames.len() != document.frames.len() {
            return Err(AsepriteError::Import(format!(
                "tilemap layer {layer_index} emitted {} frames for a {} frame document",
                layer_frames.len(),
                document.frames.len()
            )));
        }
        let fragment = format!("tilemap/{layer_index:04}/animation/default.tilemap-anim");
        let output = write_tilemap_animation(
            ctx,
            &fragment,
            &layer_frames,
            &durations,
            0,
            PlaybackDirection::Forward,
        )?;
        asset_ids.push(output.asset_id);
        outputs.push(output);
        for (tag_index, tag) in document.tags.iter().enumerate() {
            let start = usize::from(tag.from_frame);
            let end = usize::from(tag.to_frame) + 1;
            let fragment =
                format!("tilemap/{layer_index:04}/animation/tag/{tag_index:04}.tilemap-anim");
            let output = write_tilemap_animation(
                ctx,
                &fragment,
                &layer_frames[start..end],
                &durations[start..end],
                u32::from(tag.repeat_count),
                map_direction(tag.direction),
            )?;
            asset_ids.push(output.asset_id);
            outputs.push(output);
        }
    }
    Ok((outputs, asset_ids))
}

fn write_tilemap_animation(
    ctx: &ImportExecuteRequest,
    fragment: &str,
    frames: &[EmittedTilemapFrame],
    durations: &[f32],
    repeat_count: u32,
    direction: PlaybackDirection,
) -> Result<ImportOutput, AsepriteError> {
    if frames.len() != durations.len() {
        return Err(AsepriteError::Import(format!(
            "tilemap animation {fragment} has {} frames but {} durations",
            frames.len(),
            durations.len()
        )));
    }
    let stored_frames = frames
        .iter()
        .zip(durations)
        .map(|(frame, duration)| StoredTilemapAnimationFrame {
            tile_data: frame.asset_id,
            width: frame.width,
            height: frame.height,
            duration: *duration,
        })
        .collect::<Vec<_>>();
    let stored = StoredTilemapAnimationClip {
        frames: stored_frames,
        repeat_count,
        direction,
    };
    let bytes = encode_stored(&stored).map_err(|error| {
        AsepriteError::Import(format!(
            "tilemap animation serialization failed for {fragment}: {error}"
        ))
    })?;
    let asset_id = derived_asset_id(ctx, fragment)?;
    let path = cache_path_for_subasset(ctx, asset_id, "tilemap-anim");
    write_file(&path, &bytes)?;
    Ok(ImportOutput {
        asset_id,
        subasset: Some(fragment.to_string()),
        type_name: "TilemapAnimationClip".to_string(),
        output_path: path,
        dependencies: frames.iter().map(|frame| frame.asset_id).collect(),
    })
}
