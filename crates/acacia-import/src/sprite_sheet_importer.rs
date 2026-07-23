//! `.spritesheet` importer for TexturePacker / ShoeBox JSON sprite sheets.
//!
//! A `.spritesheet` source is a small TOML descriptor that points at a
//! pre-packed sprite-sheet PNG and its JSON metadata sibling. This mirrors
//! the existing `.spriteatlas` authoring pattern: one TOML descriptor per
//! sheet, so the JSON file's extension does not need to be claimed by an
//! importer (which would collide with arbitrary project JSON).
//!
//! Descriptor schema:
//!
//! ```toml
//! [sheet]
//! image = "characters.png"          # required, relative to descriptor
//! metadata = "characters.json"      # required, TexturePacker or ShoeBox JSON
//! format = "auto"                   # optional override; see [`SheetFormat`]
//! pixels_per_unit = 100.0           # optional, default 100.0
//! ```
//!
//! Supported metadata variants:
//! - TexturePacker "JSON-Array" (`frames` is a JSON array).
//! - TexturePacker "JSON-Hash" (`frames` is a JSON object keyed by name).
//! - ShoeBox "JSON-Hash" (essentially identical to TexturePacker's hash).
//!
//! Output: one `Image` (the source PNG, passed through `compress_mip`),
//! one `StoredSprite` per frame, and one `StoredTextureAtlas` aggregating
//! the frame rects. No animations are emitted — TexturePacker has no tag
//! concept.

use std::fs;
use std::path::{Path, PathBuf};

use acacia_asset::{
    hash_bytes, AssetRegistryError, ImportAnalysis, ImportContext, ImportOutput, ImportResult,
    ImportStage, Importer, ImporterMetadata,
};
use acacia_render2d::rect2::Rect2;
use glam::Vec2;
use image::GenericImageView;
use serde::Deserialize;

use acacia_import_support::compression::{
    compress_mip, premultiply_srgb_bytes, InputColorSpace, ATEX_MAGIC, ATEX_V1,
};
use acacia_import_support::sprite_emit::{
    emit_sprite_outputs, map_color_space, map_filter, map_wrap, StoredSpriteCommon,
};
use acacia_import_support::sprite_settings::{SidecarColorSpace, SidecarFilter, SidecarWrap};
use acacia_import_support::sprite_slicing::SpriteEmission;

pub const SPRITE_SHEET_IMPORTER_FINGERPRINT: &str = "binary-value";

#[derive(Debug, Deserialize)]
pub struct SpriteSheetDescriptor {
    pub sheet: SheetSection,
}

#[derive(Debug, Deserialize)]
pub struct SheetSection {
    pub image: String,
    pub metadata: String,
    #[serde(default)]
    pub format: Option<SheetFormat>,
    #[serde(default)]
    pub pixels_per_unit: Option<f32>,
}

#[derive(Debug, Default, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum SheetFormat {
    #[default]
    Auto,
    TexturepackerArray,
    TexturepackerHash,
    ShoeboxJsonHash,
}

pub struct SpriteSheetImporter;

