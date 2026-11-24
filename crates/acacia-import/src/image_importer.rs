use std::fs;
use std::path::Path;

use acacia_asset::{
    AssetRegistryError, ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest, ImportResult,
    ImportStage, Importer, ImporterMetadata,
};
use acacia_import_support::compression::{
    AtexBakeOptions, InputColorSpace, bake_atex_texture, baked_extent, resolve_texture_format,
    storable_texture_format,
};
#[cfg(feature = "acacia-rendering2d")]
use acacia_import_support::sprite_emit::{
    StoredSpriteCommon, emit_sprite_outputs, map_color_space, map_filter, map_wrap,
};
use acacia_import_support::sprite_settings::TextureColorSpace;
#[cfg(feature = "acacia-rendering2d")]
use acacia_import_support::sprite_slicing::slice_sprites;
use acacia_import_support::terrain_settings::TerrainImageSettings;

use crate::image_import_settings::{
    ImageAssetKind, ImageImportSettings, decode_image_import_settings,
};

#[derive(Default)]
pub struct ImageImporter {
    terrain_importer: Option<Box<dyn TerrainImageImporter>>,
}

pub(crate) trait TerrainImageImporter: Send + Sync + 'static {
    fn analyze(
        &self,
        request: &ImportAnalyzeRequest,
        analysis: ImportAnalysis,
        settings: &TerrainImageSettings,
    ) -> Result<ImportAnalysis, AssetRegistryError>;

    fn execute(
        &self,
        request: &ImportExecuteRequest,
        settings: &TerrainImageSettings,
    ) -> Result<ImportResult, AssetRegistryError>;
}

impl ImageImporter {
    pub(crate) fn with_terrain_importer(
        mut self,
        terrain_importer: impl TerrainImageImporter,
    ) -> Self {
        self.terrain_importer = Some(Box::new(terrain_importer));
        self
    }

    fn terrain_importer(&self) -> Result<&dyn TerrainImageImporter, AssetRegistryError> {
        self.terrain_importer.as_deref().ok_or_else(|| {
            AssetRegistryError::Import(
                "image asset_kind 'terrain' requires package acacia-terrain3d".to_string(),
            )
        })
    }
}

/// Importer algorithm identity for ATEX textures and binary-value sprite metadata.
pub const IMAGE_IMPORTER_ALGORITHM: &str = "atex-straight-texture-whole-blocks-acaciadata";

impl Importer for ImageImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            "image",
            IMAGE_IMPORTER_ALGORITHM,
            "acacia-rendering",
            [
                "png", "jpg", "jpeg", "tga", "bmp", "hdr", "exr", "webp", "tif", "tiff",
            ],
            ImportStage::Source,
        )
    }

    fn settings_schema(&self) -> acacia_asset::ImporterSettingsSchema {
        crate::image_import_settings::image_import_settings_schema()
    }

    fn analyze(
        &self,
        request: &ImportAnalyzeRequest,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        let settings = decode_image_import_settings(request.settings())?;
        let analysis = ImportAnalysis::new(self.metadata().algorithm_version)?;
        match settings.asset_kind {
            ImageAssetKind::Texture => Ok(analysis),
            ImageAssetKind::Sprite => {
                #[cfg(feature = "acacia-rendering2d")]
                if !settings.texture.sibling_normal.is_empty() {
                    return Ok(analysis.with_resolved_asset_references(
                        request,
                        [settings.texture.sibling_normal],
                    )?);
                }
                Ok(analysis)
            }
            ImageAssetKind::Terrain => {
                self.terrain_importer()?
                    .analyze(request, analysis, &settings.terrain)
            }
        }
    }

    fn execute(
        &self,
        ctx: &ImportExecuteRequest,
        _progress: &mut dyn acacia_asset::ImportProgressSink,
    ) -> Result<ImportResult, AssetRegistryError> {
        let settings = decode_image_import_settings(ctx.settings())?;
        match settings.asset_kind {
            ImageAssetKind::Terrain => {
                return self.terrain_importer()?.execute(ctx, &settings.terrain);
            }
            ImageAssetKind::Texture | ImageAssetKind::Sprite => {}
        }
        import_texture_or_sprite(ctx, &settings)
    }
}

