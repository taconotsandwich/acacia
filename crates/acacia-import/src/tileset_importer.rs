//! `.tilesetimport` importer.
//!
//! Reads a standalone TOML descriptor that describes a sibling source PNG,
//! slices it into a uniform grid (or, later, a Tiled JSON tileset), and emits:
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

use std::fs;
use std::path::{Path, PathBuf};

use acacia_asset::{
    hash_bytes, hash_file, AssetRegistryError, ImportAnalysis, ImportContext, ImportOutput,
    ImportResult, ImportStage, Importer, ImporterMetadata,
};
use acacia_render2d::rect2::Rect2;
use glam::Vec2;

use crate::tiled_tileset_emit::{
    emit_tiled_tileset_assets, TiledTilesetAssetScope, TiledTilesetTextureSettings,
};
use crate::tileset_settings::{
    merge_with_defaults, GridParams, SlicingMode, TilesetColorSpace, TilesetFilter,
    TilesetFormatOverride, TilesetImportSettings, TilesetTextureSettings, TilesetWrap,
};
use crate::tileset_slicing::{slice_grid, to_stored_tileset};
use acacia_asset::profile::TextureFormatOverride;
use acacia_import_support::compression::{
    compress_mip, format_for_profile, premultiply_srgb_bytes, resolve_texture_format,
    InputColorSpace, ATEX_MAGIC, ATEX_V1,
};
use acacia_import_support::sprite_emit::{emit_sprite_outputs, encode_stored, StoredSpriteCommon};
use acacia_import_support::sprite_slicing::SpriteEmission;

pub const TILESET_IMPORTER_FINGERPRINT: &str = "binary-value";

/// Source image extensions searched in order when resolving the sibling image.
const IMAGE_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "tga", "bmp", "webp"];

pub struct TilesetImporter;

