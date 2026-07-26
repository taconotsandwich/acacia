//! Source-format → engine-format conversion for terrain tiles.
//!
//! The runtime loader (`acacia_terrain::TerrainTileDataLoader`)
//! consumes a binary blob of concatenated `THGT` / `TSPL` / `THOL` /
//! `TDTL` chunks. This crate converts authoring-friendly PNG / TIFF
//! / EXR inputs into that blob via [`encode_heightmap_image`] and
//! its friends. Each function is pure, so the same code paths drive
//! both the CLI binary (`acacia-terrain-import`) and integration
//! tests / editor plugins.
//!
//! ## Source-format conventions
//!
//! - **Heightmap**: greyscale 8-bit or 16-bit `.png`/`.tiff`. 8-bit
//!   sources are promoted to 16-bit (`v * 257` so `0` -> `0`,
//!   `255` -> `65_535`). RGB(A) sources read the red channel only;
//!   this matches the convention used by every standard heightmap
//!   editor (World Machine, Gaea, Krita's terrain plugins). `R32Float`
//!   output stores absolute `f32` heights; use an explicit R32 range
//!   when importing normalized source images.
//! - **Splatmap**: RGBA8 — each channel is one material layer weight.
//!   The runtime renormalises across channels per pixel so input
//!   sums other than 255 are accepted.
//! - **Hole mask**: greyscale; any pixel `> threshold` punches a
//!   hole at that vertex. Default threshold = `127` so an 8-bit
//!   black/white mask works without tuning.
//! - **Detail density**: greyscale 8-bit; passes through unmodified.

use std::path::Path;

use acacia_import_support::terrain_settings::validate_terrain_image_settings;
pub use acacia_import_support::terrain_settings::{
    TerrainImageFormat, TerrainImageImportSettings, TerrainImageSettingsError,
};
use acacia_terrain::tile_loader::{encode_tile, rebuild_derived_tile_data};
use acacia_terrain::{
    is_power_of_two_plus_one_resolution, HeightmapFormat, HoleMask, HoleMaskOutOfBounds,
    TerrainTileData, TileBlobError, MAX_GRID_AXIS, MAX_RESOLUTION,
};
use glam::UVec2;
use image::{DynamicImage, GenericImageView};
use thiserror::Error;

#[allow(clippy::too_many_arguments)]
pub fn terrain_image_import_settings(
    resolution: u32,
    tile_world_size: f32,
    height_range: [f32; 2],
    format: TerrainImageFormat,
    r32_height_range: [f32; 2],
    tile_coordinates: [u32; 2],
    splatmaps: Vec<String>,
    holes: String,
    hole_threshold: u8,
    detail_density: String,
    split: u32,
) -> Result<TerrainImageImportSettings, TerrainImageSettingsError> {
    let settings = TerrainImageImportSettings {
        resolution,
        tile_world_size,
        height_range,
        format,
        r32_height_range,
        tile_coordinates,
        splatmaps,
        holes,
        hole_threshold,
        detail_density,
        split,
    };
    validate_terrain_image_settings(&settings)?;
    Ok(settings)
}

/// CLI / library error surface.
#[derive(Debug, Error)]
pub enum ImportError {
    #[error("failed to read input image: {0}")]
    Io(#[from] std::io::Error),
    #[error("failed to decode image {label}: {source}")]
    Decode {
        label: &'static str,
        #[source]
        source: image::ImageError,
    },
    #[error("image {label} has resolution {actual}x{actual_h} but {expected}x{expected} expected")]
    ResolutionMismatch {
        label: &'static str,
        actual: u32,
        actual_h: u32,
        expected: u32,
    },
    #[error("resolution {0} is past the spec cap {MAX_RESOLUTION}")]
    ResolutionTooLarge(u32),
    #[error("resolution {0} is zero or below the minimum (2)")]
    ResolutionTooSmall(u32),
    #[error("heightmap resolution {0} must be a power of two plus one")]
    ResolutionNotPowerOfTwoPlusOne(u32),
    #[error(
        "--r32-min-height and --r32-max-height must be finite with max >= min (got {min}..{max})"
    )]
    InvalidR32HeightRange { min: f32, max: f32 },
    #[error("splatmap chunk index {index} exceeds the 4-chunk maximum")]
    TooManySplatmaps { index: usize },
    #[error("encode failed: {0}")]
    Encode(#[from] TileBlobError),
    #[error("hole-mask bit write out of bounds: {0}")]
    HoleMaskBounds(#[from] HoleMaskOutOfBounds),
    #[error("--split must be at least 1")]
    SplitZero,
    #[error("--split {split} exceeds the maximum {maximum}")]
    SplitTooLarge { split: u32, maximum: u32 },
    #[error("split arithmetic overflow for --split {split} and --resolution {tile_resolution}")]
    SplitArithmeticOverflow { split: u32, tile_resolution: u32 },
    #[error("failed to reserve {tile_count} split tiles: {message}")]
    SplitAllocation { tile_count: usize, message: String },
    #[error(
        "master image dimensions {actual_width}x{actual_height} do not match expected \
         {expected}x{expected} for --split {split} --resolution {tile_resolution} \
         (need `1 + split * (resolution - 1)` pixels per side)"
    )]
    SplitDimensionMismatch {
        expected: u32,
        actual_width: u32,
        actual_height: u32,
        split: u32,
        tile_resolution: u32,
    },
}