fn import_texture_or_sprite(
    ctx: &ImportExecuteRequest,
    settings: &ImageImportSettings,
) -> Result<ImportResult, AssetRegistryError> {
    let max_size = ctx
        .target()
        .max_texture_size()
        .min(settings.texture.max_size);
    // Only a sprite records that its pixels are premultiplied. A texture
    // carries no such mark and its consumers (UI images, materials,
    // billboards) blend straight, so a texture keeps its pixels.
    let premultiply =
        settings.texture.premultiply && matches!(settings.asset_kind, ImageAssetKind::Sprite);
    let input_color_space = match settings.texture.color_space {
        TextureColorSpace::Srgb => InputColorSpace::Srgb,
        TextureColorSpace::Linear => InputColorSpace::Linear,
    };

    let bytes = fs::read(ctx.source_path())?;
    let dynamic = image::load_from_memory(&bytes)
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error.to_string()))?;
    let rgba = dynamic.to_rgba8();
    let (source_width, source_height) = rgba.dimensions();
    let (width, height) = baked_extent(source_width, source_height, max_size);
    let texture_format = storable_texture_format(
        resolve_texture_format(ctx.target().texture_format(), settings.texture.compression),
        width,
        height,
    );
    let baked = bake_atex_texture(
        rgba.into_raw(),
        source_width,
        source_height,
        AtexBakeOptions {
            max_size,
            generate_mips: settings.texture.generate_mips,
            format: texture_format,
            premultiply,
            input_space: input_color_space,
        },
    )
    .map_err(AssetRegistryError::Import)?;

    let output_path = ctx.output_path(ctx.asset_id());
    let cache_parent = Path::new(&output_path)
        .parent()
        .ok_or_else(|| AssetRegistryError::Import("cache path has no parent".to_string()))?;
    fs::create_dir_all(cache_parent)?;

    fs::write(&output_path, &baked.atex)?;
    let dependencies: Vec<acacia_core::AssetId> = ctx
        .asset_dependencies()
        .iter()
        .map(acacia_asset::ImportAssetDependency::asset_id)
        .collect();
    let primary = acacia_asset::ImportOutput {
        asset_id: ctx.asset_id(),
        subasset: None,
        type_name: <acacia_image::Texture as acacia_core::Asset>::TYPE_NAME.to_string(),
        output_path,
        dependencies: dependencies.clone(),
    };

    if matches!(settings.asset_kind, ImageAssetKind::Texture) {
        return Ok(ImportResult {
            outputs: vec![primary],
        });
    }

    #[cfg(not(feature = "acacia-rendering2d"))]
    {
        Err(AssetRegistryError::Import(
            "image asset_kind 'sprite' requires package acacia-rendering2d".to_string(),
        ))
    }

    #[cfg(feature = "acacia-rendering2d")]
    {
        let emissions = slice_sprites(width, height, &baked.rgba, &settings.sprite)
            .map_err(AssetRegistryError::Import)?;
        let normal_map = if settings.texture.sibling_normal.is_empty() {
            None
        } else {
            let reference = &settings.texture.sibling_normal;
            let id = ctx.resolve_asset_reference(reference).ok_or_else(|| {
                AssetRegistryError::Import(format!(
                    "sprite '{}' sibling_normal '{}' did not resolve",
                    ctx.source_path(),
                    reference
                ))
            })?;
            Some(id)
        };
        let common = StoredSpriteCommon {
            pixels_per_unit: settings.sprite.pixels_per_unit,
            color_space: map_color_space(settings.texture.color_space),
            premultiplied: premultiply,
            filter: map_filter(settings.texture.filter),
            wrap: map_wrap(settings.texture.wrap),
            normal_map,
        };
        let mut subasset_outputs = emit_sprite_outputs(
            ctx,
            ctx.asset_id(),
            "atlas.acaciadata",
            width,
            height,
            &emissions,
            &common,
        )?;

        let mut outputs = Vec::with_capacity(1 + subasset_outputs.len());
        outputs.push(primary);
        outputs.append(&mut subasset_outputs);

        Ok(ImportResult { outputs })
    }
}

#[cfg(test)]
#[path = "tests/image_importer/mod.rs"]
mod tests;
