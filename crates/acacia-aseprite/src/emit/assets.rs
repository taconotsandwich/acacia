use std::fs;
use std::path::Path;

use acacia_animation2d::{PlaybackDirection, StoredSpriteAnimationClip};
use acacia_asset::{ImportExecuteRequest, ImportOutput};
use acacia_core::AssetId;
use acacia_import_support::compression::{
    AtexBakeOptions, InputColorSpace, bake_atex_texture, target_texture_format,
};
use acacia_import_support::sprite_emit::{
    StoredSpriteCommon, emit_sprite_outputs, encode_stored, map_color_space, map_filter, map_wrap,
    sprite_fragment,
};
use acacia_import_support::sprite_settings::TextureColorSpace;
use acacia_import_support::sprite_slicing::SpriteEmission;
use acacia_render2d::Rect2;
use glam::Vec2;

use super::derived_asset_id;
use crate::composite::CompositedFrame;
use crate::emit::packing::{PackedPage, SpriteItem, render_page};
use crate::{AsepriteDocument, AsepriteError, AsepriteImportSettings, TagDirection};

mod tilemaps;

use tilemaps::{
    EmittedTilemapFrame, emit_tilemap_animations, emit_tilemaps, emit_tilesets,
    plan_native_tilesets,
};

pub(super) struct EmittedAssets {
    pub(super) outputs: Vec<ImportOutput>,
    pub(super) first_frame_sprite: AssetId,
    pub(super) default_animation: AssetId,
    pub(super) tilesets: Vec<AssetId>,
    pub(super) tilemap_frames: Vec<EmittedTilemapFrame>,
    pub(super) tilemap_animations: Vec<AssetId>,
}

pub(super) fn emit_assets(
    ctx: &ImportExecuteRequest,
    document: &AsepriteDocument,
    frames: &[CompositedFrame],
    items: &[SpriteItem],
    pages: &[PackedPage],
    settings: &AsepriteImportSettings,
) -> Result<EmittedAssets, AsepriteError> {
    let mut outputs = emit_sprite_pages(ctx, items, pages, settings)?;
    outputs.extend(emit_animations(ctx, document, frames)?);
    let tileset_plans = plan_native_tilesets(document)?;
    let (tileset_outputs, tilesets) = emit_tilesets(ctx, document, settings, &tileset_plans)?;
    outputs.extend(tileset_outputs);
    let (tilemap_outputs, tilemap_frames) = emit_tilemaps(ctx, document, &tileset_plans)?;
    outputs.extend(tilemap_outputs);
    let (tilemap_animation_outputs, tilemap_animations) =
        emit_tilemap_animations(ctx, document, &tilemap_frames)?;
    outputs.extend(tilemap_animation_outputs);
    Ok(EmittedAssets {
        outputs,
        first_frame_sprite: derived_asset_id(ctx, &sprite_fragment("frame/0000"))?,
        default_animation: derived_asset_id(ctx, &animation_fragment("animation/default"))?,
        tilesets,
        tilemap_frames,
        tilemap_animations,
    })
}

fn emit_sprite_pages(
    ctx: &ImportExecuteRequest,
    items: &[SpriteItem],
    pages: &[PackedPage],
    settings: &AsepriteImportSettings,
) -> Result<Vec<ImportOutput>, AsepriteError> {
    let mut outputs = Vec::new();
    let common = sprite_common(settings);
    for (page_index, page) in pages.iter().enumerate() {
        let texture_fragment = format!("texture/page/{page_index:04}.acaciadata");
        let texture_id = derived_asset_id(ctx, &texture_fragment)?;
        let rgba = render_page(page, items, settings.atlas_padding);
        let baked = bake_atex_texture(
            rgba,
            page.width,
            page.height,
            AtexBakeOptions {
                max_size: ctx.target().max_texture_size(),
                generate_mips: settings.generate_mips,
                format: target_texture_format(ctx.target()),
                premultiply: settings.premultiply,
                input_space: input_color_space(settings.color_space),
            },
        )
        .map_err(AsepriteError::Import)?;
        let texture_path = ctx.output_path(texture_id);
        write_file(&texture_path, &baked.atex)?;
        outputs.push(ImportOutput {
            asset_id: texture_id,
            subasset: Some(texture_fragment),
            type_name: "acacia.image.texture".to_string(),
            output_path: texture_path,
            dependencies: Vec::new(),
        });
        let emissions = page
            .placements
            .iter()
            .map(|placement| {
                let item = &items[placement.item];
                let x = placement.x + settings.atlas_padding;
                let y = placement.y + settings.atlas_padding;
                SpriteEmission {
                    id_basis: item.id_basis.clone(),
                    name: item.name.clone(),
                    rect: Rect2::new(
                        Vec2::new(x as f32, y as f32),
                        Vec2::new((x + item.width) as f32, (y + item.height) as f32),
                    ),
                    trim_rect: None,
                    pivot: Vec2::from_array(item.pivot),
                    border: item.border,
                    mesh: None,
                    physics: None,
                }
            })
            .collect::<Vec<_>>();
        let atlas_fragment = format!("atlas/page/{page_index:04}.acaciadata");
        outputs.extend(
            emit_sprite_outputs(
                ctx,
                texture_id,
                &atlas_fragment,
                page.width,
                page.height,
                &emissions,
                &common,
            )
            .map_err(|error| AsepriteError::Import(error.to_string()))?,
        );
    }
    Ok(outputs)
}

