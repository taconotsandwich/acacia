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
    AssetRegistryError, ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest, ImportResult,
    ImportStage, Importer, ImporterMetadata,
};
use acacia_render2d::rect2::Rect2;
use acacia_render2d::DEFAULT_PIXELS_PER_UNIT;
use glam::Vec2;
use image::RgbaImage;
use serde::Deserialize;

use acacia_asset::TextureFormatOverride;
use acacia_import_support::compression::{
    compress_mip, premultiply_srgb_bytes, InputColorSpace, ATEX_MAGIC, ATEX_V1,
};
use acacia_import_support::sprite_emit::{
    emit_sprite_outputs, map_color_space, map_filter, map_wrap, StoredSpriteCommon,
};
use acacia_import_support::sprite_settings::{
    TextureColorSpace, TextureCompression, TextureFilter, TextureWrap,
};
use acacia_import_support::sprite_slicing::SpriteEmission;

pub const SPRITE_ATLAS_IMPORTER_ALGORITHM: &str = "atex-binary-value-acaciadata";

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
    pub filter: Option<TextureFilter>,
    #[serde(default)]
    pub wrap: Option<TextureWrap>,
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

    fn analyze(
        &self,
        request: &ImportAnalyzeRequest,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        let source = Path::new(request.source_path());
        let asset_dir = Path::new(request.asset_root());
        let file = read_sprite_atlas_file(source)?;
        let source_inputs = resolve_sources(asset_dir, &file.atlas.sources)?
            .into_iter()
            .map(|(path, _meta)| path)
            .collect();
        Ok(ImportAnalysis::new(self.metadata().algorithm_version)?
            .with_source_inputs(source_inputs)?)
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

        // Decode every source PNG and (optionally) trim.
        let max_size = file.atlas.max_size.unwrap_or(2048);
        let padding = file.atlas.padding.unwrap_or(1);
        let trim_each = file.atlas.trim.unwrap_or(true);
        let premultiply = file.atlas.premultiply.unwrap_or(true);
        let color_space = file.atlas.color_space.unwrap_or(TextureColorSpace::Srgb);
        let compression = file.atlas.compression.unwrap_or(TextureCompression::Auto);
        let filter = file.atlas.filter.unwrap_or(TextureFilter::Nearest);
        let wrap = file.atlas.wrap.unwrap_or(TextureWrap::Clamp);
        let pixels_per_unit = file
            .atlas
            .pixels_per_unit
            .unwrap_or(DEFAULT_PIXELS_PER_UNIT);

        let mut packing_items: Vec<PackingItem> = Vec::with_capacity(resolved_sources.len());
        for (path, meta) in &resolved_sources {
            let bytes = fs::read(path)?;
            let dynamic = image::load_from_memory(&bytes).map_err(|err| {
                AssetRegistryError::Import(format!(
                    "failed to decode atlas source '{}': {err}",
                    path.display()
                ))
            })?;
            let rgba = dynamic.to_rgba8();
            let (w, h) = rgba.dimensions();
            let trim_rect = if trim_each {
                alpha_bounds(&rgba, w, h)
            } else {
                Some(([0, 0], [w.saturating_sub(1), h.saturating_sub(1)]))
            };
            packing_items.push(PackingItem {
                source_path: path.clone(),
                source_meta: meta.clone(),
                rgba,
                trim_rect,
            });
        }

        // Pack via `crunch`. Items with no opaque pixels are skipped.
        let pack_input: Vec<crunch::Item<usize>> = packing_items
            .iter()
            .enumerate()
            .filter_map(|(idx, item)| {
                let trim = item.trim_rect?;
                let w = trim.1[0] + 1 - trim.0[0];
                let h = trim.1[1] + 1 - trim.0[1];
                Some(crunch::Item::new(
                    idx,
                    (w + padding) as usize,
                    (h + padding) as usize,
                    crunch::Rotation::None,
                ))
            })
            .collect();

        let result = crunch::pack_into_po2(max_size as usize, pack_input)
            .map_err(|err| AssetRegistryError::Import(format!("atlas pack failed: {err:?}")))?;

        let page_w = result.w as u32;
        let page_h = result.h as u32;
        let mut page = RgbaImage::new(page_w, page_h);
        // Default page background is transparent black (matches RgbaImage::new).

        let mut emissions: Vec<SpriteEmission> = Vec::with_capacity(packing_items.len());
        for packed in result.items {
            let rect = packed.rect;
            let idx = packed.data;
            let item = &packing_items[idx];
            // Items without a trim rect were filtered out before packing (line ~169),
            // so this branch is unreachable in practice. Skip defensively rather than panic.
            let Some(trim) = item.trim_rect else {
                continue;
            };
            let src_w = trim.1[0] + 1 - trim.0[0];
            let src_h = trim.1[1] + 1 - trim.0[1];
            let dst_x = rect.x as u32;
            let dst_y = rect.y as u32;
            // Copy trimmed pixels into the page.
            for ry in 0..src_h {
                for rx in 0..src_w {
                    let src_x = trim.0[0] + rx;
                    let src_y = trim.0[1] + ry;
                    let pixel = item.rgba.get_pixel(src_x, src_y);
                    page.put_pixel(dst_x + rx, dst_y + ry, *pixel);
                }
            }
            // Build the sprite emission for this source.
            let basis = stable_id_basis(&item.source_path, item.source_meta.id.as_deref());
            let name = item
                .source_meta
                .name
                .clone()
                .unwrap_or_else(|| basis.clone());
            let pivot = item
                .source_meta
                .pivot
                .map(|p| Vec2::new(p[0], p[1]))
                .unwrap_or(Vec2::new(0.5, 0.5));
            let rect = Rect2::new(
                Vec2::new(dst_x as f32, dst_y as f32),
                Vec2::new((dst_x + src_w) as f32, (dst_y + src_h) as f32),
            );
            let trim_rect = if trim_each {
                Some(Rect2::new(
                    Vec2::new(trim.0[0] as f32, trim.0[1] as f32),
                    Vec2::new((trim.1[0] + 1) as f32, (trim.1[1] + 1) as f32),
                ))
            } else {
                None
            };
            emissions.push(SpriteEmission {
                id_basis: basis,
                name,
                rect,
                trim_rect,
                pivot,
                border: item.source_meta.border,
                mesh: None,
                physics: None,
            });
        }

        // Write the packed image as a 1-mip ATEX texture (no mip chain for
        // atlases by default — atlases are nominally rendered 1:1).
        let texture_format = resolve_format(compression, &ctx.target().texture_format());
        let input_space = match color_space {
            TextureColorSpace::Linear => InputColorSpace::Linear,
            TextureColorSpace::Srgb => InputColorSpace::Srgb,
        };
        let rgba_bytes: Vec<u8> = page.into_raw();
        let working_bytes = if premultiply {
            let mut out = rgba_bytes.clone();
            premultiply_srgb_bytes(&mut out);
            out
        } else {
            rgba_bytes
        };
        let mip = compress_mip(&working_bytes, page_w, page_h, texture_format, input_space)
            .map_err(AssetRegistryError::Import)?;
        let pixel_format = mip.format;

        let output_path = ctx.output_path(ctx.asset_id());
        let cache_parent = Path::new(&output_path).parent().ok_or_else(|| {
            AssetRegistryError::Import("atlas cache path has no parent".to_string())
        })?;
        fs::create_dir_all(cache_parent)?;

        let mut data: Vec<u8> = Vec::new();
        data.extend_from_slice(ATEX_MAGIC);
        data.extend_from_slice(&ATEX_V1.to_le_bytes());
        data.extend_from_slice(&page_w.to_le_bytes());
        data.extend_from_slice(&page_h.to_le_bytes());
        data.extend_from_slice(&pixel_format.to_le_bytes());
        data.extend_from_slice(&1u32.to_le_bytes()); // mip count = 1
        let mip_len = mip.data.len() as u32;
        data.extend_from_slice(&mip_len.to_le_bytes());
        data.extend_from_slice(&mip.data);
        fs::write(&output_path, &data)?;

        let primary = acacia_asset::ImportOutput {
            asset_id: ctx.asset_id(),
            subasset: None,
            type_name: "acacia.image.texture".to_string(),
            output_path,
            dependencies: Vec::new(),
        };

        // Emit sprite subassets and the binary atlas record.
        let common = StoredSpriteCommon {
            pixels_per_unit,
            color_space: map_color_space(color_space),
            premultiplied: premultiply,
            filter: map_filter(filter),
            wrap: map_wrap(wrap),
            normal_map: None,
        };
        let mut sub = emit_sprite_outputs(
            ctx,
            ctx.asset_id(),
            "atlas.acaciadata",
            page_w,
            page_h,
            &emissions,
            &common,
        )?;

        let mut outputs = Vec::with_capacity(1 + sub.len());
        outputs.push(primary);
        outputs.append(&mut sub);

        Ok(ImportResult { outputs })
    }
}

