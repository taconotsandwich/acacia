//! `.spriteatlas` importer.
//!
//! Reads a TOML descriptor that lists source PNGs (possibly via glob),
//! decodes each, rect-packs them onto a single packed page, and emits:
//! - one packed `Texture` (the atlas texture) at the primary `asset_id`
//! - one `StoredSprite` per packed source (with the rect inside the page)
//! - one `StoredTextureAtlas` aggregating the per-sprite metadata
//!
//! Descriptor schema (the `[atlas]` table rejects any other key):
//!
//! ```toml
//! [atlas]
//! max_size = 2048                   # optional, default 2048
//! padding = 1                       # optional, default 1
//! trim = true                       # optional, default true
//! compression = "auto"              # optional, default "auto"
//! color_space = "srgb"              # optional, default "srgb"
//! premultiply = true                # optional, default true
//! filter = "nearest"                # optional, default "nearest"
//! wrap = "clamp"                    # optional, default "clamp"
//! pixels_per_unit = 100.0           # optional, default 100.0
//!
//! [[atlas.sources]]
//! path = "ui/*.png"                 # required, asset-root-relative glob
//! ```
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use acacia_asset::{
    AssetRegistryError, ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest, ImportResult, ImportStage,
    Importer, ImporterMetadata,
};
use acacia_core::{FilterMode, Rect, TextureColorSpace, TextureWrapMode};
use acacia_import_support::sprite_settings::TextureCompression;
use acacia_render2d::DEFAULT_PIXELS_PER_UNIT;
use glam::Vec2;
use serde::Deserialize;

use crate::atlas_pack::{AtlasPackOptions, AtlasPackSprite, alpha_bounds, crop_rgba_rect, pack_and_emit_atlas};

pub const SPRITE_ATLAS_IMPORTER_ALGORITHM: &str = "atex-imgio-binary-value-acaciadata";

#[derive(Debug, Default, Deserialize)]
pub struct SpriteAtlasFile {
    #[serde(default)]
    pub atlas: AtlasSection,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AtlasSection {
    #[serde(default)]
    pub max_size: Option<u32>,
    #[serde(default)]
    pub padding: Option<u32>,
    #[serde(default)]
    pub trim: Option<bool>,
    #[serde(default)]
    pub compression: Option<TextureCompression>,
    #[serde(default)]
    pub color_space: Option<TextureColorSpace>,
    #[serde(default)]
    pub premultiply: Option<bool>,
    #[serde(default)]
    pub filter: Option<FilterMode>,
    #[serde(default)]
    pub wrap: Option<TextureWrapMode>,
    /// Art pixels that span one world unit. `None` keeps the 2D convention of
    /// [`DEFAULT_PIXELS_PER_UNIT`].
    #[serde(default)]
    pub pixels_per_unit: Option<f32>,
    #[serde(default)]
    pub sources: Vec<AtlasSource>,
}

#[derive(Debug, Default, Clone, Deserialize)]
pub struct AtlasSource {
    pub path: String,
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub pivot: Option<[f32; 2]>,
    #[serde(default)]
    pub border: Option<[f32; 4]>,
}

pub struct SpriteAtlasImporter;

impl Importer for SpriteAtlasImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            "sprite-atlas",
            SPRITE_ATLAS_IMPORTER_ALGORITHM,
            "acacia-rendering2d",
            ["spriteatlas"],
            ImportStage::Aggregate,
        )
    }

    fn settings_schema(&self) -> acacia_asset::ImporterSettingsSchema {
        acacia_asset::ImporterSettingsSchema::empty()
    }

    fn analyze(&self, request: &ImportAnalyzeRequest) -> Result<ImportAnalysis, AssetRegistryError> {
        let source = Path::new(request.source_path());
        let asset_dir = Path::new(request.asset_root());
        let file = read_sprite_atlas_file(source)?;
        let source_inputs = resolve_sources(asset_dir, &file.atlas.sources)?
            .into_iter()
            .map(|(path, _meta)| path)
            .collect();
        Ok(ImportAnalysis::new(self.metadata().algorithm_version)?.with_source_inputs(source_inputs)?)
    }

    fn execute(
        &self,
        ctx: &ImportExecuteRequest,
        _progress: &mut dyn acacia_asset::ImportProgressSink,
    ) -> Result<ImportResult, AssetRegistryError> {
        let source_path = PathBuf::from(ctx.source_path());
        let file = read_sprite_atlas_file(&source_path)?;

        let asset_root = PathBuf::from(ctx.asset_root());

        let resolved_sources = resolve_sources(&asset_root, &file.atlas.sources)?;
        if resolved_sources.is_empty() {
            return Err(AssetRegistryError::Import(format!(
                "atlas '{}' resolved zero source images",
                source_path.display()
            )));
        }

        let trim_each = file.atlas.trim.unwrap_or(true);
        let options = AtlasPackOptions {
            max_size: file.atlas.max_size.unwrap_or(2048),
            padding: file.atlas.padding.unwrap_or(1),
            compression: file.atlas.compression.unwrap_or(TextureCompression::Auto),
            color_space: file.atlas.color_space.unwrap_or(TextureColorSpace::Srgb),
            premultiply: file.atlas.premultiply.unwrap_or(true),
            filter: file.atlas.filter.unwrap_or(FilterMode::Nearest),
            wrap: file.atlas.wrap.unwrap_or(TextureWrapMode::Clamp),
            pixels_per_unit: file.atlas.pixels_per_unit.unwrap_or(DEFAULT_PIXELS_PER_UNIT),
        };

        let mut sprites: Vec<AtlasPackSprite> = Vec::with_capacity(resolved_sources.len());
        for (path, meta) in &resolved_sources {
            let bytes = fs::read(path)?;
            let dynamic = image::load_from_memory(&bytes).map_err(|err| {
                AssetRegistryError::Import(format!("failed to decode atlas source '{}': {err}", path.display()))
            })?;
            let rgba = dynamic.to_rgba8();
            let (w, h) = rgba.dimensions();
            if w == 0 || h == 0 {
                continue;
            }
            let id_basis = stable_id_basis(path, meta.id.as_deref());
            let name = meta.name.clone().unwrap_or_else(|| id_basis.clone());
            let pivot = meta.pivot.map_or(Vec2::new(0.5, 0.5), |p| Vec2::new(p[0], p[1]));

            if trim_each {
                let Some((min, max)) = alpha_bounds(rgba.as_raw(), w, h) else {
                    continue;
                };
                let trim_w = max[0] + 1 - min[0];
                let trim_h = max[1] + 1 - min[1];
                let cropped = crop_rgba_rect(rgba.as_raw(), w, h, [min[0], min[1], trim_w, trim_h]).map_err(|err| {
                    AssetRegistryError::Import(format!("failed to crop atlas source '{}': {err}", path.display()))
                })?;
                let trim_rect = Some(Rect::from_min_max(
                    Vec2::new(min[0] as f32, min[1] as f32),
                    Vec2::new((max[0] + 1) as f32, (max[1] + 1) as f32),
                ));
                sprites.push(AtlasPackSprite {
                    id_basis,
                    name,
                    width: trim_w,
                    height: trim_h,
                    rgba: cropped,
                    trim_rect,
                    pivot,
                    border: meta.border,
                });
            } else {
                sprites.push(AtlasPackSprite {
                    id_basis,
                    name,
                    width: w,
                    height: h,
                    rgba: rgba.into_raw(),
                    trim_rect: None,
                    pivot,
                    border: meta.border,
                });
            }
        }

        pack_and_emit_atlas(ctx, &source_path, &sprites, &options)
    }
}