/// Convert a `DynamicImage` heightmap to a packed `Vec<u8>` matching
/// the target [`HeightmapFormat`]. Read from the red channel for any
/// RGB(A) source; promote 8-bit sources to 16-bit via `v * 257`.
///
/// For [`HeightmapFormat::R32Float`], the converted 16-bit source
/// values are written as absolute `f32` heights. Use
/// [`encode_heightmap_image_with_r32_range`] when the source image is
/// normalized and needs an explicit metres range.
///
/// `resolution` is checked against the image's `(width, height)`;
/// non-square or mismatched inputs are rejected.
pub fn encode_heightmap_image(
    image: &DynamicImage,
    resolution: u32,
    format: HeightmapFormat,
) -> Result<Vec<u8>, ImportError> {
    encode_heightmap_image_with_r32_range(image, resolution, format, None)
}

/// Convert a heightmap image, optionally mapping `R32Float` source
/// luminance from `[0, 65535]` into the provided absolute-height
/// range. The range is ignored for [`HeightmapFormat::R16Unorm`],
/// where runtime sampling applies [`TerrainData::height_range`].
///
/// [`TerrainData::height_range`]: acacia_terrain::TerrainData::height_range
pub fn encode_heightmap_image_with_r32_range(
    image: &DynamicImage,
    resolution: u32,
    format: HeightmapFormat,
    r32_height_range: Option<(f32, f32)>,
) -> Result<Vec<u8>, ImportError> {
    check_resolution("heightmap", image, resolution)?;
    if format == HeightmapFormat::R32Float {
        validate_r32_height_range(r32_height_range)?;
    }

    let pixel_count = (resolution as usize) * (resolution as usize);
    match format {
        HeightmapFormat::R16Unorm => {
            let mut out = Vec::with_capacity(pixel_count * 2);
            // `image::DynamicImage::to_luma16` does the 8->16 promote
            // for us (it multiplies by 257 internally) so the same
            // path covers both 8-bit and 16-bit inputs.
            let luma16 = image.to_luma16();
            for px in luma16.pixels() {
                out.extend_from_slice(&px[0].to_le_bytes());
            }
            Ok(out)
        }
        HeightmapFormat::R32Float => {
            let mut out = Vec::with_capacity(pixel_count * 4);
            let luma16 = image.to_luma16();
            for px in luma16.pixels() {
                let source = px[0] as f32;
                let height = match r32_height_range {
                    Some((min, max)) => min + (source / 65_535.0) * (max - min),
                    None => source,
                };
                out.extend_from_slice(&height.to_le_bytes());
            }
            Ok(out)
        }
    }
}

/// Convert an RGBA8 splatmap image into the per-chunk byte payload.
///
/// Source images that arrive as RGB are promoted to RGBA with full
/// alpha; the runtime treats all four channels as equal-weight
/// layer slots regardless of which one came from alpha.
pub fn encode_splatmap_image(
    image: &DynamicImage,
    resolution: u32,
) -> Result<Vec<u8>, ImportError> {
    check_resolution("splatmap", image, resolution)?;
    let rgba = image.to_rgba8();
    let mut out = Vec::with_capacity(rgba.as_raw().len());
    out.extend_from_slice(rgba.as_raw());
    Ok(out)
}

