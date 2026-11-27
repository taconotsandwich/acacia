//! `.tilesetimport` importer.
//!
//! Reads a standalone TOML descriptor that describes a sibling source PNG,
//! slices it with a uniform grid, explicit rectangles or a Tiled JSON tileset,
//! and emits:
//! - one packed `Texture` (the atlas) at the primary `asset_id`
//! - one `Sprite` per tile
//! - one `TextureAtlas` subasset aggregating the per-tile sprites
//! - one `Tileset` subasset that [`acacia_tilemap::TilesetLoader`] can
//!   load and round-trip
//!
//! The descriptor file is a **standalone TOML** (not a sidecar). Filenames pair
//! as:
//!   `<base>.png`           — source image
//!   `<base>.tilesetimport` — descriptor
//!
//! The importer is registered on extension `tilesetimport`. It resolves the
//! source PNG as a sibling file by stripping `.tilesetimport` from the
//! descriptor path and searching for `<base>.{png,jpg,jpeg,tga,bmp,webp}`.
//!
//! The `[texture]` table carries the sampler and packing keys shared by both
//! slicing paths:
//!
//! ```toml
//! [texture]
//! filter = "nearest"                # optional, default "nearest"
//! wrap = "clamp"                    # optional, default "clamp"
//! color_space = "srgb"              # optional, default "srgb"
//! premultiplied = true              # optional, default true
//! padding = 1                       # optional, default 1
//! pixels_per_unit = 100.0           # optional, default 100.0
//! ```

use std::fs;
use std::path::{Path, PathBuf};

use acacia_asset::{
    AssetRegistryError, ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest, ImportOutput,
    ImportResult, ImportStage, Importer, ImporterMetadata,
};
use acacia_render2d::rect2::Rect2;
use glam::Vec2;

use crate::tiled_tileset_emit::{
    TiledTilesetAssetScope, TiledTilesetTextureSettings, emit_tiled_tileset_assets,
};
use crate::tileset_settings::{
    GridParams, SlicingMode, TilesetColorSpace, TilesetFilter, TilesetFormatOverride,
    TilesetTextureSettings, TilesetWrap, merge_with_defaults,
};
use crate::tileset_slicing::{slice_grid, to_stored_tileset};
use acacia_asset::TextureFormatOverride;
use acacia_import_support::compression::{
    ATEX_MAGIC, ATEX_V1, InputColorSpace, compress_mip, premultiply_srgb_bytes,
};
use acacia_import_support::sprite_emit::{StoredSpriteCommon, emit_sprite_outputs, encode_stored};
use acacia_import_support::sprite_slicing::SpriteEmission;

pub const TILESET_IMPORTER_ALGORITHM: &str =
    "atex-binary-value-acaciadata-tile-animation-navigation";

/// Source image extensions searched in order when resolving the sibling image.
const IMAGE_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "tga", "bmp", "webp"];

pub struct TilesetImporter;

