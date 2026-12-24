//! Native `.ase` and `.aseprite` source importer.
//!
//! Decodes Aseprite binary files directly (RGBA, Grayscale, and Indexed color
//! modes, layer blend modes and nested groups, linked and zlib-compressed cels,
//! embedded Aseprite 1.3 tilemaps, and 9-slice / pivot slices), packs the
//! emitted frames or slices onto a power-of-two atlas page with `crunch`, and
//! writes the primary ATEX `Texture` plus one `StoredSprite` per frame/slice
//! and a `StoredTextureAtlas`.

use std::collections::HashSet;
use std::fs;
use std::path::Path;

use acacia_asset::{
    AssetRegistryError, ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest, ImportResult, ImportStage,
    Importer, ImporterMetadata, ImporterSettingField, ImporterSettings, ImporterSettingsSchema,
};
use acacia_core::{FilterMode, Rect, TextureColorSpace, TextureWrapMode};
use acacia_import_support::sprite_settings::TextureCompression;
use acacia_render2d::DEFAULT_PIXELS_PER_UNIT;
use glam::Vec2;

use crate::aseprite::blend::{FrameCanvas, composite_frame_into, resolve_visible_layers};
use crate::aseprite::{AsepriteFile, AsepriteSliceKey, parse_aseprite};
use crate::atlas_pack::{AtlasPackOptions, AtlasPackSprite, alpha_bounds_in_rect, crop_rgba_rect, pack_and_emit_atlas};

pub const ASEPRITE_IMPORTER_ALGORITHM: &str = "aseprite-atex-imgio-binary-value-acaciadata";

/// Upper bound on total retained sprite RGBA bytes across all extracted
/// frames/slices before packing onto the atlas page.
const MAX_RETAINED_SPRITE_RGBA_BYTES: usize = 256 * 1024 * 1024;