impl Importer for SpriteSheetImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            "sprite-sheet",
            SPRITE_SHEET_IMPORTER_FINGERPRINT,
            "acacia-render2d",
            ["spritesheet"],
            ImportStage::Aggregate,
        )
    }

    fn settings_schema(&self) -> acacia_asset::ImporterSettingsSchema {
        acacia_asset::ImporterSettingsSchema::empty()
    }

    fn analyze(
        &self,
        source: &Path,
        _asset_dir: &Path,
        _settings: &acacia_asset::ImporterSettings,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        let text = fs::read_to_string(source)?;
        let descriptor = toml::from_str::<SpriteSheetDescriptor>(&text).map_err(|error| {
            AssetRegistryError::Import(format!(
                "failed to parse sprite sheet '{}': {error}",
                source.display()
            ))
        })?;
        let dir = source
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| PathBuf::from("."));
        Ok(ImportAnalysis {
            fingerprint_inputs: vec![
                dir.join(&descriptor.sheet.image),
                dir.join(&descriptor.sheet.metadata),
            ],
            claimed_sources: Vec::new(),
        })
    }

    fn import(&self, ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
        let source_path = PathBuf::from(&ctx.source_path);
        let descriptor_dir = source_path
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| PathBuf::from("."));

        let toml_text = fs::read_to_string(&source_path)?;
        let descriptor: SpriteSheetDescriptor = toml::from_str(&toml_text).map_err(|err| {
            AssetRegistryError::Import(format!(
                "failed to parse '{}': {err}",
                source_path.display()
            ))
        })?;

        let image_path = descriptor_dir.join(&descriptor.sheet.image);
        let metadata_path = descriptor_dir.join(&descriptor.sheet.metadata);
        ctx.add_fingerprint_input(image_path.clone());
        ctx.add_fingerprint_input(metadata_path.clone());

        let image_bytes = fs::read(&image_path).map_err(|err| {
            AssetRegistryError::Import(format!(
                "failed to read sheet image '{}': {err}",
                image_path.display()
            ))
        })?;
        let dynamic = image::load_from_memory(&image_bytes).map_err(|err| {
            AssetRegistryError::Import(format!(
                "failed to decode sheet image '{}': {err}",
                image_path.display()
            ))
        })?;
        let (image_w, image_h) = dynamic.dimensions();
        let rgba = dynamic.to_rgba8();

        let metadata_text = fs::read_to_string(&metadata_path).map_err(|err| {
            AssetRegistryError::Import(format!(
                "failed to read sheet metadata '{}': {err}",
                metadata_path.display()
            ))
        })?;
        let format = descriptor.sheet.format.unwrap_or(SheetFormat::Auto);
        let parsed = parse_metadata(&metadata_text, format).map_err(|msg| {
            AssetRegistryError::Import(format!(
                "failed to parse sheet metadata '{}': {msg}",
                metadata_path.display()
            ))
        })?;

        if parsed.frames.is_empty() {
            return Err(AssetRegistryError::Import(format!(
                "sheet metadata '{}' contains no frames",
                metadata_path.display()
            )));
        }

        // Build SpriteEmissions in iteration order. Names are taken from the
        // metadata `filename` field (file stem) to keep stable subasset ids
        // across runs.
        let mut emissions: Vec<SpriteEmission> = Vec::with_capacity(parsed.frames.len());
        for frame in &parsed.frames {
            let rect = Rect2::new(
                Vec2::new(frame.frame.x as f32, frame.frame.y as f32),
                Vec2::new(
                    (frame.frame.x + frame.frame.w) as f32,
                    (frame.frame.y + frame.frame.h) as f32,
                ),
            );
            let trim_rect = if frame.trimmed.unwrap_or(false) {
                let ssz = frame.sprite_source_size.unwrap_or(FrameRect {
                    x: 0,
                    y: 0,
                    w: frame.frame.w,
                    h: frame.frame.h,
                });
                Some(Rect2::new(
                    Vec2::new(ssz.x as f32, ssz.y as f32),
                    Vec2::new((ssz.x + ssz.w) as f32, (ssz.y + ssz.h) as f32),
                ))
            } else {
                None
            };
            let pivot = frame
                .pivot
                .map(|p| Vec2::new(p.x, p.y))
                .unwrap_or(Vec2::new(0.5, 0.5));
            let id_basis = sanitize_basis(&frame.filename);
            let name = frame.filename.clone();
            emissions.push(SpriteEmission {
                id_basis,
                name,
                rect,
                trim_rect,
                pivot,
                border: None,
                mesh: None,
                physics: None,
            });
        }

        // Encode the source PNG as an ATEX texture (single mip, premultiplied,
        // sRGB). Matches the per-atlas defaults used by the .spriteatlas path.
        let texture_format = ctx.target.texture_format();
        let mut working_bytes = rgba.as_raw().to_vec();
        premultiply_srgb_bytes(&mut working_bytes);
        let mip = compress_mip(
            &working_bytes,
            image_w,
            image_h,
            texture_format,
            InputColorSpace::Srgb,
        )
        .map_err(AssetRegistryError::Import)?;
        let pixel_format = mip.format;

        let cache_bin = ctx.cache_path(ctx.asset_id);
        let cache_bin_path = Path::new(&cache_bin);
        let cache_parent = cache_bin_path.parent().ok_or_else(|| {
            AssetRegistryError::Import("sprite-sheet cache path has no parent".to_string())
        })?;
        fs::create_dir_all(cache_parent)?;
        let texture_path = cache_parent.join(format!("{}.tex", ctx.asset_id));

        let mut tex_data: Vec<u8> = Vec::new();
        tex_data.extend_from_slice(ATEX_MAGIC);
        tex_data.extend_from_slice(&ATEX_V1.to_le_bytes());
        tex_data.extend_from_slice(&image_w.to_le_bytes());
        tex_data.extend_from_slice(&image_h.to_le_bytes());
        tex_data.extend_from_slice(&pixel_format.to_le_bytes());
        tex_data.extend_from_slice(&1u32.to_le_bytes());
        let mip_len = mip.data.len() as u32;
        tex_data.extend_from_slice(&mip_len.to_le_bytes());
        tex_data.extend_from_slice(&mip.data);
        fs::write(&texture_path, &tex_data)?;
        let texture_hash = hash_bytes(&tex_data);

        let primary = ImportOutput {
            asset_id: ctx.asset_id,
            subasset: None,
            type_name: "Texture".to_string(),
            output_path: texture_path.to_string_lossy().to_string(),
            output_hash: texture_hash.clone(),
            dependencies: Vec::new(),
        };

        let common = StoredSpriteCommon {
            pixels_per_unit: descriptor.sheet.pixels_per_unit.unwrap_or(100.0),
            color_space: map_color_space(Some(SidecarColorSpace::Srgb)),
            premultiplied: true,
            filter: map_filter(Some(SidecarFilter::Nearest)),
            wrap: map_wrap(Some(SidecarWrap::Clamp)),
            normal_map: None,
        };
        let mut sprite_and_atlas = emit_sprite_outputs(
            ctx,
            ctx.asset_id,
            "atlas.atlas",
            image_w,
            image_h,
            &emissions,
            &common,
        )?;

        let mut outputs = Vec::with_capacity(1 + sprite_and_atlas.len());
        outputs.push(primary);
        outputs.append(&mut sprite_and_atlas);

        Ok(ImportResult { outputs })
    }
}