fn read_sprite_atlas_file(source: &Path) -> Result<SpriteAtlasFile, AssetRegistryError> {
    let text = fs::read_to_string(source)?;
    let file: SpriteAtlasFile = toml::from_str(&text).map_err(|error| {
        AssetRegistryError::Import(format!("failed to parse sprite atlas '{}': {error}", source.display()))
    })?;
    if let Some(pixels_per_unit) = file.atlas.pixels_per_unit
        && (!pixels_per_unit.is_finite() || pixels_per_unit <= 0.0)
    {
        return Err(AssetRegistryError::Import(format!(
            "failed to parse sprite atlas '{}': \
                 atlas.pixels_per_unit must be finite and greater than zero",
            source.display()
        )));
    }
    Ok(file)
}

fn resolve_sources(
    asset_root: &Path,
    sources: &[AtlasSource],
) -> Result<Vec<(PathBuf, AtlasSource)>, AssetRegistryError> {
    let mut out: Vec<(PathBuf, AtlasSource)> = Vec::new();
    let mut seen: BTreeSet<PathBuf> = BTreeSet::new();
    for source in sources {
        let source_pattern = Path::new(&source.path);
        if source_pattern.as_os_str().is_empty()
            || source_pattern.is_absolute()
            || source_pattern.components().any(|component| {
                matches!(
                    component,
                    std::path::Component::Prefix(_)
                        | std::path::Component::RootDir
                        | std::path::Component::CurDir
                        | std::path::Component::ParentDir
                )
            })
        {
            return Err(AssetRegistryError::Import(format!(
                "atlas source '{}' must be a normalized asset-root-relative pattern",
                source.path
            )));
        }
        let pattern_path = asset_root.join(source_pattern);
        let pattern = pattern_path.to_string_lossy().to_string();
        let mut matched = Vec::new();
        match glob::glob(&pattern) {
            Ok(iter) => {
                for entry in iter {
                    let path = entry
                        .map_err(|err| AssetRegistryError::Import(format!("atlas glob '{}' error: {err}", pattern)))?;
                    if path.is_file() {
                        matched.push(path);
                    }
                }
            }
            Err(err) => {
                return Err(AssetRegistryError::Import(format!(
                    "atlas glob '{}' invalid: {err}",
                    pattern
                )));
            }
        }
        if matched.is_empty() {
            return Err(AssetRegistryError::Import(format!(
                "atlas source '{}' resolved to no files",
                source.path
            )));
        }
        matched.sort();
        for path in matched {
            if seen.insert(path.clone()) {
                let mut meta = AtlasSource {
                    path: source.path.clone(),
                    id: source.id.clone(),
                    name: source.name.clone(),
                    pivot: source.pivot,
                    border: source.border,
                };
                if meta.name.is_none() {
                    meta.name = path.file_stem().and_then(|s| s.to_str()).map(|s| s.to_string());
                }
                out.push((path, meta));
            }
        }
    }
    Ok(out)
}

fn stable_id_basis(path: &Path, explicit_id: Option<&str>) -> String {
    if let Some(id) = explicit_id {
        return id.to_string();
    }
    path.file_stem()
        .and_then(|s| s.to_str())
        .map(|s| s.to_string())
        .unwrap_or_else(|| "sprite".to_string())
}

#[cfg(test)]
#[path = "tests/sprite_atlas_importer/mod.rs"]
mod tests;