fn emit_animations(
    ctx: &ImportExecuteRequest,
    document: &AsepriteDocument,
    frames: &[CompositedFrame],
) -> Result<Vec<ImportOutput>, AsepriteError> {
    let frame_ids = (0..frames.len())
        .map(|frame| derived_asset_id(ctx, &sprite_fragment(&format!("frame/{frame:04}"))))
        .collect::<Result<Vec<_>, _>>()?;
    let durations = frames
        .iter()
        .map(|frame| f32::from(frame.duration_ms) / 1000.0)
        .collect::<Vec<_>>();
    let mut outputs = vec![write_animation(
        ctx,
        "animation/default",
        &frame_ids,
        &durations,
        0,
        PlaybackDirection::Forward,
    )?];
    for (index, tag) in document.tags.iter().enumerate() {
        let start = usize::from(tag.from_frame);
        let end = usize::from(tag.to_frame) + 1;
        outputs.push(write_animation(
            ctx,
            &format!("animation/tag/{index:04}"),
            &frame_ids[start..end],
            &durations[start..end],
            u32::from(tag.repeat_count),
            map_direction(tag.direction),
        )?);
    }
    for slice in 0..document.slices.len() {
        let ids = (0..frames.len())
            .map(|frame| {
                derived_asset_id(
                    ctx,
                    &sprite_fragment(&format!("slice/{slice:04}/frame/{frame:04}")),
                )
            })
            .collect::<Result<Vec<_>, _>>()?;
        outputs.push(write_animation(
            ctx,
            &format!("animation/slice/{slice:04}"),
            &ids,
            &durations,
            0,
            PlaybackDirection::Forward,
        )?);
    }
    Ok(outputs)
}

fn write_animation(
    ctx: &ImportExecuteRequest,
    basis: &str,
    frames: &[AssetId],
    durations: &[f32],
    repeat_count: u32,
    direction: PlaybackDirection,
) -> Result<ImportOutput, AsepriteError> {
    let fragment = animation_fragment(basis);
    let stored = StoredSpriteAnimationClip {
        frames: frames.to_vec(),
        frame_durations: durations.to_vec(),
        repeat_count,
        direction,
    };
    let bytes = encode_stored(&stored).map_err(|error| {
        AsepriteError::Import(format!("animation serialization failed: {error}"))
    })?;
    let asset_id = derived_asset_id(ctx, &fragment)?;
    let path = ctx.output_path(asset_id);
    write_file(&path, &bytes)?;
    Ok(ImportOutput {
        asset_id,
        subasset: Some(fragment),
        type_name: <acacia_animation2d::SpriteAnimationClip as acacia_core::Asset>::TYPE_NAME
            .to_string(),
        output_path: path,
        dependencies: frames.to_vec(),
    })
}

fn animation_fragment(basis: &str) -> String {
    format!("{basis}.acaciadata")
}

fn sprite_common(settings: &AsepriteImportSettings) -> StoredSpriteCommon {
    StoredSpriteCommon {
        pixels_per_unit: settings.pixels_per_unit,
        color_space: map_color_space(settings.color_space),
        premultiplied: settings.premultiply,
        filter: map_filter(settings.filter),
        wrap: map_wrap(settings.wrap),
        normal_map: None,
    }
}

fn input_color_space(color_space: TextureColorSpace) -> InputColorSpace {
    match color_space {
        TextureColorSpace::Srgb => InputColorSpace::Srgb,
        TextureColorSpace::Linear => InputColorSpace::Linear,
    }
}

fn map_direction(direction: TagDirection) -> PlaybackDirection {
    match direction {
        TagDirection::Forward => PlaybackDirection::Forward,
        TagDirection::Reverse => PlaybackDirection::Reverse,
        TagDirection::PingPong => PlaybackDirection::PingPong,
        TagDirection::PingPongReverse => PlaybackDirection::PingPongReverse,
    }
}

fn write_file(path: &str, bytes: &[u8]) -> Result<(), AsepriteError> {
    if let Some(parent) = Path::new(path).parent() {
        fs::create_dir_all(parent).map_err(|source| AsepriteError::Io {
            path: parent.to_path_buf(),
            source,
        })?;
    }
    fs::write(path, bytes).map_err(|source| AsepriteError::Io {
        path: Path::new(path).to_path_buf(),
        source,
    })
}