impl Importer for TilesetImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            "tileset",
            TILESET_IMPORTER_ALGORITHM,
            "acacia-rendering2d",
            ["tilesetimport"],
            ImportStage::Aggregate,
        )
    }

    fn settings_schema(&self) -> acacia_asset::ImporterSettingsSchema {
        acacia_asset::ImporterSettingsSchema::empty()
    }

    fn analyze(
        &self,
        request: &ImportAnalyzeRequest,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        let source = Path::new(request.source_path());
        let source_inputs = tileset_source_inputs(source, request.target().platform())?;
        Ok(ImportAnalysis::new(self.metadata().algorithm_version)?
            .with_source_inputs(source_inputs)?)
    }

    fn execute(
        &self,
        ctx: &ImportExecuteRequest,
        _progress: &mut dyn acacia_asset::ImportProgressSink,
    ) -> Result<ImportResult, AssetRegistryError> {
        let source_path = PathBuf::from(ctx.source_path());

        // Step 1: parse the descriptor TOML.
        let text = fs::read_to_string(&source_path)?;
        let settings = merge_with_defaults(&text, ctx.target().platform()).map_err(|err| {
            AssetRegistryError::Import(format!(
                "failed to parse tileset descriptor '{}': {err}",
                source_path.display()
            ))
        })?;

        let slicing_mode = settings.tileset.mode.clone().ok_or_else(|| {
            AssetRegistryError::Import(
                "[tileset] mode = <grid|tiled_json|explicit> is required".to_string(),
            )
        })?;
        if let SlicingMode::TiledJson { source } = &slicing_mode {
            return import_tiled_metadata(ctx, &source_path, source, &settings.texture);
        }

        // Step 2: resolve the sibling source image.
        let img_path = find_sibling_image(&source_path).ok_or_else(|| {
            AssetRegistryError::Import(format!(
                "no source image found for tileset descriptor '{}'; \
                 expected a sibling file with a .png/.jpg/.jpeg/.tga/.bmp/.webp extension",
                source_path.display()
            ))
        })?;

        // Step 3: decode source image to RGBA8.
        let img_bytes = fs::read(&img_path)?;
        let dyn_img = image::load_from_memory(&img_bytes).map_err(|err| {
            AssetRegistryError::Import(format!(
                "failed to decode source image '{}': {err}",
                img_path.display()
            ))
        })?;
        let rgba = dyn_img.to_rgba8();
        let (img_w, img_h) = rgba.dimensions();

        // Step 4: slice based on mode.
        let (sliced, tile_size) = match slicing_mode {
            SlicingMode::Grid {
                cell_size,
                padding,
                offset,
            } => {
                let grid = GridParams {
                    cell_size,
                    padding,
                    offset,
                };
                let name_prefix = settings.tileset.name_prefix.as_deref();
                let sliced = slice_grid([img_w, img_h], &grid, &settings.tiles, name_prefix)
                    .map_err(|err| {
                        AssetRegistryError::Import(format!("tileset grid slicing failed: {err}"))
                    })?;
                (sliced, cell_size)
            }
            SlicingMode::TiledJson { .. } => unreachable!("handled before image resolution"),
            SlicingMode::Explicit { cell_size } => {
                let cell_size = cell_size.ok_or_else(|| {
                    AssetRegistryError::Import(
                        "explicit-mode tilesets must set [tileset] cell_size = [w, h]: \
                         sprite rects can be oversized relative to the cell, so the \
                         placement pitch cannot be inferred from them"
                            .to_string(),
                    )
                })?;
                if cell_size[0] == 0 || cell_size[1] == 0 {
                    return Err(AssetRegistryError::Import(format!(
                        "explicit-mode cell_size must be positive on both axes, got {cell_size:?}"
                    )));
                }
                let name_prefix = settings.tileset.name_prefix.as_deref();
                let sliced = crate::tileset_slicing::slice_explicit(
                    [img_w, img_h],
                    &settings.tiles,
                    name_prefix,
                )
                .map_err(|err| {
                    AssetRegistryError::Import(format!("tileset explicit slicing failed: {err}"))
                })?;
                (sliced, cell_size)
            }
        };

        // Step 5: write the atlas texture as ATEX. Per-import `format`
        // override takes precedence over the platform profile so projects
        // can opt out of compression for atlases that trip block-encoder
        // bugs (very large RDO inputs, mostly-transparent composites).
        let texture_format = resolve_tileset_texture_format(ctx, &settings.texture);
        let premultiply = settings.texture.premultiplied.unwrap_or(true);
        let color_space = settings
            .texture
            .color_space
            .unwrap_or(TilesetColorSpace::Srgb);
        let input_space = match color_space {
            TilesetColorSpace::Linear => InputColorSpace::Linear,
            TilesetColorSpace::Srgb => InputColorSpace::Srgb,
        };

        let rgba_bytes: Vec<u8> = rgba.into_raw();
        let working_bytes = if premultiply {
            let mut out = rgba_bytes.clone();
            premultiply_srgb_bytes(&mut out);
            out
        } else {
            rgba_bytes
        };

        let mip = compress_mip(&working_bytes, img_w, img_h, texture_format, input_space)
            .map_err(AssetRegistryError::Import)?;
        let pixel_format = mip.format;

        let texture_output_path = ctx.output_path(ctx.asset_id());
        let cache_parent = Path::new(&texture_output_path).parent().ok_or_else(|| {
            AssetRegistryError::Import("tileset cache path has no parent".to_string())
        })?;
        fs::create_dir_all(cache_parent)?;

        let mut tex_data: Vec<u8> = Vec::new();
        tex_data.extend_from_slice(ATEX_MAGIC);
        tex_data.extend_from_slice(&ATEX_V1.to_le_bytes());
        tex_data.extend_from_slice(&img_w.to_le_bytes());
        tex_data.extend_from_slice(&img_h.to_le_bytes());
        tex_data.extend_from_slice(&pixel_format.to_le_bytes());
        tex_data.extend_from_slice(&1u32.to_le_bytes()); // mip count = 1
        let mip_len = mip.data.len() as u32;
        tex_data.extend_from_slice(&mip_len.to_le_bytes());
        tex_data.extend_from_slice(&mip.data);
        fs::write(&texture_output_path, &tex_data)?;

        let primary = ImportOutput {
            asset_id: ctx.asset_id(),
            subasset: None,
            type_name: <acacia_image::Texture as acacia_core::Asset>::TYPE_NAME.to_string(),
            output_path: texture_output_path,
            dependencies: Vec::new(),
        };

        // Step 6 & 7: build SpriteEmission list and emit sprites + atlas.
        let emissions: Vec<SpriteEmission> = sliced
            .iter()
            .map(|tile| {
                let [x, y, w, h] = tile.rect;
                SpriteEmission {
                    id_basis: tile.name.clone(),
                    name: tile.name.clone(),
                    rect: Rect2::new(
                        Vec2::new(x as f32, y as f32),
                        Vec2::new((x + w) as f32, (y + h) as f32),
                    ),
                    trim_rect: None,
                    pivot: Vec2::new(0.5, 0.5),
                    border: None,
                    mesh: None,
                    physics: None,
                }
            })
            .collect();

        let filter = map_tileset_filter(settings.texture.filter);
        let wrap = map_tileset_wrap(settings.texture.wrap);
        let common = StoredSpriteCommon {
            pixels_per_unit: resolve_pixels_per_unit(&settings.texture),
            color_space: map_tileset_color_space(settings.texture.color_space),
            premultiplied: premultiply,
            filter,
            wrap,
            normal_map: None,
        };

        let mut sub_outputs = emit_sprite_outputs(
            ctx,
            ctx.asset_id(),
            "atlas.acaciadata",
            img_w,
            img_h,
            &emissions,
            &common,
        )?;

        // Step 8 & 9: build StoredTileset and write its cache file.
        let atlas_subasset_id = ctx.subasset_id("atlas.acaciadata")?;
        let tileset_subasset_id = ctx.subasset_id("tileset.acaciadata")?;

        let stored_tileset = to_stored_tileset(&sliced, atlas_subasset_id, tile_size);
        let tileset_bytes = encode_stored(&stored_tileset).map_err(|err| {
            AssetRegistryError::Import(format!("failed to serialize StoredTileset: {err}"))
        })?;
        let tileset_cache_path = ctx.output_path(tileset_subasset_id);
        fs::write(&tileset_cache_path, &tileset_bytes)?;

        let tileset_output = ImportOutput {
            asset_id: tileset_subasset_id,
            subasset: Some("tileset.acaciadata".to_string()),
            type_name: <acacia_tilemap::Tileset as acacia_core::Asset>::TYPE_NAME.to_string(),
            output_path: tileset_cache_path,
            dependencies: vec![atlas_subasset_id],
        };

        // Step 10: assemble ImportResult.
        let mut outputs = Vec::with_capacity(1 + sub_outputs.len() + 1);
        outputs.push(primary);
        outputs.append(&mut sub_outputs);
        outputs.push(tileset_output);

        Ok(ImportResult { outputs })
    }
}