// ---------------------------------------------------------------------------
// JSON metadata parsing
// ---------------------------------------------------------------------------

#[derive(Debug)]
pub(crate) struct ParsedSheet {
    pub frames: Vec<ParsedFrame>,
}

#[derive(Debug, Clone)]
pub(crate) struct ParsedFrame {
    pub filename: String,
    pub frame: FrameRect,
    pub trimmed: Option<bool>,
    pub sprite_source_size: Option<FrameRect>,
    pub pivot: Option<NormalizedPivot>,
}

#[derive(Debug, Clone, Copy, Deserialize)]
pub(crate) struct FrameRect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

#[derive(Debug, Clone, Copy, Deserialize)]
pub(crate) struct NormalizedPivot {
    pub x: f32,
    pub y: f32,
}

#[derive(Debug, Deserialize)]
struct TpFrameEntry {
    #[serde(default)]
    filename: Option<String>,
    frame: FrameRect,
    #[serde(default)]
    trimmed: Option<bool>,
    #[serde(default, rename = "spriteSourceSize")]
    sprite_source_size: Option<FrameRect>,
    #[serde(default)]
    pivot: Option<NormalizedPivot>,
}

pub(crate) fn parse_metadata(text: &str, hint: SheetFormat) -> Result<ParsedSheet, String> {
    let value: serde_json::Value =
        serde_json::from_str(text).map_err(|err| format!("invalid JSON: {err}"))?;
    let frames_val = value.get("frames").ok_or("missing 'frames' field")?;

    let resolved = match hint {
        SheetFormat::Auto => match frames_val {
            serde_json::Value::Array(_) => SheetFormat::TexturepackerArray,
            serde_json::Value::Object(_) => SheetFormat::TexturepackerHash,
            _ => return Err("'frames' must be an array or object".to_string()),
        },
        explicit => explicit,
    };

    let frames: Vec<ParsedFrame> = match resolved {
        SheetFormat::TexturepackerArray => {
            let arr: Vec<TpFrameEntry> = serde_json::from_value(frames_val.clone())
                .map_err(|err| format!("JSON-Array: {err}"))?;
            arr.into_iter()
                .enumerate()
                .map(|(idx, entry)| ParsedFrame {
                    filename: entry
                        .filename
                        .clone()
                        .unwrap_or_else(|| format!("frame_{idx:03}")),
                    frame: entry.frame,
                    trimmed: entry.trimmed,
                    sprite_source_size: entry.sprite_source_size,
                    pivot: entry.pivot,
                })
                .collect()
        }
        SheetFormat::TexturepackerHash | SheetFormat::ShoeboxJsonHash => {
            let map: std::collections::BTreeMap<String, TpFrameEntry> =
                serde_json::from_value(frames_val.clone())
                    .map_err(|err| format!("JSON-Hash: {err}"))?;
            map.into_iter()
                .map(|(key, entry)| ParsedFrame {
                    filename: entry.filename.unwrap_or(key),
                    frame: entry.frame,
                    trimmed: entry.trimmed,
                    sprite_source_size: entry.sprite_source_size,
                    pivot: entry.pivot,
                })
                .collect()
        }
        SheetFormat::Auto => unreachable!("Auto was resolved above"),
    };

    Ok(ParsedSheet { frames })
}