/// Upper bound on total sprites emitted by one Aseprite import across all
/// slices and frames.
const MAX_ASEPRITE_EMITTED_SPRITES: usize = 4_096;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum AsepriteImportMode {
    #[default]
    Auto,
    Frames,
    Slices,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct AsepriteImportSettings {
    pub import_mode: AsepriteImportMode,
    pub pixels_per_unit: f32,
    pub max_size: u32,
    pub padding: u32,
    pub trim: bool,
    pub include_hidden_layers: bool,
    pub filter: FilterMode,
    pub wrap: TextureWrapMode,
    pub color_space: TextureColorSpace,
    pub premultiply: bool,
    pub compression: TextureCompression,
}

pub(crate) fn aseprite_import_settings_schema() -> ImporterSettingsSchema {
    ImporterSettingsSchema::new([
        (
            "import_mode",
            ImporterSettingField::optional(
                ImporterSettingField::choice("auto", &["auto", "frames", "slices"])
                    .expect("valid aseprite import_mode choice"),
            ),
        ),
        (
            "pixels_per_unit",
            ImporterSettingField::optional(
                ImporterSettingField::float(f64::from(DEFAULT_PIXELS_PER_UNIT), Some(f64::EPSILON), None)
                    .expect("valid aseprite pixels_per_unit setting"),
            ),
        ),
        (
            "max_size",
            ImporterSettingField::optional(
                ImporterSettingField::integer(2048, Some(1), Some(16_384)).expect("valid aseprite max_size setting"),
            ),
        ),
        (
            "padding",
            ImporterSettingField::optional(
                ImporterSettingField::integer(1, Some(0), Some(64)).expect("valid aseprite padding setting"),
            ),
        ),
        (
            "trim",
            ImporterSettingField::optional(ImporterSettingField::boolean(true)),
        ),
        (
            "include_hidden_layers",
            ImporterSettingField::optional(ImporterSettingField::boolean(false)),
        ),
        (
            "filter",
            ImporterSettingField::optional(
                ImporterSettingField::choice("nearest", &["nearest", "linear"]).expect("valid aseprite filter choice"),
            ),
        ),
        (
            "wrap",
            ImporterSettingField::optional(
                ImporterSettingField::choice("clamp", &["clamp", "repeat", "mirror"])
                    .expect("valid aseprite wrap choice"),
            ),
        ),
        (
            "color_space",
            ImporterSettingField::optional(
                ImporterSettingField::choice("srgb", &["srgb", "linear"]).expect("valid aseprite color_space choice"),
            ),
        ),
        (
            "premultiply",
            ImporterSettingField::optional(ImporterSettingField::boolean(true)),
        ),
        (
            "compression",
            ImporterSettingField::optional(
                ImporterSettingField::choice("auto", &["auto", "none", "bc7", "astc4x4", "etc2"])
                    .expect("valid aseprite compression choice"),
            ),
        ),
    ])
    .expect("aseprite importer settings schema must be valid")
}

pub(crate) fn decode_aseprite_settings(
    settings: &ImporterSettings,
) -> Result<AsepriteImportSettings, AssetRegistryError> {
    let schema = aseprite_import_settings_schema();
    let materialized = schema
        .materialize_optional_defaults(settings)
        .map_err(|error| AssetRegistryError::Import(format!("invalid aseprite importer settings: {error}")))?;
    let values = materialized.values();
    let read_str = |key: &str| {
        values
            .get(key)
            .and_then(|v| v.as_str())
            .ok_or_else(|| AssetRegistryError::Import(format!("invalid aseprite importer settings: $.{key}")))
    };
    let read_bool = |key: &str| {
        values
            .get(key)
            .and_then(|v| v.as_bool())
            .ok_or_else(|| AssetRegistryError::Import(format!("invalid aseprite importer settings: $.{key}")))
    };
    let read_u32 = |key: &str| {
        values
            .get(key)
            .and_then(|v| v.as_integer())
            .and_then(|v| u32::try_from(v).ok())
            .ok_or_else(|| AssetRegistryError::Import(format!("invalid aseprite importer settings: $.{key}")))
    };
    let pixels_per_unit = values
        .get("pixels_per_unit")
        .and_then(|v| v.as_float())
        .map(|v| v as f32)
        .ok_or_else(|| {
            AssetRegistryError::Import("invalid aseprite importer settings: $.pixels_per_unit".to_string())
        })?;
    if !pixels_per_unit.is_finite() || pixels_per_unit <= 0.0 {
        return Err(AssetRegistryError::Import(
            "invalid aseprite importer settings: pixels_per_unit must be finite and greater than zero".to_string(),
        ));
    }
    let import_mode = match read_str("import_mode")? {
        "auto" => AsepriteImportMode::Auto,
        "frames" => AsepriteImportMode::Frames,
        "slices" => AsepriteImportMode::Slices,
        other => {
            return Err(AssetRegistryError::Import(format!(
                "invalid aseprite importer settings: $.import_mode '{other}'"
            )));
        }
    };
    let filter = match read_str("filter")? {
        "nearest" => FilterMode::Nearest,
        "linear" => FilterMode::Linear,
        other => {
            return Err(AssetRegistryError::Import(format!(
                "invalid aseprite importer settings: $.filter '{other}'"
            )));
        }
    };
    let wrap = match read_str("wrap")? {
        "clamp" => TextureWrapMode::Clamp,
        "repeat" => TextureWrapMode::Repeat,
        "mirror" => TextureWrapMode::Mirror,
        other => {
            return Err(AssetRegistryError::Import(format!(
                "invalid aseprite importer settings: $.wrap '{other}'"
            )));
        }
    };
    let color_space = match read_str("color_space")? {
        "srgb" => TextureColorSpace::Srgb,
        "linear" => TextureColorSpace::Linear,
        other => {
            return Err(AssetRegistryError::Import(format!(
                "invalid aseprite importer settings: $.color_space '{other}'"
            )));
        }
    };
    let compression = match read_str("compression")? {
        "auto" => TextureCompression::Auto,
        "none" => TextureCompression::None,
        "bc7" => TextureCompression::Bc7,
        "astc4x4" => TextureCompression::Astc4x4,
        "etc2" => TextureCompression::Etc2,
        other => {
            return Err(AssetRegistryError::Import(format!(
                "invalid aseprite importer settings: $.compression '{other}'"
            )));
        }
    };
    Ok(AsepriteImportSettings {
        import_mode,
        pixels_per_unit,
        max_size: read_u32("max_size")?,
        padding: read_u32("padding")?,
        trim: read_bool("trim")?,
        include_hidden_layers: read_bool("include_hidden_layers")?,
        filter,
        wrap,
        color_space,
        premultiply: read_bool("premultiply")?,
        compression,
    })
}

pub struct AsepriteImporter;

impl Importer for AsepriteImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            "aseprite",
            ASEPRITE_IMPORTER_ALGORITHM,
            "acacia-rendering2d",
            ["ase", "aseprite"],
            ImportStage::Source,
        )
    }

    fn settings_schema(&self) -> ImporterSettingsSchema {
        aseprite_import_settings_schema()
    }

    fn analyze(&self, request: &ImportAnalyzeRequest) -> Result<ImportAnalysis, AssetRegistryError> {
        let _ = decode_aseprite_settings(request.settings())?;
        Ok(ImportAnalysis::new(self.metadata().algorithm_version)?)
    }

    fn execute(
        &self,
        ctx: &ImportExecuteRequest,
        _progress: &mut dyn acacia_asset::ImportProgressSink,
    ) -> Result<ImportResult, AssetRegistryError> {
        let settings = decode_aseprite_settings(ctx.settings())?;
        let source_path = Path::new(ctx.source_path());
        let bytes = fs::read(source_path)?;
        let file = parse_aseprite(&bytes).map_err(|error| {
            AssetRegistryError::Import(format!(
                "failed to parse Aseprite file '{}': {error}",
                source_path.display()
            ))
        })?;

        let max_size = ctx.target().max_texture_size().min(settings.max_size);
        let sprites = stream_sprites(&file, &settings, max_size, source_path)?;
        if sprites.is_empty() {
            return Err(AssetRegistryError::Import(format!(
                "Aseprite file '{}' produced zero sprites",
                source_path.display()
            )));
        }

        let pack_options = AtlasPackOptions {
            max_size,
            padding: settings.padding,
            compression: settings.compression,
            color_space: settings.color_space,
            premultiply: settings.premultiply,
            filter: settings.filter,
            wrap: settings.wrap,
            pixels_per_unit: settings.pixels_per_unit,
        };
        pack_and_emit_atlas(ctx, source_path, &sprites, &pack_options)
    }
}

