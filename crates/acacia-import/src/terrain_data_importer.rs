//! Importer for pre-encoded terrain tiles (`.terrain-tile`, copy-through)
//! plus the source-image conversion path documented on
//! [`try_import_terrain_source_image`].

use std::fs;
use std::path::{Path, PathBuf};

use acacia_asset::{
    hash_file, AssetRegistryError, ImportContext, ImportOutput, ImportResult, ImportStage,
    Importer, ImporterMetadata,
};

use crate::terrain_settings::{TerrainImportRole, TerrainImportSettings};

pub const TERRAIN_TILE_IMPORTER_V1: &str = "v1";

pub struct TerrainTileImporter;

impl Importer for TerrainTileImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            "terrain-tile",
            TERRAIN_TILE_IMPORTER_V1,
            "acacia-terrain",
            ["terrain-tile"],
            ImportStage::Source,
        )
    }

    fn settings_schema(&self) -> acacia_asset::ImporterSettingsSchema {
        acacia_asset::ImporterSettingsSchema::empty()
    }

    fn import(&self, ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
        let source = Path::new(&ctx.source_path);
        let output_path_str = ctx.cache_path(ctx.asset_id);
        let output_path = Path::new(&output_path_str).to_path_buf();
        if let Some(parent) = output_path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(source, &output_path)?;

        let output_hash = hash_file(&output_path)?;
        let extension = source
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if extension != "terrain-tile" {
            return Err(AssetRegistryError::Import(format!(
                "terrain tile importer does not support extension '{extension}'"
            )));
        }

        Ok(ImportResult::single(
            ctx.asset_id,
            "TerrainTileData".to_string(),
            output_path.to_string_lossy().to_string(),
            output_hash,
            std::mem::take(&mut ctx.dependencies),
        ))
    }
}

/// Checks the source for a `.terrainimport` sidecar declaring `role =
/// "heightmap"`; when present, converts the source (plus any
/// sidecar-declared splatmap / hole-mask / detail-density companions) into a
/// `.terrain-tile` blob via `acacia_terrain_import::import_tile`, instead of
/// the ordinary texture pipeline. Called from [`crate::image_importer`]
/// (which owns the `png`/`tiff`/`exr`/... extensions in the importer
/// registry — see the module docs there for why the routing lives on the
/// caller side rather than as a registry entry of its own).
///
/// Returns `Ok(None)` when the source carries no terrain sidecar, or when
/// its role is not `heightmap` (the other roles are reserved for a future
/// standalone-companion workflow — see `terrain_settings` module docs).
/// Pre-flight fingerprint inputs for a potential terrain source image: the
/// `.terrainimport` sidecar itself plus any companion images it names.
/// Mirrors `SpriteAtlasImporter::analyze`'s pre-resolution rule: the
/// pre-flight fingerprint must cover the same dynamic inputs `import`
/// registers via `ctx.add_fingerprint_input`, or the pipeline reimports the asset
/// on every pass. Failures are silent (the sidecar path is still returned,
/// so a fixed sidecar re-fingerprints) — the real import reports parse
/// errors with full context.
pub(crate) fn terrain_fingerprint_inputs(source: &Path) -> Vec<PathBuf> {
    let mut inputs = Vec::new();
    let Some(sidecar) = crate::terrain_settings::sidecar_path(source) else {
        return inputs;
    };
    inputs.push(sidecar);
    let Ok(Some(settings)) = TerrainImportSettings::load_for_source(source) else {
        return inputs;
    };
    if settings.role != TerrainImportRole::Heightmap {
        return inputs;
    }
    let base_dir = source.parent().unwrap_or_else(|| Path::new("."));
    for relative in &settings.splatmaps {
        inputs.push(base_dir.join(relative));
    }
    if let Some(relative) = &settings.holes {
        inputs.push(base_dir.join(relative));
    }
    if let Some(relative) = &settings.detail_density {
        inputs.push(base_dir.join(relative));
    }
    inputs
}

