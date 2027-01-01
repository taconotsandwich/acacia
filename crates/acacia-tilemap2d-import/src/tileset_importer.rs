//! `.tilesetimport` importer.
//!
//! Reads a standalone TOML descriptor that describes a sibling source PNG,
//! slices it with a uniform grid, explicit rectangles or a Tiled JSON tileset,
//! and emits:
//! - one packed `Texture` (the atlas) at the primary `asset_id`
//! - one `Sprite` per tile
//! - one `TextureAtlas` subasset aggregating the per-tile sprites
//! - one `Tileset2D` subasset that [`acacia_tilemap::Tileset2DLoader`] can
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
    AssetRegistryError, ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest, ImportOutput, ImportResult,
    Importer, ImporterMetadata,
};
use glam::Vec2;

use crate::scene_tiles::{
    SceneTile, declare_scene_tiles, descriptor_scene_tiles, store_scene_tiles, tiled_scene_tiles,
};
use crate::tiled_tileset_emit::{TiledTilesetAssetScope, TiledTilesetTextureSettings, emit_tiled_tileset_assets};
use crate::tileset_settings::{GridParams, SlicingMode, TilesetTextureSettings, merge_with_defaults};
use crate::tileset_slicing::{slice_grid, to_stored_tileset_with_normal};
use acacia_asset::TextureFormatOverride;
use acacia_core::{AssetId, FilterMode, TextureColorSpace, TextureWrapMode};
use acacia_import_support::compression::{AtexBakeOptions, bake_atex_texture};
use acacia_import_support::sprite_emit::{StoredSpriteCommon, emit_sprite_outputs, encode_stored};
use acacia_import_support::sprite_slicing::SpriteEmission;