struct SpriteDescriptor {
    id_basis: String,
    name: String,
    pivot: Vec2,
    border: Option<[f32; 4]>,
}

struct SpriteExtractionLimits {
    max_size: u32,
    trim: bool,
    remaining_bytes: usize,
}

impl SpriteExtractionLimits {
    fn new(max_size: u32, trim: bool) -> Self {
        let page_cap = (max_size as u64)
            .saturating_mul(max_size as u64)
            .saturating_mul(4)
            .min(MAX_RETAINED_SPRITE_RGBA_BYTES as u64) as usize;
        Self {
            max_size,
            trim,
            remaining_bytes: page_cap,
        }
    }

    fn charge(&mut self, width: u32, height: u32, name: &str, source_path: &Path) -> Result<usize, AssetRegistryError> {
        if width > self.max_size || height > self.max_size {
            return Err(AssetRegistryError::Import(format!(
                "sprite '{name}' ({width}x{height}) in '{}' exceeds atlas max_size {}",
                source_path.display(),
                self.max_size
            )));
        }
        let bytes = (width as usize)
            .checked_mul(height as usize)
            .and_then(|px| px.checked_mul(4))
            .ok_or_else(|| {
                AssetRegistryError::Import(format!(
                    "sprite '{name}' RGBA size overflows in '{}'",
                    source_path.display()
                ))
            })?;
        if bytes > self.remaining_bytes {
            return Err(AssetRegistryError::Import(format!(
                "retained sprite pixels in '{}' exceed atlas pixel budget (max_size {})",
                source_path.display(),
                self.max_size
            )));
        }
        self.remaining_bytes -= bytes;
        Ok(bytes)
    }
}