/// Convert a single-channel hole-mask image into a [`HoleMask`].
/// Any pixel with luminance `> threshold` is treated as a hole.
///
/// Default authoring convention: `threshold = 127` so an 8-bit
/// black/white mask works without parameter tuning (`< 128` =
/// solid, `>= 128` = hole).
pub fn encode_hole_mask_image(
    image: &DynamicImage,
    resolution: u32,
    threshold: u8,
) -> Result<HoleMask, ImportError> {
    check_resolution("hole_mask", image, resolution)?;
    let luma8 = image.to_luma8();
    let mut mask = HoleMask::new(resolution);
    for (x, y, pixel) in luma8.enumerate_pixels() {
        if pixel[0] > threshold {
            mask.set_hole(x, y, true)?;
        }
    }
    Ok(mask)
}

/// Convert a single-channel detail-density image into the per-tile
/// byte payload. Pass-through for 8-bit luma sources.
pub fn encode_detail_density_image(
    image: &DynamicImage,
    resolution: u32,
) -> Result<Vec<u8>, ImportError> {
    check_resolution("detail_density", image, resolution)?;
    let luma8 = image.to_luma8();
    Ok(luma8.into_raw())
}

/// Top-level orchestration: build a [`TerrainTileData`] from a set
/// of source images, then encode it to the runtime binary blob.
///
/// `coord` is the tile's `(x, y)` position in the parent terrain
/// grid; the runtime uses it to place the tile in world space.
pub fn import_tile(input: TileImportInput) -> Result<Vec<u8>, ImportError> {
    let resolution = input.resolution;
    validate_resolution(resolution)?;

    let heightmap = encode_heightmap_image_with_r32_range(
        &input.heightmap,
        resolution,
        input.heightmap_format,
        input.r32_height_range,
    )?;

    let mut splatmaps: Vec<Vec<u8>> = Vec::with_capacity(input.splatmaps.len());
    for (i, splat_img) in input.splatmaps.iter().enumerate() {
        if i >= 4 {
            return Err(ImportError::TooManySplatmaps { index: i });
        }
        splatmaps.push(encode_splatmap_image(splat_img, resolution)?);
    }

    let hole_mask = match &input.hole_mask {
        Some(img) => encode_hole_mask_image(img, resolution, input.hole_threshold)?,
        None => HoleMask::new(resolution),
    };

    let detail_density = match &input.detail_density {
        Some(img) => encode_detail_density_image(img, resolution)?,
        None => vec![0u8; (resolution as usize) * (resolution as usize)],
    };

    let mut tile = TerrainTileData {
        coord: input.coord,
        heightmap,
        heightmap_mips: Vec::new(),
        splatmaps,
        hole_mask,
        detail_density,
        normal_map: Vec::new(),
    };
    rebuild_derived_tile_data(
        &mut tile,
        input.heightmap_format,
        input.height_range,
        input.tile_world_size,
    )?;
    let bytes = encode_tile(&tile, input.heightmap_format)?;
    Ok(bytes)
}

/// Inputs for [`import_tile`]. Decoupled from the CLI argument
/// struct so library consumers (editor plugins, integration tests)
/// can build it directly.
pub struct TileImportInput {
    pub coord: UVec2,
    pub resolution: u32,
    pub heightmap_format: HeightmapFormat,
    /// Parent terrain height range used to decode R16 samples while
    /// baking world-space normals.
    pub height_range: (f32, f32),
    /// Parent terrain edge length in world units, used for normal slope.
    pub tile_world_size: f32,
    /// Optional absolute-height range for `R32Float` image imports.
    /// When present, source luminance `[0, 65535]` maps to
    /// `[min, max]`. When absent, source values are written as
    /// absolute `f32` heights. Ignored for `R16Unorm`.
    pub r32_height_range: Option<(f32, f32)>,
    pub heightmap: DynamicImage,
    pub splatmaps: Vec<DynamicImage>,
    pub hole_mask: Option<DynamicImage>,
    pub hole_threshold: u8,
    pub detail_density: Option<DynamicImage>,
}

/// Convenience wrapper: read an image from disk, mapping the I/O
/// and decode errors into [`ImportError`].
pub fn load_image(path: &Path, label: &'static str) -> Result<DynamicImage, ImportError> {
    image::open(path).map_err(|source| ImportError::Decode { label, source })
}