pub(crate) fn try_import_terrain_source_image(
    ctx: &mut ImportContext,
) -> Result<Option<ImportResult>, AssetRegistryError> {
    let source = Path::new(&ctx.source_path).to_path_buf();
    let Some(settings) = TerrainImportSettings::load_for_source(&source)? else {
        return Ok(None);
    };
    if settings.role != TerrainImportRole::Heightmap {
        return Ok(None);
    }

    let base_dir = source
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf();
    let heightmap = acacia_terrain_import::load_image(&source, "heightmap").map_err(import_err)?;

    let mut splatmaps = Vec::with_capacity(settings.splatmaps.len());
    for relative in &settings.splatmaps {
        let path = base_dir.join(relative);
        ctx.add_fingerprint_input(path.clone());
        splatmaps.push(acacia_terrain_import::load_image(&path, "splatmap").map_err(import_err)?);
    }

    let hole_mask = match &settings.holes {
        Some(relative) => {
            let path = base_dir.join(relative);
            ctx.add_fingerprint_input(path.clone());
            Some(acacia_terrain_import::load_image(&path, "hole_mask").map_err(import_err)?)
        }
        None => None,
    };

    let detail_density = match &settings.detail_density {
        Some(relative) => {
            let path = base_dir.join(relative);
            ctx.add_fingerprint_input(path.clone());
            Some(acacia_terrain_import::load_image(&path, "detail_density").map_err(import_err)?)
        }
        None => None,
    };

    let format = settings.format.unwrap_or_default();
    let r32_height_range = acacia_terrain_import::resolve_r32_height_range(
        settings.r32_min_height,
        settings.r32_max_height,
    )
    .map_err(import_err)?;
    let hole_threshold = settings.hole_threshold.unwrap_or(127);

    let output_path_str = ctx.cache_path(ctx.asset_id);
    let output_path = Path::new(&output_path_str).to_path_buf();
    if let Some(parent) = output_path.parent() {
        fs::create_dir_all(parent)?;
    }

    if let Some(split) = settings.split {
        let outputs = import_split_tiles(
            ctx,
            split,
            &settings,
            format,
            r32_height_range,
            hole_threshold,
            &heightmap,
            &splatmaps,
            hole_mask.as_ref(),
            detail_density.as_ref(),
        )?;
        return Ok(Some(ImportResult { outputs }));
    }

    let input = acacia_terrain_import::TileImportInput {
        coord: glam::UVec2::new(settings.tile_x.unwrap_or(0), settings.tile_y.unwrap_or(0)),
        resolution: settings.resolution,
        heightmap_format: format.into(),
        height_range: (settings.height_range[0], settings.height_range[1]),
        tile_world_size: settings.tile_world_size,
        r32_height_range,
        heightmap,
        splatmaps,
        hole_mask,
        hole_threshold,
        detail_density,
    };
    let bytes = acacia_terrain_import::import_tile(input).map_err(import_err)?;
    fs::write(&output_path, &bytes)?;
    let output_hash = hash_file(&output_path)?;

    Ok(Some(ImportResult::single(
        ctx.asset_id,
        "TerrainTileData".to_string(),
        output_path.to_string_lossy().to_string(),
        output_hash,
        std::mem::take(&mut ctx.dependencies),
    )))
}