/// Composite one frame at a time into a single reusable `FrameCanvas`, extract
/// its trimmed sprite regions immediately, and drop the canvas before packing.
fn stream_sprites(
    file: &AsepriteFile,
    settings: &AsepriteImportSettings,
    max_size: u32,
    source_path: &Path,
) -> Result<Vec<AtlasPackSprite>, AssetRegistryError> {
    let frame_count = file.frames.len();
    let use_slices = match settings.import_mode {
        AsepriteImportMode::Slices => {
            if file.slices.is_empty() {
                return Err(AssetRegistryError::Import(format!(
                    "Aseprite file '{}' has import_mode 'slices' but contains no slice chunks",
                    source_path.display()
                )));
            }
            true
        }
        AsepriteImportMode::Frames => false,
        AsepriteImportMode::Auto => frame_count == 1 && !file.slices.is_empty(),
    };

    let visible_layers = resolve_visible_layers(file, settings.include_hidden_layers);
    let mut canvas = FrameCanvas::new(file.width, file.height);
    let mut limits = SpriteExtractionLimits::new(max_size, settings.trim);
    let canvas_w = canvas.width();
    let canvas_h = canvas.height();

    if use_slices {
        let emitted_count = count_emitted_slice_sprites(file);
        if emitted_count > MAX_ASEPRITE_EMITTED_SPRITES {
            return Err(AssetRegistryError::Import(format!(
                "Aseprite file '{}' emits {emitted_count} slice sprites, exceeding limit \
                 {MAX_ASEPRITE_EMITTED_SPRITES}",
                source_path.display()
            )));
        }
        let slice_bases: Vec<String> = file
            .slices
            .iter()
            .map(|slice| sanitize_slice_id_basis(&slice.name))
            .collect();
        let mut seen_bases = HashSet::with_capacity(emitted_count);
        let mut ordered: Vec<((usize, usize), AtlasPackSprite)> = Vec::with_capacity(emitted_count);

        for frame_idx in 0..frame_count {
            composite_frame_into(file, frame_idx, &visible_layers, &mut canvas).map_err(|error| {
                AssetRegistryError::Import(format!(
                    "failed to composite Aseprite frame {frame_idx} in '{}': {error}",
                    source_path.display()
                ))
            })?;
            for (slice_idx, slice) in file.slices.iter().enumerate() {
                let Some(key) = slice.key_at(frame_idx) else {
                    continue;
                };
                let base = &slice_bases[slice_idx];
                let (id_basis, name) = if frame_count == 1 {
                    (base.clone(), slice.name.clone())
                } else {
                    (format!("{base}_{frame_idx}"), format!("{}_{frame_idx}", slice.name))
                };
                if !seen_bases.insert(id_basis.clone()) {
                    return Err(AssetRegistryError::Import(format!(
                        "duplicate slice sprite identifier '{id_basis}' in '{}'",
                        source_path.display()
                    )));
                }
                let (pivot, border) = slice_pivot_and_border(key);
                let desc = SpriteDescriptor {
                    id_basis,
                    name,
                    pivot,
                    border,
                };
                let sprite = extract_region_from_canvas(
                    &canvas,
                    [key.x, key.y, key.width, key.height],
                    desc,
                    &mut limits,
                    source_path,
                )?;
                ordered.push(((slice_idx, frame_idx), sprite));
            }
        }
        ordered.sort_by_key(|(order, _)| *order);
        Ok(ordered.into_iter().map(|(_, sprite)| sprite).collect())
    } else {
        if frame_count > MAX_ASEPRITE_EMITTED_SPRITES {
            return Err(AssetRegistryError::Import(format!(
                "Aseprite file '{}' emits {frame_count} frame sprites, exceeding limit \
                 {MAX_ASEPRITE_EMITTED_SPRITES}",
                source_path.display()
            )));
        }
        let single_slice = (file.slices.len() == 1).then(|| &file.slices[0]);
        let mut out = Vec::with_capacity(frame_count);
        for frame_idx in 0..frame_count {
            composite_frame_into(file, frame_idx, &visible_layers, &mut canvas).map_err(|error| {
                AssetRegistryError::Import(format!(
                    "failed to composite Aseprite frame {frame_idx} in '{}': {error}",
                    source_path.display()
                ))
            })?;
            let id_basis = format!("frame_{frame_idx}");
            let name = id_basis.clone();
            let (pivot, border) = single_slice
                .and_then(|slice| slice.key_at(frame_idx))
                .map(|key| slice_pivot_and_border_on_canvas(key, canvas_w, canvas_h))
                .unwrap_or((Vec2::splat(0.5), None));
            let desc = SpriteDescriptor {
                id_basis,
                name,
                pivot,
                border,
            };
            out.push(extract_region_from_canvas(
                &canvas,
                [0, 0, canvas_w, canvas_h],
                desc,
                &mut limits,
                source_path,
            )?);
        }
        Ok(out)
    }
}