pub const TILESET_IMPORTER_ALGORITHM: &str = "atex-imgio-binary-value-acaciadata-tile-animation-navigation";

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
        )
    }

    fn settings_schema(&self) -> acacia_asset::ImporterSettingsSchema {
        acacia_asset::ImporterSettingsSchema::empty()
    }

    fn analyze(&self, request: &ImportAnalyzeRequest) -> Result<ImportAnalysis, AssetRegistryError> {
        let source = Path::new(request.source_path());
        let asset_root = Path::new(request.asset_root());
        let source_inputs = tileset_source_inputs(source, asset_root, request.target().platform())?;
        let scene_tiles = tileset_scene_tiles(source, asset_root, request.target().platform())?;
        let analysis = ImportAnalysis::new(self.metadata().algorithm_version)?.with_source_inputs(source_inputs)?;
        declare_scene_tiles(request, analysis, &scene_tiles)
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
            AssetRegistryError::Import("[tileset] mode = <grid|tiled_json|explicit> is required".to_string())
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
            AssetRegistryError::Import(format!("failed to decode source image '{}': {err}", img_path.display()))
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
                    .map_err(|err| AssetRegistryError::Import(format!("tileset grid slicing failed: {err}")))?;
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
                let sliced = crate::tileset_slicing::slice_explicit([img_w, img_h], &settings.tiles, name_prefix)
                    .map_err(|err| AssetRegistryError::Import(format!("tileset explicit slicing failed: {err}")))?;
                (sliced, cell_size)
            }
        };

        // Step 5: write the atlas texture as ATEX. Per-import `format`
        // override takes precedence over the platform profile so projects
        // can opt out of compression for atlases that trip block-encoder
        // bugs (very large RDO inputs, mostly-transparent composites).
        let texture_format = resolve_tileset_texture_format(ctx, &settings.texture);
        let premultiply = settings.texture.premultiplied.unwrap_or(true);
        let color_space = settings.texture.color_space.unwrap_or(TextureColorSpace::Srgb);

        let baked = bake_atex_texture(
            rgba.into_raw(),
            img_w,
            img_h,
            AtexBakeOptions {
                max_size: u32::MAX,
                generate_mips: false,
                format: texture_format,
                premultiply,
                input_space: color_space,
            },
        )
        .map_err(|error| AssetRegistryError::Import(error.to_string()))?;

        let primary = acacia_import_core::typed::write_output(
            ctx,
            ctx.asset_id(),
            None,
            <acacia_image::Texture as acacia_core::Asset>::TYPE_NAME,
            &baked.atex,
            Vec::new(),
        )?;

        let normal_image_path =
            resolve_normal_image_path(&source_path, &img_path, settings.texture.normal_map.as_deref())?;
        let normal_emitted = match normal_image_path.as_deref() {
            Some(normal_path) => Some(emit_companion_normal_texture(
                ctx,
                normal_path,
                "normal_atlas.acaciadata",
                texture_format,
            )?),
            None => None,
        };
        let normal_atlas_id = normal_emitted.as_ref().map(|(id, _)| *id);

        // Step 6 & 7: build SpriteEmission list and emit sprites + atlas.
        let emissions: Vec<SpriteEmission> = sliced
            .iter()
            .map(|tile| {
                let [x, y, w, h] = tile.rect;
                SpriteEmission {
                    id_basis: tile.name.clone(),
                    name: tile.name.clone(),
                    rect: acacia_core::engine::rect_between(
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

        let filter = settings.texture.filter.unwrap_or(FilterMode::Nearest);
        let wrap = settings.texture.wrap.unwrap_or(TextureWrapMode::Clamp);
        let common = StoredSpriteCommon {
            pixels_per_unit: resolve_pixels_per_unit(&settings.texture),
            color_space,
            premultiplied: premultiply,
            filter,
            wrap,
            normal_map: normal_atlas_id,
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

        // Step 8 & 9: build StoredTileset2D and write its cache file.
        let atlas_subasset_id = ctx.subasset_id("atlas.acaciadata")?;
        let tileset_subasset_id = ctx.subasset_id("tileset.acaciadata")?;

        let mut stored_tileset = to_stored_tileset_with_normal(&sliced, atlas_subasset_id, normal_atlas_id, tile_size);
        let scenes = store_scene_tiles(
            ctx,
            &descriptor_scene_tiles(&settings.tiles),
            sliced.iter().map(|tile| u32::from(tile.id)),
            &mut stored_tileset,
        )?;
        let tileset_bytes = encode_stored(&stored_tileset)
            .map_err(|err| AssetRegistryError::Import(format!("failed to serialize StoredTileset2D: {err}")))?;
        let mut tileset_deps = vec![atlas_subasset_id];
        if let Some(normal_id) = normal_atlas_id {
            tileset_deps.push(normal_id);
        }
        tileset_deps.extend(scenes);
        let tileset_output = acacia_import_core::typed::write_output(
            ctx,
            tileset_subasset_id,
            Some("tileset.acaciadata".to_string()),
            <acacia_tilemap::Tileset2D as acacia_core::Asset>::TYPE_NAME,
            &tileset_bytes,
            tileset_deps,
        )?;

        // Step 10: assemble ImportResult.
        let mut outputs = Vec::with_capacity(1 + usize::from(normal_emitted.is_some()) + sub_outputs.len() + 1);
        outputs.push(primary);
        if let Some((_, normal_output)) = normal_emitted {
            outputs.push(normal_output);
        }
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
    let scene_tiles = tiled_scene_tiles(&tileset, metadata_dir, Path::new(ctx.asset_root()))?;
    let normal_override = validate_explicit_normal_path(descriptor_dir, texture_settings.normal_map.as_deref())?;
    let color_space = texture_settings.color_space.unwrap_or(TextureColorSpace::Srgb);
    let emitted = emit_tiled_tileset_assets(
        ctx,
        &tileset,
        &image_path,
        normal_override.as_deref(),
        &scene_tiles,
        &TiledTilesetAssetScope::standalone(),
        TiledTilesetTextureSettings {
            format: resolve_tileset_texture_format(ctx, texture_settings),
            color_space,
            premultiplied: texture_settings.premultiplied.unwrap_or(true),
            pixels_per_unit: resolve_pixels_per_unit(texture_settings),
            filter: texture_settings.filter.unwrap_or(FilterMode::Nearest),
            wrap: texture_settings.wrap.unwrap_or(TextureWrapMode::Clamp),
        },
    )?;

    emitted
        .outputs
        .first()
        .ok_or_else(|| AssetRegistryError::Import("Tiled tileset emission produced no texture".to_string()))?;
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

/// The scene tiles the descriptor at `descriptor_path` names: those of its
/// `[[tile]]` entries, or those of the Tiled tileset it points at. A Tiled
/// tileset that does not read names none here; the import reports it.
fn tileset_scene_tiles(
    descriptor_path: &Path,
    asset_root: &Path,
    platform: &str,
) -> Result<Vec<SceneTile>, AssetRegistryError> {
    let descriptor_text = fs::read_to_string(descriptor_path)?;
    let settings = merge_with_defaults(&descriptor_text, platform).map_err(|error| {
        AssetRegistryError::Import(format!(
            "failed to parse tileset descriptor '{}': {error}",
            descriptor_path.display()
        ))
    })?;
    match settings.tileset.mode {
        Some(SlicingMode::TiledJson { source }) => {
            let metadata_path = descriptor_path.parent().unwrap_or(Path::new(".")).join(source);
            let Ok(metadata_text) = fs::read_to_string(&metadata_path) else {
                return Ok(Vec::new());
            };
            let Ok(tileset) = crate::tiled_tileset::from_str(&metadata_text) else {
                return Ok(Vec::new());
            };
            tiled_scene_tiles(&tileset, metadata_path.parent().unwrap_or(Path::new(".")), asset_root)
        }
        Some(SlicingMode::Grid { .. } | SlicingMode::Explicit { .. }) => Ok(descriptor_scene_tiles(&settings.tiles)),
        None => Ok(Vec::new()),
    }
}

fn tileset_source_inputs(
    descriptor_path: &Path,
    asset_root: &Path,
    platform: &str,
) -> Result<Vec<PathBuf>, AssetRegistryError> {
    let descriptor_text = fs::read_to_string(descriptor_path)?;
    let settings = merge_with_defaults(&descriptor_text, platform).map_err(|error| {
        AssetRegistryError::Import(format!(
            "failed to parse tileset descriptor '{}': {error}",
            descriptor_path.display()
        ))
    })?;
    let canonical_root = asset_root.canonicalize().map_err(|error| {
        AssetRegistryError::Import(format!(
            "failed to resolve tileset asset root '{}': {error}",
            asset_root.display()
        ))
    })?;
    match settings.tileset.mode {
        Some(SlicingMode::TiledJson { source }) => tiled_metadata_inputs(
            descriptor_path,
            &canonical_root,
            source.as_str(),
            settings.texture.normal_map.as_deref(),
        ),
        Some(SlicingMode::Grid { .. } | SlicingMode::Explicit { .. }) => {
            let mut inputs = Vec::new();
            if let Some(img_path) = find_sibling_image(descriptor_path) {
                if let Some(normal_path) =
                    resolve_normal_image_path(descriptor_path, &img_path, settings.texture.normal_map.as_deref())?
                {
                    let verified = acacia_import_core::canonical_source_input(
                        &normal_path,
                        &canonical_root,
                        "tileset asset root",
                        "companion normal map",
                    )?;
                    inputs.push(verified);
                }
                inputs.push(img_path);
            }
            Ok(inputs)
        }
        None => Ok(Vec::new()),
    }
}

fn tiled_metadata_inputs(
    descriptor_path: &Path,
    canonical_root: &Path,
    source: &str,
    explicit_normal: Option<&str>,
) -> Result<Vec<PathBuf>, AssetRegistryError> {
    let descriptor_dir = descriptor_path.parent().unwrap_or(Path::new("."));
    let metadata_path = descriptor_dir.join(source);
    let mut inputs = vec![metadata_path.clone()];
    let Ok(metadata_text) = fs::read_to_string(&metadata_path) else {
        return Ok(inputs);
    };
    let Ok(tileset) = crate::tiled_tileset::from_str(&metadata_text) else {
        return Ok(inputs);
    };
    let image_path = metadata_path
        .parent()
        .unwrap_or(Path::new("."))
        .join(tileset.image.source);
    if let Some(normal_path) = resolve_normal_image_path(descriptor_path, &image_path, explicit_normal)? {
        let verified = acacia_import_core::canonical_source_input(
            &normal_path,
            canonical_root,
            "tileset asset root",
            "companion normal map",
        )?;
        inputs.push(verified);
    }
    inputs.push(image_path);
    Ok(inputs)
}

fn validate_explicit_normal_path(
    descriptor_dir: &Path,
    explicit_normal: Option<&str>,
) -> Result<Option<PathBuf>, AssetRegistryError> {
    let Some(raw) = explicit_normal.map(str::trim).filter(|p| !p.is_empty()) else {
        return Ok(None);
    };
    if raw.contains('\\') || Path::new(raw).is_absolute() {
        return Err(AssetRegistryError::Import(format!(
            "companion normal map path '{raw}' must be a forward-slash relative path inside the asset root"
        )));
    }
    Ok(Some(descriptor_dir.join(raw)))
}

/// Resolve an explicit descriptor normal-map path or auto-discover a sibling
/// `<stem>_n.<ext>` / `<stem>_normal.<ext>` file next to `image_path`.
fn resolve_normal_image_path(
    descriptor_path: &Path,
    image_path: &Path,
    explicit_normal: Option<&str>,
) -> Result<Option<PathBuf>, AssetRegistryError> {
    if let Some(path) =
        validate_explicit_normal_path(descriptor_path.parent().unwrap_or(Path::new(".")), explicit_normal)?
    {
        return Ok(Some(path));
    }
    Ok(find_companion_normal_image(image_path))
}

/// Search for a sibling companion normal map next to `image_path`:
/// `<stem>_n.<ext>` first, then `<stem>_normal.<ext>`, trying `image_path`'s
/// own extension before the remaining supported image extensions.
pub(crate) fn find_companion_normal_image(image_path: &Path) -> Option<PathBuf> {
    let parent = image_path.parent()?;
    let stem = image_path.file_stem()?.to_str()?;
    let source_ext = image_path.extension().and_then(|ext| ext.to_str());
    if let Some(ext) = source_ext {
        for suffix in ["_n", "_normal"] {
            let candidate = parent.join(format!("{stem}{suffix}.{ext}"));
            if candidate.symlink_metadata().is_ok() {
                return Some(candidate);
            }
        }
    }
    for ext in IMAGE_EXTENSIONS {
        if source_ext.is_some_and(|src| src.eq_ignore_ascii_case(ext)) {
            continue;
        }
        for suffix in ["_n", "_normal"] {
            let candidate = parent.join(format!("{stem}{suffix}.{ext}"));
            if candidate.symlink_metadata().is_ok() {
                return Some(candidate);
            }
        }
    }
    None
}

/// Decode and bake a companion tileset normal-map image as a linear,
/// straight-alpha ATEX texture subasset.
pub(crate) fn emit_companion_normal_texture(
    ctx: &ImportExecuteRequest,
    normal_path: &Path,
    fragment: &str,
    format: TextureFormatOverride,
) -> Result<(AssetId, ImportOutput), AssetRegistryError> {
    let canonical_root = Path::new(ctx.asset_root()).canonicalize().map_err(|error| {
        AssetRegistryError::Import(format!(
            "failed to resolve tileset asset root '{}': {error}",
            ctx.asset_root()
        ))
    })?;
    let verified_normal = acacia_import_core::canonical_source_input(
        normal_path,
        &canonical_root,
        "tileset asset root",
        "companion normal map",
    )?;
    let bytes = fs::read(&verified_normal).map_err(|error| {
        AssetRegistryError::Import(format!(
            "failed to read companion normal map '{}': {error}",
            verified_normal.display()
        ))
    })?;
    let image = image::load_from_memory(&bytes).map_err(|error| {
        AssetRegistryError::Import(format!(
            "failed to decode companion normal map '{}': {error}",
            normal_path.display()
        ))
    })?;
    let rgba = image.to_rgba8();
    let (width, height) = rgba.dimensions();
    let baked = bake_atex_texture(
        rgba.into_raw(),
        width,
        height,
        AtexBakeOptions {
            max_size: u32::MAX,
            generate_mips: false,
            format,
            premultiply: false,
            input_space: TextureColorSpace::Linear,
        },
    )
    .map_err(|error| AssetRegistryError::Import(error.to_string()))?;
    let normal_id = ctx.subasset_id(fragment)?;
    let output = acacia_import_core::typed::write_output(
        ctx,
        normal_id,
        Some(fragment.to_string()),
        <acacia_image::Texture as acacia_core::Asset>::TYPE_NAME,
        &baked.atex,
        Vec::new(),
    )?;
    Ok((normal_id, output))
}

fn resolve_tileset_texture_format(
    ctx: &ImportExecuteRequest,
    settings: &TilesetTextureSettings,
) -> TextureFormatOverride {
    settings.format.unwrap_or_else(|| ctx.target().texture_format())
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

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "tests/tileset_importer/mod.rs"]
mod tests;