/// Reduce a path-like filename to a stable subasset basis.
/// `"char/idle_0.png"` -> `"char_idle_0"`. Strips the extension and replaces
/// path separators with underscores.
fn sanitize_basis(name: &str) -> String {
    let trimmed = name
        .rsplit_once('.')
        .map(|(stem, _ext)| stem)
        .unwrap_or(name);
    trimmed.replace(['/', '\\', ' '], "_")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_detects_array_variant() {
        let json = r#"
{
  "frames": [
    {
      "filename": "a.png",
      "frame": {"x": 0, "y": 0, "w": 16, "h": 16},
      "trimmed": false,
      "spriteSourceSize": {"x": 0, "y": 0, "w": 16, "h": 16},
      "pivot": {"x": 0.5, "y": 0.5}
    },
    {
      "filename": "b.png",
      "frame": {"x": 16, "y": 0, "w": 16, "h": 16}
    }
  ]
}
"#;
        let parsed = parse_metadata(json, SheetFormat::Auto).expect("parse");
        assert_eq!(parsed.frames.len(), 2);
        assert_eq!(parsed.frames[0].filename, "a.png");
        assert_eq!(parsed.frames[0].frame.w, 16);
        assert_eq!(parsed.frames[1].frame.x, 16);
    }

    #[test]
    fn auto_detects_hash_variant() {
        let json = r#"
{
  "frames": {
    "a.png": {"frame": {"x": 0, "y": 0, "w": 16, "h": 16}},
    "b.png": {"frame": {"x": 16, "y": 0, "w": 16, "h": 16}}
  }
}
"#;
        let parsed = parse_metadata(json, SheetFormat::Auto).expect("parse");
        assert_eq!(parsed.frames.len(), 2);
        // BTreeMap orders alphabetically, so a.png comes first.
        assert_eq!(parsed.frames[0].filename, "a.png");
        assert_eq!(parsed.frames[1].filename, "b.png");
    }

    #[test]
    fn sanitize_basis_strips_extension_and_paths() {
        assert_eq!(sanitize_basis("char/idle_0.png"), "char_idle_0");
        assert_eq!(sanitize_basis("idle.png"), "idle");
        assert_eq!(sanitize_basis("no_extension"), "no_extension");
        assert_eq!(sanitize_basis("nested\\path.png"), "nested_path");
    }
}
