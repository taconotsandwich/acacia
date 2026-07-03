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

use acacia_terrain::tile_loader::encode_tile;
use acacia_terrain::{
    is_power_of_two_plus_one_resolution, HeightmapFormat, HoleMask, HoleMaskOutOfBounds,
    TerrainTileData, TileBlobError, MAX_RESOLUTION,
};
use glam::UVec2;
use image::{DynamicImage, GenericImageView};
use thiserror::Error;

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
    if resolution == 0 || resolution < 2 {
        return Err(ImportError::ResolutionTooSmall(resolution));
    }
    if resolution > MAX_RESOLUTION {
        return Err(ImportError::ResolutionTooLarge(resolution));
    }
    if !is_power_of_two_plus_one_resolution(resolution) {
        return Err(ImportError::ResolutionNotPowerOfTwoPlusOne(resolution));
    }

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

    let tile = TerrainTileData {
        coord: input.coord,
        heightmap,
        // Importer leaves the mip chain empty; the asset pipeline can
        // optionally call `downsample_heightmap_mip` to populate it
        // before writing the tile to disk. Keeping it empty preserves
        // backward compatibility for existing import workflows.
        heightmap_mips: Vec::new(),
        splatmaps,
        hole_mask,
        detail_density,
        // Importer leaves the normal map empty for now — `TNRM` baking
        // is a follow-up. Runtime falls back to the central-difference
        // gradient path; when an authoring tool supplies a baked normal
        // map, it can be assigned to this field directly before calling
        // `encode_tile`.
        normal_map: Vec::new(),
    };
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
    if tile_resolution < 2 {
        return Err(ImportError::ResolutionTooSmall(tile_resolution));
    }
    let expected = 1 + split * (tile_resolution - 1);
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
    let step = tile_resolution - 1;
    let mut out = Vec::with_capacity((split * split) as usize);
    for y in 0..split {
        for x in 0..split {
            let cropped = master.crop_imm(x * step, y * step, tile_resolution, tile_resolution);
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

fn validate_r32_height_range(range: Option<(f32, f32)>) -> Result<(), ImportError> {
    let Some((min, max)) = range else {
        return Ok(());
    };
    if !min.is_finite() || !max.is_finite() || max < min {
        return Err(ImportError::InvalidR32HeightRange { min, max });
    }
    Ok(())
}

/// Resolve the `r32_min_height` / `r32_max_height` pair — the CLI's
/// `--r32-min-height` / `--r32-max-height` flags and the `.terrainimport`
/// sidecar's fields of the same name share this shape — into a single
/// [`TileImportInput::r32_height_range`]. The two fields are all-or-nothing:
/// neither set yields `None`; both set is validated for finiteness and
/// `max >= min`; exactly one set is always an error, regardless of the
/// target [`HeightmapFormat`] (the pairing requirement isn't format-gated,
/// so a stray single field is rejected up front rather than silently
/// dropped). Shared by the CLI and the `acacia-import` sidecar-driven
/// importer so the two stay in lockstep.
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
mod tests {
    use super::*;
    use image::{GrayImage, ImageBuffer, Luma, Rgba, RgbaImage};

    fn solid_grayscale(value: u8, resolution: u32) -> DynamicImage {
        DynamicImage::ImageLuma8(ImageBuffer::from_pixel(
            resolution,
            resolution,
            Luma([value]),
        ))
    }

    fn solid_grayscale16(value: u16, resolution: u32) -> DynamicImage {
        DynamicImage::ImageLuma16(ImageBuffer::from_pixel(
            resolution,
            resolution,
            Luma([value]),
        ))
    }

    fn solid_rgba(r: u8, g: u8, b: u8, a: u8, resolution: u32) -> DynamicImage {
        DynamicImage::ImageRgba8(ImageBuffer::from_pixel(
            resolution,
            resolution,
            Rgba([r, g, b, a]),
        ))
    }

    fn checker_grayscale(resolution: u32) -> DynamicImage {
        let mut img: GrayImage = ImageBuffer::new(resolution, resolution);
        for (x, y, p) in img.enumerate_pixels_mut() {
            *p = Luma([if (x + y) % 2 == 0 { 0 } else { 255 }]);
        }
        DynamicImage::ImageLuma8(img)
    }

    #[test]
    fn encode_heightmap_8bit_promotes_to_16bit_r16unorm() {
        let img = solid_grayscale(128, 4);
        let bytes = encode_heightmap_image(&img, 4, HeightmapFormat::R16Unorm).unwrap();
        assert_eq!(bytes.len(), 4 * 4 * 2);
        // 8-bit value 128 promotes to 128*257 = 32_896 = 0x8080.
        for chunk in bytes.chunks_exact(2) {
            let v = u16::from_le_bytes([chunk[0], chunk[1]]);
            assert_eq!(v, 128 * 257);
        }
    }

    #[test]
    fn encode_heightmap_16bit_passes_through_r16unorm() {
        let img = solid_grayscale16(0xBEEF, 4);
        let bytes = encode_heightmap_image(&img, 4, HeightmapFormat::R16Unorm).unwrap();
        for chunk in bytes.chunks_exact(2) {
            let v = u16::from_le_bytes([chunk[0], chunk[1]]);
            assert_eq!(v, 0xBEEF);
        }
    }

    #[test]
    fn encode_heightmap_r32float_writes_absolute_source_values() {
        let img = solid_grayscale16(0xBEEF, 4);
        let bytes = encode_heightmap_image(&img, 4, HeightmapFormat::R32Float).unwrap();
        assert_eq!(bytes.len(), 4 * 4 * 4);
        for chunk in bytes.chunks_exact(4) {
            let v = f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
            assert!((v - 0xBEEF as f32).abs() < 1e-3, "expected 0xBEEF got {v}");
        }
    }

    #[test]
    fn encode_heightmap_r32float_maps_normalized_source_to_absolute_range() {
        let img = solid_grayscale16(0xFFFF, 4);
        let bytes = encode_heightmap_image_with_r32_range(
            &img,
            4,
            HeightmapFormat::R32Float,
            Some((-10.0, 90.0)),
        )
        .unwrap();
        for chunk in bytes.chunks_exact(4) {
            let v = f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
            assert!((v - 90.0).abs() < 1e-5, "expected 90.0 got {v}");
        }
    }

    #[test]
    fn encode_heightmap_rejects_resolution_mismatch() {
        let img = solid_grayscale(0, 4);
        let err = encode_heightmap_image(&img, 5, HeightmapFormat::R16Unorm).unwrap_err();
        match err {
            ImportError::ResolutionMismatch {
                actual, expected, ..
            } => {
                assert_eq!(actual, 4);
                assert_eq!(expected, 5);
            }
            _ => panic!("wrong error: {err}"),
        }
    }

    #[test]
    fn encode_splatmap_round_trips_rgba() {
        let img = solid_rgba(10, 20, 30, 40, 4);
        let bytes = encode_splatmap_image(&img, 4).unwrap();
        assert_eq!(bytes.len(), 4 * 4 * 4);
        // Verify first pixel.
        assert_eq!(&bytes[0..4], &[10, 20, 30, 40]);
    }

    #[test]
    fn encode_hole_mask_threshold_splits_at_127() {
        let img = checker_grayscale(4);
        let mask = encode_hole_mask_image(&img, 4, 127).unwrap();
        assert_eq!(mask.resolution(), 4);
        // Checker: (x+y) % 2 == 0 -> value 0 (not hole), else value 255 (hole).
        assert!(!mask.is_hole(0, 0).unwrap()); // value 0
        assert!(mask.is_hole(1, 0).unwrap()); // value 255
        assert!(mask.is_hole(0, 1).unwrap()); // value 255
        assert!(!mask.is_hole(1, 1).unwrap()); // value 0
    }

    #[test]
    fn encode_hole_mask_custom_threshold() {
        // With threshold = 200, the value 128 should NOT be a hole.
        let img = solid_grayscale(128, 4);
        let mask = encode_hole_mask_image(&img, 4, 200).unwrap();
        for y in 0..4 {
            for x in 0..4 {
                assert!(
                    !mask.is_hole(x, y).unwrap(),
                    "({x}, {y}) should not be a hole at threshold 200"
                );
            }
        }
    }

    #[test]
    fn import_tile_minimal_path_decodes_back() {
        // Build a minimal tile (heightmap only) and verify it
        // round-trips through the runtime decoder.
        let resolution = 9;
        let input = TileImportInput {
            coord: UVec2::new(0, 0),
            resolution,
            heightmap_format: HeightmapFormat::R16Unorm,
            r32_height_range: None,
            heightmap: solid_grayscale16(0x1234, resolution),
            splatmaps: Vec::new(),
            hole_mask: None,
            hole_threshold: 127,
            detail_density: None,
        };
        let bytes = import_tile(input).unwrap();
        let tile_data = acacia_terrain::tile_loader::decode_tile(&bytes).unwrap();
        assert_eq!(tile_data.heightmap.len(), 9 * 9 * 2);
        assert_eq!(tile_data.splatmaps.len(), 0);
        assert_eq!(tile_data.coord, UVec2::new(0, 0));
        assert_eq!(tile_data.hole_mask.resolution(), 9);
    }

    #[test]
    fn import_tile_with_splatmap_and_hole_mask() {
        let resolution = 5;
        let splatmap: RgbaImage = ImageBuffer::from_fn(resolution, resolution, |x, y| {
            // Each pixel a different color so the round-trip is
            // detectable.
            Rgba([(x * 8) as u8, (y * 8) as u8, 0, 255])
        });
        let input = TileImportInput {
            coord: UVec2::new(3, 7),
            resolution,
            heightmap_format: HeightmapFormat::R16Unorm,
            r32_height_range: None,
            heightmap: solid_grayscale16(0xABCD, resolution),
            splatmaps: vec![DynamicImage::ImageRgba8(splatmap)],
            hole_mask: Some(solid_grayscale(255, resolution)),
            hole_threshold: 127,
            detail_density: None,
        };
        let bytes = import_tile(input).unwrap();
        let tile_data = acacia_terrain::tile_loader::decode_tile(&bytes).unwrap();
        assert_eq!(tile_data.coord, UVec2::new(3, 7));
        assert_eq!(tile_data.splatmaps.len(), 1);
        // All bits of hole_mask should be 1 since threshold=127 and
        // every input pixel is 255.
        for y in 0..resolution {
            for x in 0..resolution {
                assert!(tile_data.hole_mask.is_hole(x, y).unwrap());
            }
        }
    }

    #[test]
    fn import_tile_rejects_too_small_resolution() {
        let input = TileImportInput {
            coord: UVec2::ZERO,
            resolution: 0,
            heightmap_format: HeightmapFormat::R16Unorm,
            r32_height_range: None,
            heightmap: solid_grayscale(0, 1),
            splatmaps: Vec::new(),
            hole_mask: None,
            hole_threshold: 127,
            detail_density: None,
        };
        assert!(matches!(
            import_tile(input).unwrap_err(),
            ImportError::ResolutionTooSmall(0)
        ));
    }

    #[test]
    fn import_tile_rejects_too_large_resolution() {
        // We can't easily build an 8193-pixel image without a lot
        // of allocation; verify the early-return short-circuits.
        let resolution = MAX_RESOLUTION + 1;
        let input = TileImportInput {
            coord: UVec2::ZERO,
            resolution,
            heightmap_format: HeightmapFormat::R16Unorm,
            r32_height_range: None,
            heightmap: solid_grayscale(0, 1), // mismatched but never reached
            splatmaps: Vec::new(),
            hole_mask: None,
            hole_threshold: 127,
            detail_density: None,
        };
        assert!(matches!(
            import_tile(input).unwrap_err(),
            ImportError::ResolutionTooLarge(_)
        ));
    }

    #[test]
    fn import_tile_rejects_non_power_of_two_plus_one_resolution() {
        let resolution = 8;
        let input = TileImportInput {
            coord: UVec2::ZERO,
            resolution,
            heightmap_format: HeightmapFormat::R16Unorm,
            r32_height_range: None,
            heightmap: solid_grayscale(0, resolution),
            splatmaps: Vec::new(),
            hole_mask: None,
            hole_threshold: 127,
            detail_density: None,
        };
        assert!(matches!(
            import_tile(input).unwrap_err(),
            ImportError::ResolutionNotPowerOfTwoPlusOne(8)
        ));
    }

    #[test]
    fn split_master_image_produces_n_squared_tiles() {
        // 4x4 split of a 5x5 master at tile_resolution=2: each
        // tile is 2x2, master = 1 + 4*(2-1) = 5 pixels per side.
        let master_size = 5;
        let mut master = image::GrayImage::new(master_size, master_size);
        for (x, y, p) in master.enumerate_pixels_mut() {
            *p = Luma([(y * master_size + x) as u8]);
        }
        let master = DynamicImage::ImageLuma8(master);
        let tiles = split_master_image(&master, 4, 2).unwrap();
        assert_eq!(tiles.len(), 16);
        // First tile = (0, 0); its top-left pixel = master(0, 0) = 0.
        let tile_00 = tiles[0].to_luma8();
        assert_eq!(tile_00.get_pixel(0, 0)[0], 0);
        // Tile (1, 0) starts at master x=1; its top-left = master(1, 0) = 1.
        let tile_10 = tiles[1].to_luma8();
        assert_eq!(tile_10.get_pixel(0, 0)[0], 1);
        // Adjacent tiles (0, 0) and (1, 0) share the column at master x=1:
        // tile_00.get_pixel(1, 0) == tile_10.get_pixel(0, 0).
        assert_eq!(tile_00.get_pixel(1, 0), tile_10.get_pixel(0, 0));
    }

    #[test]
    fn split_master_image_rejects_size_mismatch() {
        // 5x5 master but split=2 + tile_resolution=4 expects
        // 1 + 2*(4-1) = 7 pixels per side; mismatch.
        let img = solid_grayscale(0, 5);
        let err = split_master_image(&img, 2, 4).unwrap_err();
        assert!(matches!(
            err,
            ImportError::SplitDimensionMismatch { expected: 7, .. }
        ));
    }

    #[test]
    fn split_master_image_rejects_zero_split() {
        let img = solid_grayscale(0, 5);
        let err = split_master_image(&img, 0, 4).unwrap_err();
        assert!(matches!(err, ImportError::SplitZero));
    }

    #[test]
    fn import_tile_rejects_more_than_four_splatmaps() {
        let resolution = 5;
        let splat_img = solid_rgba(0, 0, 0, 255, resolution);
        let input = TileImportInput {
            coord: UVec2::ZERO,
            resolution,
            heightmap_format: HeightmapFormat::R16Unorm,
            r32_height_range: None,
            heightmap: solid_grayscale16(0, resolution),
            splatmaps: vec![
                splat_img.clone(),
                splat_img.clone(),
                splat_img.clone(),
                splat_img.clone(),
                splat_img.clone(),
            ],
            hole_mask: None,
            hole_threshold: 127,
            detail_density: None,
        };
        match import_tile(input).unwrap_err() {
            ImportError::TooManySplatmaps { index } => assert_eq!(index, 4),
            other => panic!("wrong error: {other}"),
        }
    }

    #[test]
    fn resolve_r32_height_range_returns_none_when_neither_set() {
        assert_eq!(resolve_r32_height_range(None, None).unwrap(), None);
    }

    #[test]
    fn resolve_r32_height_range_returns_pair_when_both_set() {
        assert_eq!(
            resolve_r32_height_range(Some(-10.0), Some(90.0)).unwrap(),
            Some((-10.0, 90.0))
        );
    }

    #[test]
    fn resolve_r32_height_range_rejects_only_min_set() {
        match resolve_r32_height_range(Some(-10.0), None).unwrap_err() {
            ImportError::InvalidR32HeightRange { min, max } => {
                assert_eq!(min, -10.0);
                assert!(max.is_nan());
            }
            other => panic!("wrong error: {other}"),
        }
    }

    #[test]
    fn resolve_r32_height_range_rejects_only_max_set() {
        match resolve_r32_height_range(None, Some(90.0)).unwrap_err() {
            ImportError::InvalidR32HeightRange { min, max } => {
                assert!(min.is_nan());
                assert_eq!(max, 90.0);
            }
            other => panic!("wrong error: {other}"),
        }
    }

    #[test]
    fn resolve_r32_height_range_rejects_max_less_than_min_even_when_both_set() {
        assert!(matches!(
            resolve_r32_height_range(Some(90.0), Some(-10.0)).unwrap_err(),
            ImportError::InvalidR32HeightRange { .. }
        ));
    }
}