/// Convert one master image set into `split x split` tiles. Tile `(0, 0)` is
/// the primary output (`subasset: None`, the source asset id) — the pipeline
/// requires the source id to appear in the manifest so its skip/stale check
/// works (`operations.rs` keys `needs_reimport` on the source id). The
/// remaining tiles are subassets addressed as
/// `<source>#tile/x{X}-y{Y}.terrain-tile`, each
/// written to its own id-keyed cache path, mirroring the mesh-plus-materials
/// multi-output convention.
#[allow(clippy::too_many_arguments)]
fn import_split_tiles(
    ctx: &ImportContext,
    split: u32,
    settings: &TerrainImportSettings,
    format: crate::terrain_settings::TerrainHeightmapFormat,
    r32_height_range: Option<(f32, f32)>,
    hole_threshold: u8,
    heightmap: &image::DynamicImage,
    splatmaps: &[image::DynamicImage],
    hole_mask: Option<&image::DynamicImage>,
    detail_density: Option<&image::DynamicImage>,
) -> Result<Vec<ImportOutput>, AssetRegistryError> {
    let resolution = settings.resolution;
    let h_tiles = acacia_terrain_import::split_master_image(heightmap, split, resolution)
        .map_err(import_err)?;
    let splat_tile_sets: Vec<Vec<_>> = splatmaps
        .iter()
        .map(|s| acacia_terrain_import::split_master_image(s, split, resolution))
        .collect::<Result<_, _>>()
        .map_err(import_err)?;
    let hole_tiles = hole_mask
        .map(|m| acacia_terrain_import::split_master_image(m, split, resolution))
        .transpose()
        .map_err(import_err)?;
    let detail_tiles = detail_density
        .map(|d| acacia_terrain_import::split_master_image(d, split, resolution))
        .transpose()
        .map_err(import_err)?;

    let mut outputs = Vec::with_capacity(h_tiles.len());
    for (i, tile_height) in h_tiles.into_iter().enumerate() {
        let i = i as u32;
        let x = i % split;
        let y = i / split;
        let tile_splatmaps: Vec<_> = splat_tile_sets
            .iter()
            .map(|set| set[i as usize].clone())
            .collect();
        let tile_hole = hole_tiles.as_ref().map(|set| set[i as usize].clone());
        let tile_detail = detail_tiles.as_ref().map(|set| set[i as usize].clone());

        let input = acacia_terrain_import::TileImportInput {
            coord: glam::UVec2::new(x, y),
            resolution,
            heightmap_format: format.into(),
            height_range: (settings.height_range[0], settings.height_range[1]),
            tile_world_size: settings.tile_world_size,
            r32_height_range,
            heightmap: tile_height,
            splatmaps: tile_splatmaps,
            hole_mask: tile_hole,
            hole_threshold,
            detail_density: tile_detail,
        };
        let bytes = acacia_terrain_import::import_tile(input).map_err(import_err)?;

        let (tile_asset_id, subasset) = if i == 0 {
            (ctx.asset_id, None)
        } else {
            let fragment = format!("tile/x{x}-y{y}.terrain-tile");
            (ctx.subasset_id(&fragment), Some(fragment))
        };
        let tile_output_path = PathBuf::from(ctx.cache_path(tile_asset_id));
        fs::write(&tile_output_path, &bytes)?;
        let output_hash = hash_file(&tile_output_path)?;

        outputs.push(ImportOutput {
            asset_id: tile_asset_id,
            subasset,
            type_name: "TerrainTileData".to_string(),
            output_path: tile_output_path.to_string_lossy().to_string(),
            output_hash,
            dependencies: Vec::new(),
        });
    }
    Ok(outputs)
}

