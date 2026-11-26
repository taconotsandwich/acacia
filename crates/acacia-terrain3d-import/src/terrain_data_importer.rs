//! Importer for pre-encoded terrain tiles and source-image conversion.

use std::fs;
use std::path::{Path, PathBuf};

use acacia_asset::{
    AssetRegistryError, ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest, ImportOutput,
    ImportResult, ImportStage, Importer, ImporterMetadata,
};

use acacia_import_support::terrain_settings::{
    TerrainImageFormat as TerrainHeightmapFormat, TerrainImageSettings,
};

pub const TERRAIN_TILE_IMPORTER_ALGORITHM: &str = "typed-payload";

pub struct TerrainTileImporter;

pub(crate) struct TerrainSourceImageImporter;

impl acacia_rendering_import::TerrainImageImporter for TerrainSourceImageImporter {
    fn analyze(
        &self,
        request: &ImportAnalyzeRequest,
        analysis: ImportAnalysis,
        settings: &TerrainImageSettings,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        let inputs = terrain_input_paths(Path::new(request.source_path()), settings);
        Ok(analysis.with_source_inputs(inputs)?)
    }

    fn execute(
        &self,
        request: &ImportExecuteRequest,
        settings: &TerrainImageSettings,
    ) -> Result<ImportResult, AssetRegistryError> {
        import_terrain_source_image(request, settings)
    }
}

impl Importer for TerrainTileImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            "terrain-tile",
            TERRAIN_TILE_IMPORTER_ALGORITHM,
            "acacia-terrain3d",
            ["terrain-tile"],
            ImportStage::Source,
        )
    }

    fn settings_schema(&self) -> acacia_asset::ImporterSettingsSchema {
        acacia_asset::ImporterSettingsSchema::empty()
    }

    fn analyze(
        &self,
        _request: &acacia_asset::ImportAnalyzeRequest,
    ) -> Result<acacia_asset::ImportAnalysis, AssetRegistryError> {
        Ok(acacia_asset::ImportAnalysis::new(
            self.metadata().algorithm_version,
        )?)
    }

    fn execute(
        &self,
        ctx: &ImportExecuteRequest,
        _progress: &mut dyn acacia_asset::ImportProgressSink,
    ) -> Result<ImportResult, AssetRegistryError> {
        let source = Path::new(ctx.source_path());
        let output_path_str = ctx.output_path(ctx.asset_id());
        let output_path = Path::new(&output_path_str).to_path_buf();
        if let Some(parent) = output_path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(source, &output_path)?;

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
            ctx.asset_id(),
            <acacia_terrain::TileData as acacia_core::Asset>::TYPE_NAME.to_string(),
            output_path.to_string_lossy().to_string(),
            ctx.asset_dependencies()
                .iter()
                .map(acacia_asset::ImportAssetDependency::asset_id)
                .collect(),
        ))
    }
}

fn terrain_input_paths(source: &Path, settings: &TerrainImageSettings) -> Vec<PathBuf> {
    let mut inputs = Vec::new();
    let base_dir = source.parent().unwrap_or_else(|| Path::new("."));
    for relative in &settings.splatmaps {
        inputs.push(base_dir.join(relative));
    }
    if !settings.holes.is_empty() {
        inputs.push(base_dir.join(&settings.holes));
    }
    if !settings.detail_density.is_empty() {
        inputs.push(base_dir.join(&settings.detail_density));
    }
    inputs
}

pub(crate) fn import_terrain_source_image(
    ctx: &ImportExecuteRequest,
    settings: &TerrainImageSettings,
) -> Result<ImportResult, AssetRegistryError> {
    let source = Path::new(ctx.source_path()).to_path_buf();
    let base_dir = source
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf();
    let heightmap = acacia_terrain_import::load_image(&source, "heightmap").map_err(import_err)?;

    let mut splatmaps = Vec::with_capacity(settings.splatmaps.len());
    for relative in &settings.splatmaps {
        let path = base_dir.join(relative);
        splatmaps.push(acacia_terrain_import::load_image(&path, "splatmap").map_err(import_err)?);
    }

    let hole_mask = if settings.holes.is_empty() {
        None
    } else {
        let path = base_dir.join(&settings.holes);
        Some(acacia_terrain_import::load_image(&path, "hole_mask").map_err(import_err)?)
    };

    let detail_density = if settings.detail_density.is_empty() {
        None
    } else {
        let path = base_dir.join(&settings.detail_density);
        Some(acacia_terrain_import::load_image(&path, "detail_density").map_err(import_err)?)
    };

    let format = settings.format;
    let r32_height_range = match format {
        TerrainHeightmapFormat::R16Unorm => None,
        TerrainHeightmapFormat::R32Float => acacia_terrain_import::resolve_r32_height_range(
            Some(settings.r32_height_range[0]),
            Some(settings.r32_height_range[1]),
        )
        .map_err(import_err)?,
    };

    let output_path_str = ctx.output_path(ctx.asset_id());
    let output_path = Path::new(&output_path_str).to_path_buf();
    if let Some(parent) = output_path.parent() {
        fs::create_dir_all(parent)?;
    }

    if settings.split > 1 {
        let outputs = import_split_tiles(
            ctx,
            settings.split,
            settings,
            format,
            r32_height_range,
            &heightmap,
            &splatmaps,
            hole_mask.as_ref(),
            detail_density.as_ref(),
        )?;
        return Ok(ImportResult { outputs });
    }

    let input = acacia_terrain_import::TileImportInput {
        coord: glam::UVec2::new(settings.tile_coordinates[0], settings.tile_coordinates[1]),
        resolution: settings.resolution,
        heightmap_format: heightmap_format(format),
        height_range: (settings.height_range[0], settings.height_range[1]),
        tile_world_size: settings.tile_world_size,
        r32_height_range,
        heightmap,
        splatmaps,
        hole_mask,
        hole_threshold: settings.hole_threshold,
        detail_density,
    };
    let bytes = acacia_terrain_import::import_tile(input).map_err(import_err)?;
    fs::write(&output_path, &bytes)?;
    Ok(ImportResult::single(
        ctx.asset_id(),
        <acacia_terrain::TileData as acacia_core::Asset>::TYPE_NAME.to_string(),
        output_path.to_string_lossy().to_string(),
        ctx.asset_dependencies()
            .iter()
            .map(acacia_asset::ImportAssetDependency::asset_id)
            .collect(),
    ))
}