// ---------------------------------------------------------------------------
// Internal helpers
// ---------------------------------------------------------------------------

fn import_tiled_metadata(
    ctx: &ImportExecuteRequest,
    descriptor_path: &Path,
    metadata_source: &str,
    texture_settings: &TilesetTextureSettings,
) -> Result<ImportResult, AssetRegistryError> {
    let descriptor_dir = descriptor_path.parent().unwrap_or(Path::new("."));
    let metadata_path = descriptor_dir.join(metadata_source);

    let metadata_text = fs::read_to_string(&metadata_path).map_err(|error| {
        AssetRegistryError::Import(format!(
            "failed to read Tiled tileset metadata '{}': {error}",
            metadata_path.display()
        ))
    })?;
    let tileset = crate::tiled_tileset::from_str(&metadata_text).map_err(|error| {
        AssetRegistryError::Import(format!(
            "failed to parse Tiled tileset metadata '{}': {error}",
            metadata_path.display()
        ))
    })?;
    let metadata_dir = metadata_path.parent().unwrap_or(Path::new("."));
    let image_path = metadata_dir.join(&tileset.image.source);
    let color_space = texture_settings
        .color_space
        .unwrap_or(TilesetColorSpace::Srgb);
    let emitted = emit_tiled_tileset_assets(
        ctx,
        &tileset,
        &image_path,
        &TiledTilesetAssetScope::standalone(),
        TiledTilesetTextureSettings {
            format: resolve_tileset_texture_format(ctx, texture_settings),
            input_color_space: match color_space {
                TilesetColorSpace::Linear => InputColorSpace::Linear,
                TilesetColorSpace::Srgb => InputColorSpace::Srgb,
            },
            stored_color_space: map_tileset_color_space(texture_settings.color_space),
            premultiplied: texture_settings.premultiplied.unwrap_or(true),
            pixels_per_unit: resolve_pixels_per_unit(texture_settings),
            filter: map_tileset_filter(texture_settings.filter),
            wrap: map_tileset_wrap(texture_settings.wrap),
        },
    )?;

    emitted.outputs.first().ok_or_else(|| {
        AssetRegistryError::Import("Tiled tileset emission produced no texture".to_string())
    })?;
    Ok(ImportResult {
        outputs: emitted.outputs,
    })
}