fn import_err(err: acacia_terrain_import::ImportError) -> AssetRegistryError {
    AssetRegistryError::Import(err.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_asset::ImportContext;
    use acacia_core::AssetId;
    use std::collections::HashMap;

    fn make_ctx(cache_dir: &Path, source: &Path) -> ImportContext {
        ImportContext {
            asset_id: AssetId::new(),
            source_path: source.to_string_lossy().to_string(),
            cache_dir: cache_dir.to_string_lossy().to_string(),
            dependencies: Vec::new(),
            asset_dir: None,
            source_relative_path: None,
            asset_ids_by_path: HashMap::new(),
            fingerprint_inputs: Vec::new(),
            settings: acacia_asset::ImporterSettings::empty(),
            target: Default::default(),
        }
    }

    fn temp() -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!(
            "terrain-data-importer-test-{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&p).expect("mkdir tempdir");
        p
    }

    fn write_heightmap_png(path: &Path, resolution: u32) {
        let img: image::GrayImage = image::ImageBuffer::from_fn(resolution, resolution, |x, y| {
            image::Luma([((x + y * resolution) % 256) as u8])
        });
        image::DynamicImage::ImageLuma8(img)
            .save(path)
            .expect("write heightmap png");
    }

    #[test]
    fn try_import_rejects_sidecar_with_only_r32_min_height() {
        let asset_dir = temp();
        let cache_dir = temp();
        let source = asset_dir.join("height.png");
        write_heightmap_png(&source, 5);
        fs::write(
            source.with_file_name("height.png.terrainimport"),
            "role = \"heightmap\"\nresolution = 5\ntile_world_size = 4.0\nheight_range = [-10.0, 90.0]\nformat = \"r32_float\"\nr32_min_height = -10.0\n",
        )
        .expect("sidecar");

        let mut ctx = make_ctx(&cache_dir, &source);
        let err = match try_import_terrain_source_image(&mut ctx) {
            Err(err) => err,
            Ok(_) => panic!("only-min sidecar must fail to import"),
        };
        let message = err.to_string();
        assert!(
            message
                .contains("--r32-min-height and --r32-max-height must be finite with max >= min"),
            "unexpected message: {message}"
        );

        fs::remove_dir_all(&asset_dir).ok();
        fs::remove_dir_all(&cache_dir).ok();
    }

    #[test]
    fn try_import_rejects_sidecar_with_only_r32_max_height() {
        let asset_dir = temp();
        let cache_dir = temp();
        let source = asset_dir.join("height.png");
        write_heightmap_png(&source, 5);
        fs::write(
            source.with_file_name("height.png.terrainimport"),
            "role = \"heightmap\"\nresolution = 5\ntile_world_size = 4.0\nheight_range = [-10.0, 90.0]\nformat = \"r32_float\"\nr32_max_height = 90.0\n",
        )
        .expect("sidecar");

        let mut ctx = make_ctx(&cache_dir, &source);
        let err = match try_import_terrain_source_image(&mut ctx) {
            Err(err) => err,
            Ok(_) => panic!("only-max sidecar must fail to import"),
        };
        let message = err.to_string();
        assert!(
            message
                .contains("--r32-min-height and --r32-max-height must be finite with max >= min"),
            "unexpected message: {message}"
        );

        fs::remove_dir_all(&asset_dir).ok();
        fs::remove_dir_all(&cache_dir).ok();
    }

    #[test]
    fn try_import_with_both_r32_fields_round_trips_into_import_tile() {
        let asset_dir = temp();
        let cache_dir = temp();
        let resolution = 5u32;
        let source = asset_dir.join("height.png");
        write_heightmap_png(&source, resolution);
        fs::write(
            source.with_file_name("height.png.terrainimport"),
            "role = \"heightmap\"\nresolution = 5\ntile_world_size = 4.0\nheight_range = [-10.0, 90.0]\nformat = \"r32_float\"\nr32_min_height = -10.0\nr32_max_height = 90.0\n",
        )
        .expect("sidecar");

        let mut ctx = make_ctx(&cache_dir, &source);
        let result = try_import_terrain_source_image(&mut ctx)
            .expect("import")
            .expect("terrain result");
        let written = fs::read(&result.outputs[0].output_path).expect("read output blob");

        let expected = acacia_terrain_import::import_tile(acacia_terrain_import::TileImportInput {
            coord: glam::UVec2::new(0, 0),
            resolution,
            heightmap_format: acacia_terrain::HeightmapFormat::R32Float,
            height_range: (-10.0, 90.0),
            tile_world_size: 4.0,
            r32_height_range: Some((-10.0, 90.0)),
            heightmap: image::open(&source).expect("reopen heightmap"),
            splatmaps: Vec::new(),
            hole_mask: None,
            hole_threshold: 127,
            detail_density: None,
        })
        .expect("direct import_tile");
        assert_eq!(
            written, expected,
            "sidecar-driven import must match a direct import_tile call with the same range"
        );

        fs::remove_dir_all(&asset_dir).ok();
        fs::remove_dir_all(&cache_dir).ok();
    }

    #[test]
    fn try_import_with_neither_r32_field_imports_with_none_range() {
        let asset_dir = temp();
        let cache_dir = temp();
        let resolution = 5u32;
        let source = asset_dir.join("height.png");
        write_heightmap_png(&source, resolution);
        fs::write(
            source.with_file_name("height.png.terrainimport"),
            "role = \"heightmap\"\nresolution = 5\ntile_world_size = 4.0\nheight_range = [0.0, 1.0]\n",
        )
        .expect("sidecar");

        let mut ctx = make_ctx(&cache_dir, &source);
        let result = try_import_terrain_source_image(&mut ctx)
            .expect("import")
            .expect("terrain result");
        let written = fs::read(&result.outputs[0].output_path).expect("read output blob");

        let expected = acacia_terrain_import::import_tile(acacia_terrain_import::TileImportInput {
            coord: glam::UVec2::new(0, 0),
            resolution,
            heightmap_format: acacia_terrain::HeightmapFormat::R16Unorm,
            height_range: (0.0, 1.0),
            tile_world_size: 4.0,
            r32_height_range: None,
            heightmap: image::open(&source).expect("reopen heightmap"),
            splatmaps: Vec::new(),
            hole_mask: None,
            hole_threshold: 127,
            detail_density: None,
        })
        .expect("direct import_tile");
        assert_eq!(
            written, expected,
            "sidecar with no r32 fields must import with r32_height_range: None"
        );

        fs::remove_dir_all(&asset_dir).ok();
        fs::remove_dir_all(&cache_dir).ok();
    }

    #[test]
    fn terrain_tile_files_are_typed_for_runtime_loader() {
        let asset_dir = temp();
        let cache_dir = temp();
        let source = asset_dir.join("world-x0-y0.terrain-tile");
        fs::write(&source, b"payload").expect("write source");
        let mut ctx = make_ctx(&cache_dir, &source);
        let result = TerrainTileImporter.import(&mut ctx).expect("import");
        assert_eq!(result.outputs[0].type_name, "TerrainTileData");
    }
}