fn count_emitted_slice_sprites(file: &AsepriteFile) -> usize {
    let frame_count = file.frames.len();
    file.slices.iter().fold(0usize, |acc, slice| {
        let active_frames = slice
            .keys
            .iter()
            .map(|key| key.frame_number as usize)
            .min()
            .filter(|&first| first < frame_count)
            .map_or(0, |first| frame_count - first);
        acc.saturating_add(active_frames)
    })
}

fn extract_region_from_canvas(
    canvas: &FrameCanvas,
    region: [u32; 4],
    desc: SpriteDescriptor,
    limits: &mut SpriteExtractionLimits,
    source_path: &Path,
) -> Result<AtlasPackSprite, AssetRegistryError> {
    let [rx, ry, rw, rh] = region;
    if !limits.trim {
        let byte_len = limits.charge(rw, rh, &desc.name, source_path)?;
        let rgba = match canvas.rgba() {
            Some(src) => crop_rgba_rect(src, canvas.width(), canvas.height(), region).map_err(|err| {
                AssetRegistryError::Import(format!(
                    "failed to extract sprite '{}' in '{}': {err}",
                    desc.name,
                    source_path.display()
                ))
            })?,
            None => allocate_zero_rgba(byte_len, source_path)?,
        };
        return Ok(AtlasPackSprite {
            id_basis: desc.id_basis,
            name: desc.name,
            width: rw,
            height: rh,
            rgba,
            trim_rect: None,
            pivot: desc.pivot,
            border: desc.border,
        });
    }

    let opaque = match (canvas.rgba(), canvas.dirty_bounds()) {
        (Some(src), Some((dirty_min, dirty_max))) => {
            intersect_rects(region, [dirty_min[0], dirty_min[1], dirty_max[0], dirty_max[1]])
                .and_then(|search| alpha_bounds_in_rect(src, canvas.width(), search))
        }
        _ => None,
    };

    let Some(([min_x, min_y], [max_x, max_y])) = opaque else {
        limits.charge(1, 1, &desc.name, source_path)?;
        return Ok(AtlasPackSprite {
            id_basis: desc.id_basis,
            name: desc.name,
            width: 1,
            height: 1,
            rgba: vec![0, 0, 0, 0],
            trim_rect: Some(Rect::from_min_max(Vec2::ZERO, Vec2::ONE)),
            pivot: desc.pivot,
            border: desc.border,
        });
    };

    let trim_w = max_x + 1 - min_x;
    let trim_h = max_y + 1 - min_y;
    limits.charge(trim_w, trim_h, &desc.name, source_path)?;
    let src = canvas.rgba().expect("opaque bounds require allocated canvas");
    let cropped =
        crop_rgba_rect(src, canvas.width(), canvas.height(), [min_x, min_y, trim_w, trim_h]).map_err(|err| {
            AssetRegistryError::Import(format!(
                "failed to crop sprite '{}' in '{}': {err}",
                desc.name,
                source_path.display()
            ))
        })?;
    let trim_rect = (trim_w != rw || trim_h != rh).then(|| {
        let local_min_x = min_x - rx;
        let local_min_y = min_y - ry;
        Rect::from_min_max(
            Vec2::new(local_min_x as f32, local_min_y as f32),
            Vec2::new((local_min_x + trim_w) as f32, (local_min_y + trim_h) as f32),
        )
    });
    Ok(AtlasPackSprite {
        id_basis: desc.id_basis,
        name: desc.name,
        width: trim_w,
        height: trim_h,
        rgba: cropped,
        trim_rect,
        pivot: desc.pivot,
        border: desc.border,
    })
}