impl Importer for TilesetImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata {
            id: "tileset",
            algorithm_version: TILESET_IMPORTER_FINGERPRINT,
            package: "acacia-render2d",
            extensions: &["tilesetimport"],
            stage: ImportStage::Aggregate,
        }
    }

    fn analyze(
        &self,
        source: &Path,
        _asset_dir: &Path,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        let metadata_inputs = tiled_metadata_inputs(source);
        let fingerprint_inputs = if metadata_inputs.is_empty() {
            find_sibling_image(source).into_iter().collect()
        } else {
            metadata_inputs
        };
        Ok(ImportAnalysis {
            fingerprint_inputs,
            claimed_sources: Vec::new(),
        })
    }

    fn import(&self, ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
        let source_path = PathBuf::from(&ctx.source_path);

        // Step 1: parse the descriptor TOML.
        let text = fs::read_to_string(&source_path)?;
        let settings = merge_with_defaults(&text, &ctx.active_profile.name).map_err(|err| {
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
        ctx.add_fingerprint_input(img_path.clone());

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

        let cache_bin = ctx.cache_path(ctx.asset_id);
        let cache_bin_path = Path::new(&cache_bin);
        let cache_parent = cache_bin_path.parent().ok_or_else(|| {
            AssetRegistryError::Import("tileset cache path has no parent".to_string())
        })?;
        fs::create_dir_all(cache_parent)?;
        let tex_output_path = cache_parent.join(format!("{}.tex", ctx.asset_id));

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
        fs::write(&tex_output_path, &tex_data)?;
        let tex_hash = hash_file(&tex_output_path)?;

        let primary = ImportOutput {
            asset_id: ctx.asset_id,
            subasset: None,
            type_name: "Texture".to_string(),
            output_path: tex_output_path.to_string_lossy().to_string(),
            output_hash: tex_hash.clone(),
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
            pixels_per_unit: 100.0,
            color_space: map_tileset_color_space(settings.texture.color_space),
            premultiplied: premultiply,
            filter,
            wrap,
            normal_map: None,
        };

        let mut sub_outputs = emit_sprite_outputs(
            ctx,
            ctx.asset_id,
            "atlas.atlas",
            img_w,
            img_h,
            &emissions,
            &common,
        )?;

        // Step 8 & 9: build StoredTileset and write its cache file.
        let atlas_subasset_id = ctx.subasset_id("atlas.atlas");
        let tileset_subasset_id = ctx.subasset_id("tileset.tileset");

        let stored_tileset = to_stored_tileset(&sliced, atlas_subasset_id, tile_size);
        let tileset_bytes = encode_stored(&stored_tileset).map_err(|err| {
            AssetRegistryError::Import(format!("failed to serialize StoredTileset: {err}"))
        })?;
        let tileset_cache_path = cache_parent.join(format!("{}.tileset", tileset_subasset_id));
        fs::write(&tileset_cache_path, &tileset_bytes)?;
        let tileset_hash = hash_bytes(&tileset_bytes);

        let tileset_output = ImportOutput {
            asset_id: tileset_subasset_id,
            subasset: Some("tileset.tileset".to_string()),
            type_name: "Tileset".to_string(),
            output_path: tileset_cache_path.to_string_lossy().to_string(),
            output_hash: tileset_hash,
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
    ctx: &mut ImportContext,
    descriptor_path: &Path,
    metadata_source: &str,
    texture_settings: &TilesetTextureSettings,
) -> Result<ImportResult, AssetRegistryError> {
    let descriptor_dir = descriptor_path.parent().unwrap_or(Path::new("."));
    let metadata_path = descriptor_dir.join(metadata_source);
    ctx.add_fingerprint_input(metadata_path.clone());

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
            pixels_per_unit: 100.0,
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

fn tiled_metadata_inputs(descriptor_path: &Path) -> Vec<PathBuf> {
    let Ok(descriptor_text) = fs::read_to_string(descriptor_path) else {
        return Vec::new();
    };
    let Ok(settings) = toml::from_str::<TilesetImportSettings>(&descriptor_text) else {
        return Vec::new();
    };

    let mut sources = Vec::new();
    push_tiled_metadata_source(&settings.tileset.mode, &mut sources);
    for platform in settings.platform.values() {
        push_tiled_metadata_source(&platform.tileset.mode, &mut sources);
    }

    let descriptor_dir = descriptor_path.parent().unwrap_or(Path::new("."));
    let mut inputs = Vec::new();
    for source in sources {
        let metadata_path = descriptor_dir.join(source);
        if !inputs.contains(&metadata_path) {
            inputs.push(metadata_path.clone());
        }
        let Ok(metadata_text) = fs::read_to_string(&metadata_path) else {
            continue;
        };
        let Ok(tileset) = crate::tiled_tileset::from_str(&metadata_text) else {
            continue;
        };
        let image_path = metadata_path
            .parent()
            .unwrap_or(Path::new("."))
            .join(tileset.image.source);
        if !inputs.contains(&image_path) {
            inputs.push(image_path);
        }
    }
    inputs
}

fn push_tiled_metadata_source(mode: &Option<SlicingMode>, sources: &mut Vec<String>) {
    let Some(SlicingMode::TiledJson { source }) = mode else {
        return;
    };
    if !sources.contains(source) {
        sources.push(source.clone());
    }
}

fn resolve_tileset_texture_format(
    ctx: &ImportContext,
    settings: &TilesetTextureSettings,
) -> TextureFormatOverride {
    match settings.format {
        Some(TilesetFormatOverride::Original) => TextureFormatOverride::Original,
        Some(TilesetFormatOverride::Bc) => TextureFormatOverride::Bc,
        Some(TilesetFormatOverride::Astc) => TextureFormatOverride::Astc,
        Some(TilesetFormatOverride::Etc2) => TextureFormatOverride::Etc2,
        None => {
            let profile_default = if matches!(
                ctx.active_profile.texture_format,
                TextureFormatOverride::Original
            ) {
                format_for_profile(&ctx.active_profile.name)
            } else {
                ctx.active_profile.texture_format
            };
            resolve_texture_format(profile_default, profile_default, None)
        }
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
mod tests;