/// Split a master heightmap into `split * split` sub-images of
/// `tile_resolution x tile_resolution` each, with shared edges
/// (adjacent tiles overlap by one row/column). The master must be
/// exactly `1 + split * (tile_resolution - 1)` pixels on each
/// side, matching the spec's "shared edge vertices" convention so
/// adjacent tiles meet seamlessly at runtime.
///
/// Returns the sub-images in row-major order (tile (0, 0) first,
/// then (1, 0), ..., then row 1, etc.) so callers can iterate
/// `(0..split).flat_map(|y| (0..split).map(move |x| ...))` and
/// match each image with its (x, y) coordinate.
pub fn split_master_image(
    master: &DynamicImage,
    split: u32,
    tile_resolution: u32,
) -> Result<Vec<DynamicImage>, ImportError> {
    if split == 0 {
        return Err(ImportError::SplitZero);
    }
    if split > MAX_GRID_AXIS {
        return Err(ImportError::SplitTooLarge {
            split,
            maximum: MAX_GRID_AXIS,
        });
    }
    validate_resolution(tile_resolution)?;
    let step = tile_resolution
        .checked_sub(1)
        .ok_or(ImportError::SplitArithmeticOverflow {
            split,
            tile_resolution,
        })?;
    let expected = split
        .checked_mul(step)
        .and_then(|dimension| dimension.checked_add(1))
        .ok_or(ImportError::SplitArithmeticOverflow {
            split,
            tile_resolution,
        })?;
    let (w, h) = master.dimensions();
    if w != expected || h != expected {
        return Err(ImportError::SplitDimensionMismatch {
            expected,
            actual_width: w,
            actual_height: h,
            split,
            tile_resolution,
        });
    }
    let tile_count = split
        .checked_mul(split)
        .and_then(|count| usize::try_from(count).ok())
        .ok_or(ImportError::SplitArithmeticOverflow {
            split,
            tile_resolution,
        })?;
    let mut out = Vec::new();
    out.try_reserve_exact(tile_count)
        .map_err(|error| ImportError::SplitAllocation {
            tile_count,
            message: error.to_string(),
        })?;
    for y in 0..split {
        for x in 0..split {
            let origin_x = x
                .checked_mul(step)
                .ok_or(ImportError::SplitArithmeticOverflow {
                    split,
                    tile_resolution,
                })?;
            let origin_y = y
                .checked_mul(step)
                .ok_or(ImportError::SplitArithmeticOverflow {
                    split,
                    tile_resolution,
                })?;
            let cropped = master.crop_imm(origin_x, origin_y, tile_resolution, tile_resolution);
            out.push(cropped);
        }
    }
    Ok(out)
}

fn check_resolution(
    label: &'static str,
    image: &DynamicImage,
    resolution: u32,
) -> Result<(), ImportError> {
    let (w, h) = image.dimensions();
    if w != resolution || h != resolution {
        return Err(ImportError::ResolutionMismatch {
            label,
            actual: w,
            actual_h: h,
            expected: resolution,
        });
    }
    Ok(())
}

fn validate_resolution(resolution: u32) -> Result<(), ImportError> {
    if resolution < 2 {
        return Err(ImportError::ResolutionTooSmall(resolution));
    }
    if resolution > MAX_RESOLUTION {
        return Err(ImportError::ResolutionTooLarge(resolution));
    }
    if !is_power_of_two_plus_one_resolution(resolution) {
        return Err(ImportError::ResolutionNotPowerOfTwoPlusOne(resolution));
    }
    Ok(())
}

fn validate_r32_height_range(range: Option<(f32, f32)>) -> Result<(), ImportError> {
    let Some((min, max)) = range else {
        return Ok(());
    };
    if !min.is_finite() || !max.is_finite() || max < min {
        return Err(ImportError::InvalidR32HeightRange { min, max });
    }
    Ok(())
}

/// Resolve the CLI's `r32_min_height` / `r32_max_height` pair into a single
/// [`TileImportInput::r32_height_range`]. The two fields are all-or-nothing:
/// neither set yields `None`; both set is validated for finiteness and
/// `max >= min`; exactly one set is always an error, regardless of the
/// target [`HeightmapFormat`] (the pairing requirement isn't format-gated,
/// so a stray single field is rejected up front rather than silently
/// dropped).
pub fn resolve_r32_height_range(
    min: Option<f32>,
    max: Option<f32>,
) -> Result<Option<(f32, f32)>, ImportError> {
    match (min, max) {
        (Some(min), Some(max)) => {
            validate_r32_height_range(Some((min, max)))?;
            Ok(Some((min, max)))
        }
        (None, None) => Ok(None),
        (Some(min), None) => Err(ImportError::InvalidR32HeightRange { min, max: f32::NAN }),
        (None, Some(max)) => Err(ImportError::InvalidR32HeightRange { min: f32::NAN, max }),
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