fn intersect_rects(rect: [u32; 4], inclusive_bounds: [u32; 4]) -> Option<[u32; 4]> {
    let [rx, ry, rw, rh] = rect;
    let [bx0, by0, bx1, by1] = inclusive_bounds;
    let x0 = u64::from(rx).max(u64::from(bx0));
    let y0 = u64::from(ry).max(u64::from(by0));
    let x1 = (u64::from(rx) + u64::from(rw)).min(u64::from(bx1) + 1);
    let y1 = (u64::from(ry) + u64::from(rh)).min(u64::from(by1) + 1);
    (x0 < x1 && y0 < y1).then_some([x0 as u32, y0 as u32, (x1 - x0) as u32, (y1 - y0) as u32])
}

fn allocate_zero_rgba(byte_len: usize, source_path: &Path) -> Result<Vec<u8>, AssetRegistryError> {
    let mut rgba = Vec::new();
    rgba.try_reserve_exact(byte_len).map_err(|err| {
        AssetRegistryError::Import(format!(
            "failed to allocate sprite buffer for '{}': {err}",
            source_path.display()
        ))
    })?;
    rgba.resize(byte_len, 0);
    Ok(rgba)
}

fn slice_pivot_and_border(key: &AsepriteSliceKey) -> (Vec2, Option<[f32; 4]>) {
    let w = key.width.max(1) as f32;
    let h = key.height.max(1) as f32;
    let pivot = key.pivot.map_or(Vec2::splat(0.5), |[px, py]| {
        let px_f = i64::from(px) as f32;
        let py_f = i64::from(py) as f32;
        Vec2::new((px_f / w).clamp(0.0, 1.0), (1.0 - py_f / h).clamp(0.0, 1.0))
    });
    let border = key.nine_slice.map(|ns| {
        let left = i64::from(ns.center_x).max(0) as f32;
        let top = i64::from(ns.center_y).max(0) as f32;
        let right = (i64::from(key.width) - (i64::from(ns.center_x) + i64::from(ns.center_width))).max(0) as f32;
        let bottom = (i64::from(key.height) - (i64::from(ns.center_y) + i64::from(ns.center_height))).max(0) as f32;
        [left, bottom, right, top]
    });
    (pivot, border)
}

fn slice_pivot_and_border_on_canvas(key: &AsepriteSliceKey, canvas_w: u32, canvas_h: u32) -> (Vec2, Option<[f32; 4]>) {
    let cw = canvas_w.max(1) as f32;
    let ch = canvas_h.max(1) as f32;
    let key_x = i64::from(key.x);
    let key_y = i64::from(key.y);
    let pivot = key.pivot.map_or(Vec2::splat(0.5), |[px, py]| {
        let canvas_px = (key_x + i64::from(px)) as f32;
        let canvas_py = (key_y + i64::from(py)) as f32;
        Vec2::new((canvas_px / cw).clamp(0.0, 1.0), (1.0 - canvas_py / ch).clamp(0.0, 1.0))
    });
    let border = key.nine_slice.map(|ns| {
        let cx = i64::from(ns.center_x);
        let cy = i64::from(ns.center_y);
        let cw_ns = i64::from(ns.center_width);
        let ch_ns = i64::from(ns.center_height);
        let left = (key_x + cx).max(0) as f32;
        let top = (key_y + cy).max(0) as f32;
        let right = (i64::from(canvas_w) - (key_x + cx + cw_ns)).max(0) as f32;
        let bottom = (i64::from(canvas_h) - (key_y + cy + ch_ns)).max(0) as f32;
        [left, bottom, right, top]
    });
    (pivot, border)
}

/// Normalize an authored Aseprite slice name into a stable subasset id basis.
/// Unlike `sprite_sheet_importer`'s file-path sanitizer, dots inside authored
/// slice identifiers (such as `button.primary`) are kept rather than stripped
/// as file extensions.
fn sanitize_slice_id_basis(name: &str) -> String {
    let sanitized: String = name
        .trim()
        .chars()
        .map(|ch| match ch {
            '/' | '\\' | ' ' | ':' => '_',
            other => other,
        })
        .collect();
    if sanitized.is_empty() {
        "slice".to_string()
    } else {
        sanitized
    }
}

#[cfg(test)]
#[path = "tests/aseprite_importer/mod.rs"]
mod tests;