fn read_sprite_atlas_file(source: &Path) -> Result<SpriteAtlasFile, AssetRegistryError> {
    let text = fs::read_to_string(source)?;
    let file: SpriteAtlasFile = toml::from_str(&text).map_err(|error| {
        AssetRegistryError::Import(format!(
            "failed to parse sprite atlas '{}': {error}",
            source.display()
        ))
    })?;
    if let Some(pixels_per_unit) = file.atlas.pixels_per_unit {
        if !pixels_per_unit.is_finite() || pixels_per_unit <= 0.0 {
            return Err(AssetRegistryError::Import(format!(
                "failed to parse sprite atlas '{}': \
                 atlas.pixels_per_unit must be finite and greater than zero",
                source.display()
            )));
        }
    }
    Ok(file)
}

struct PackingItem {
    source_path: PathBuf,
    source_meta: AtlasSource,
    rgba: RgbaImage,
    /// `(min_inclusive, max_inclusive)` in pixel coordinates; `None` for fully
    /// transparent sources (skipped by the packer).
    trim_rect: Option<([u32; 2], [u32; 2])>,
}

fn alpha_bounds(rgba: &RgbaImage, w: u32, h: u32) -> Option<([u32; 2], [u32; 2])> {
    let mut min = [u32::MAX; 2];
    let mut max = [0u32; 2];
    let mut any = false;
    for (x, y, pixel) in rgba.enumerate_pixels() {
        if pixel.0[3] > 0 {
            any = true;
            if x < min[0] {
                min[0] = x;
            }
            if y < min[1] {
                min[1] = y;
            }
            if x > max[0] {
                max[0] = x;
            }
            if y > max[1] {
                max[1] = y;
            }
        }
    }
    let _ = (w, h);
    if any {
        Some((min, max))
    } else {
        None
    }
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
                    let path = entry.map_err(|err| {
                        AssetRegistryError::Import(format!("atlas glob '{}' error: {err}", pattern))
                    })?;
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
                    meta.name = path
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .map(|s| s.to_string());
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

fn resolve_format(
    compression: TextureCompression,
    profile_default: &TextureFormatOverride,
) -> TextureFormatOverride {
    match compression {
        TextureCompression::None => TextureFormatOverride::Original,
        TextureCompression::Auto => *profile_default,
        TextureCompression::Bc7 => TextureFormatOverride::Bc,
        TextureCompression::Astc4x4 => TextureFormatOverride::Astc,
        TextureCompression::Etc2 => TextureFormatOverride::Etc2,
    }
}

#[cfg(test)]
#[path = "tests/sprite_atlas_importer/mod.rs"]
mod tests;