/// Convert one master image set into `split x split` tiles. Tile `(0, 0)` is
/// the primary output (`subasset: None`, the source asset id) — the pipeline
/// requires exactly one primary output matching the action's source asset.
/// The remaining tiles are subassets addressed as
/// `<source>#tile/x{X}-y{Y}.terrain-tile`, each
/// written to its own id-keyed cache path, mirroring the mesh-plus-materials
/// multi-output convention.
#[allow(clippy::too_many_arguments)]
fn import_split_tiles(
    ctx: &ImportExecuteRequest,
    split: u32,
    settings: &TerrainImageSettings,
    format: TerrainHeightmapFormat,
    r32_height_range: Option<(f32, f32)>,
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
    for (tile_index, tile_height) in h_tiles.into_iter().enumerate() {
        let i = u32::try_from(tile_index).map_err(|_| {
            AssetRegistryError::Import("terrain split tile index exceeds u32".to_string())
        })?;
        let x = i % split;
        let y = i / split;
        let coord_x = settings.tile_coordinates[0].checked_add(x).ok_or_else(|| {
            AssetRegistryError::Import("terrain split tile x coordinate overflows u32".to_string())
        })?;
        let coord_y = settings.tile_coordinates[1].checked_add(y).ok_or_else(|| {
            AssetRegistryError::Import("terrain split tile y coordinate overflows u32".to_string())
        })?;
        let tile_splatmaps: Vec<_> = splat_tile_sets
            .iter()
            .map(|set| {
                set.get(tile_index).cloned().ok_or_else(|| {
                    AssetRegistryError::Import(format!(
                        "terrain split splatmap is missing tile {tile_index}"
                    ))
                })
            })
            .collect::<Result<_, _>>()?;
        let tile_hole = hole_tiles
            .as_ref()
            .map(|set| {
                set.get(tile_index).cloned().ok_or_else(|| {
                    AssetRegistryError::Import(format!(
                        "terrain split hole mask is missing tile {tile_index}"
                    ))
                })
            })
            .transpose()?;
        let tile_detail = detail_tiles
            .as_ref()
            .map(|set| {
                set.get(tile_index).cloned().ok_or_else(|| {
                    AssetRegistryError::Import(format!(
                        "terrain split detail density is missing tile {tile_index}"
                    ))
                })
            })
            .transpose()?;

        let input = acacia_terrain_import::TileImportInput {
            coord: glam::UVec2::new(coord_x, coord_y),
            resolution,
            heightmap_format: heightmap_format(format),
            height_range: (settings.height_range[0], settings.height_range[1]),
            tile_world_size: settings.tile_world_size,
            r32_height_range,
            heightmap: tile_height,
            splatmaps: tile_splatmaps,
            hole_mask: tile_hole,
            hole_threshold: settings.hole_threshold,
            detail_density: tile_detail,
        };
        let bytes = acacia_terrain_import::import_tile(input).map_err(import_err)?;

        let (tile_asset_id, subasset) = if i == 0 {
            (ctx.asset_id(), None)
        } else {
            let fragment = format!("tile/x{coord_x}-y{coord_y}.terrain-tile");
            (ctx.subasset_id(&fragment)?, Some(fragment))
        };
        let tile_output_path = PathBuf::from(ctx.output_path(tile_asset_id));
        fs::write(&tile_output_path, &bytes)?;
        outputs.push(ImportOutput {
            asset_id: tile_asset_id,
            subasset,
            type_name: <acacia_terrain::TileData as acacia_core::Asset>::TYPE_NAME.to_string(),
            output_path: tile_output_path.to_string_lossy().to_string(),
            dependencies: Vec::new(),
        });
    }
    Ok(outputs)
}

fn import_err(err: acacia_terrain_import::ImportError) -> AssetRegistryError {
    AssetRegistryError::Import(err.to_string())
}

fn heightmap_format(format: TerrainHeightmapFormat) -> acacia_terrain::HeightmapFormat {
    match format {
        TerrainHeightmapFormat::R16Unorm => acacia_terrain::HeightmapFormat::R16Unorm,
        TerrainHeightmapFormat::R32Float => acacia_terrain::HeightmapFormat::R32Float,
    }
}

#[cfg(test)]
#[path = "tests/terrain_data_importer/mod.rs"]
mod tests;