/// `[texture] pixels_per_unit`, or the 2D convention when the descriptor left
/// it unset. `merge_with_defaults` has already rejected a non-positive or
/// non-finite value by the time this runs.
fn resolve_pixels_per_unit(texture: &TilesetTextureSettings) -> f32 {
    texture
        .pixels_per_unit
        .unwrap_or(acacia_render2d::DEFAULT_PIXELS_PER_UNIT)
}

fn tileset_source_inputs(
    descriptor_path: &Path,
    platform: &str,
) -> Result<Vec<PathBuf>, AssetRegistryError> {
    let descriptor_text = fs::read_to_string(descriptor_path)?;
    let settings = merge_with_defaults(&descriptor_text, platform).map_err(|error| {
        AssetRegistryError::Import(format!(
            "failed to parse tileset descriptor '{}': {error}",
            descriptor_path.display()
        ))
    })?;
    match settings.tileset.mode {
        Some(SlicingMode::TiledJson { source }) => {
            Ok(tiled_metadata_inputs(descriptor_path, source.as_str()))
        }
        Some(SlicingMode::Grid { .. } | SlicingMode::Explicit { .. }) => {
            Ok(find_sibling_image(descriptor_path).into_iter().collect())
        }
        None => Ok(Vec::new()),
    }
}

fn tiled_metadata_inputs(descriptor_path: &Path, source: &str) -> Vec<PathBuf> {
    let descriptor_dir = descriptor_path.parent().unwrap_or(Path::new("."));
    let metadata_path = descriptor_dir.join(source);
    let mut inputs = vec![metadata_path.clone()];
    let Ok(metadata_text) = fs::read_to_string(&metadata_path) else {
        return inputs;
    };
    let Ok(tileset) = crate::tiled_tileset::from_str(&metadata_text) else {
        return inputs;
    };
    inputs.push(
        metadata_path
            .parent()
            .unwrap_or(Path::new("."))
            .join(tileset.image.source),
    );
    inputs
}

fn resolve_tileset_texture_format(
    ctx: &ImportExecuteRequest,
    settings: &TilesetTextureSettings,
) -> TextureFormatOverride {
    match settings.format {
        Some(TilesetFormatOverride::Original) => TextureFormatOverride::Original,
        Some(TilesetFormatOverride::Bc) => TextureFormatOverride::Bc,
        Some(TilesetFormatOverride::Astc) => TextureFormatOverride::Astc,
        Some(TilesetFormatOverride::Etc2) => TextureFormatOverride::Etc2,
        None => ctx.target().texture_format(),
    }
}

/// Search for a sibling source image next to the `.tilesetimport` descriptor.
///
/// Strips `.tilesetimport` to get the base path, then tries each image
/// extension in order.
fn find_sibling_image(descriptor_path: &Path) -> Option<PathBuf> {
    let parent = descriptor_path.parent()?;
    let file_name = descriptor_path.file_name()?.to_str()?;
    // Strip the `.tilesetimport` suffix to get the base name.
    let base = file_name.strip_suffix(".tilesetimport")?;
    for ext in IMAGE_EXTENSIONS {
        let candidate = parent.join(format!("{base}.{ext}"));
        if candidate.exists() {
            return Some(candidate);
        }
    }
    None
}

fn map_tileset_filter(
    filter: Option<TilesetFilter>,
) -> acacia_render2d::sprite_asset::SpriteFilter {
    use acacia_render2d::sprite_asset::SpriteFilter;
    match filter {
        Some(TilesetFilter::Linear) => SpriteFilter::Linear,
        Some(TilesetFilter::Nearest) | None => SpriteFilter::Nearest,
    }
}

fn map_tileset_wrap(wrap: Option<TilesetWrap>) -> acacia_render2d::sprite_asset::SpriteWrap {
    use acacia_render2d::sprite_asset::SpriteWrap;
    match wrap {
        Some(TilesetWrap::Repeat) => SpriteWrap::Repeat,
        Some(TilesetWrap::Mirror) => SpriteWrap::Mirror,
        Some(TilesetWrap::Clamp) | None => SpriteWrap::Clamp,
    }
}

fn map_tileset_color_space(
    cs: Option<TilesetColorSpace>,
) -> acacia_render2d::sprite_asset::ColorSpace {
    use acacia_render2d::sprite_asset::ColorSpace;
    match cs {
        Some(TilesetColorSpace::Linear) => ColorSpace::Linear,
        Some(TilesetColorSpace::Srgb) | None => ColorSpace::Srgb,
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "tests/tileset_importer/mod.rs"]
mod tests;
