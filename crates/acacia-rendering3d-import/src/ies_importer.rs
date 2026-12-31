//! Built-in ANSI/IES LM-63 photometric profile importer.
//!
//! Parses ASCII LM-63-1995, LM-63-2002, and LM-63-2019 Type C photometry files
//! and bakes a lossless, linear (non-sRGB) `ImageFormat::Rgba8` ATEX texture
//! using the shared layout in `acacia_light3d::engine::encode_ies_rgba8`.

use std::fs;

use acacia_asset::{
    AssetRegistryError, ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest, ImportResult, Importer,
    ImporterMetadata, ImporterSettingsSchema, TextureFormatOverride,
};
use acacia_core::{Asset, TextureColorSpace};
use acacia_image::Texture;
use acacia_import_support::compression::{AtexBakeOptions, bake_atex_texture};
use acacia_light3d::engine::{IES_ASYMMETRIC_PHI_SAMPLES, IES_THETA_SAMPLES, IesSymmetry, IesTable, encode_ies_rgba8};

const IES_IMPORTER_ALGORITHM: &str = "ies-lm63-type-c-atex-rgba8-linear";

/// Maximum number of vertical or horizontal angles accepted in one LM-63 file.
const MAX_IES_ANGLE_COUNT: usize = 4_096;
/// Maximum total candela samples (`num_horizontal * num_vertical`) accepted.
const MAX_IES_CANDELA_COUNT: usize = 1_048_576;

/// Imports ANSI/IES LM-63 (`.ies`) photometric files as linear RGBA8
/// `acacia.image.texture` ATEX payloads.
pub struct IesImporter;

impl Importer for IesImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new("ies", IES_IMPORTER_ALGORITHM, "acacia-rendering3d", ["ies"])
    }

    fn settings_schema(&self) -> ImporterSettingsSchema {
        ImporterSettingsSchema::empty()
    }

    fn analyze(&self, _request: &ImportAnalyzeRequest) -> Result<ImportAnalysis, AssetRegistryError> {
        Ok(ImportAnalysis::new(self.metadata().algorithm_version)?)
    }

    fn execute(
        &self,
        ctx: &ImportExecuteRequest,
        _progress: &mut dyn acacia_asset::ImportProgressSink,
    ) -> Result<ImportResult, AssetRegistryError> {
        let bytes = fs::read(ctx.source_path())
            .map_err(|error| AssetRegistryError::Import(format!("failed to read IES file: {error}")))?;
        let table = parse_ies_lm63(&bytes)?;
        let atex = encode_ies_atex(&table)?;

        let dependencies: Vec<acacia_core::AssetId> = ctx
            .asset_dependencies()
            .iter()
            .map(acacia_asset::ImportAssetDependency::asset_id)
            .collect();
        let output = acacia_import_core::typed::write_output(
            ctx,
            ctx.asset_id(),
            None,
            Texture::TYPE_NAME,
            &atex,
            dependencies,
        )?;
        Ok(ImportResult { outputs: vec![output] })
    }
}

/// Encode `table` into a single-mip, uncompressed linear `ImageFormat::Rgba8`
/// ATEX container through [`bake_atex_texture`] so consumers read exact data
/// bytes with no sRGB decode.
pub(crate) fn encode_ies_atex(table: &IesTable) -> Result<Vec<u8>, AssetRegistryError> {
    let (width, height, rgba) =
        encode_ies_rgba8(table).map_err(|error| AssetRegistryError::Import(format!("IES encode failed: {error}")))?;
    let baked = bake_atex_texture(
        rgba,
        width,
        height,
        AtexBakeOptions {
            max_size: width.max(height),
            generate_mips: false,
            format: TextureFormatOverride::Original,
            premultiply: false,
            input_space: TextureColorSpace::Linear,
        },
    )
    .map_err(|error| AssetRegistryError::Import(format!("IES ATEX bake failed: {error}")))?;
    Ok(baked.atex)
}

fn import_err(message: impl Into<String>) -> AssetRegistryError {
    AssetRegistryError::Import(message.into())
}

/// Parse an ANSI/IES LM-63 photometric file into a resampled, normalized
/// [`IesTable`].
///
/// Keyword header lines preceding `TILT=` are decoded lossily so Latin-1
/// luminaire metadata is accepted; numeric photometry data after `TILT=` is
/// parsed strictly from ASCII.
pub(crate) fn parse_ies_lm63(bytes: &[u8]) -> Result<IesTable, AssetRegistryError> {
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    let mut lines = bytes
        .split(|&b| b == b'\n')
        .map(|line| line.strip_suffix(b"\r").unwrap_or(line));
    let mut found_tilt = false;
    let mut tilt_include = false;

    for raw_line in lines.by_ref() {
        let decoded = String::from_utf8_lossy(raw_line);
        let trimmed = decoded.trim();
        if let Some(rest) = trimmed.strip_prefix("TILT=") {
            found_tilt = true;
            let value = rest.trim();
            if value.eq_ignore_ascii_case("INCLUDE") {
                tilt_include = true;
            } else if !value.eq_ignore_ascii_case("NONE") {
                // External tilt file references are not supported offline.
                return Err(import_err(format!("unsupported IES TILT directive '{value}'")));
            }
            break;
        }
    }
    if !found_tilt {
        return Err(import_err("IES file is missing a TILT= header line"));
    }

    // Collect remaining numeric tokens strictly from ASCII (comma or whitespace
    // separated per LM-63).
    let mut tokens: Vec<f64> = Vec::new();
    for raw_line in lines {
        if !raw_line.is_ascii() {
            return Err(import_err("IES numeric data contains non-ASCII bytes"));
        }
        let line =
            std::str::from_utf8(raw_line).map_err(|_| import_err("IES numeric data contains non-ASCII bytes"))?;
        for raw in line.split(|c: char| c.is_ascii_whitespace() || c == ',') {
            if raw.is_empty() {
                continue;
            }
            let value = raw
                .parse::<f64>()
                .map_err(|_| import_err(format!("invalid numeric token '{raw}' in IES data")))?;
            if !value.is_finite() {
                return Err(import_err("IES data contains a non-finite numeric value"));
            }
            tokens.push(value);
        }
    }

    let mut cursor = 0usize;
    let next_f64 = |cursor: &mut usize, label: &str| -> Result<f64, AssetRegistryError> {
        let value = *tokens
            .get(*cursor)
            .ok_or_else(|| import_err(format!("IES file truncated while reading {label}")))?;
        *cursor += 1;
        Ok(value)
    };
    let next_usize = |cursor: &mut usize, label: &str| -> Result<usize, AssetRegistryError> {
        let raw = next_f64(cursor, label)?;
        if raw < 0.0 || raw.fract() != 0.0 || raw > MAX_IES_CANDELA_COUNT as f64 {
            return Err(import_err(format!("invalid integer {label} value {raw}")));
        }
        Ok(raw as usize)
    };

    if tilt_include {
        let _lamp_geom = next_f64(&mut cursor, "tilt lamp-to-luminaire geometry")?;
        let tilt_pairs = next_usize(&mut cursor, "tilt angle-multiplier pair count")?;
        if tilt_pairs > MAX_IES_ANGLE_COUNT {
            return Err(import_err(format!(
                "IES tilt pair count {tilt_pairs} exceeds limit {MAX_IES_ANGLE_COUNT}"
            )));
        }
        let tilt_tokens = tilt_pairs
            .checked_mul(2)
            .ok_or_else(|| import_err("IES tilt table size overflows"))?;
        if tokens.len().saturating_sub(cursor) < tilt_tokens {
            return Err(import_err(
                "IES file truncated while reading tilt angle-multiplier table",
            ));
        }
        cursor += tilt_tokens;
    }

    // Standard LM-63 header line 1 (10 fields):
    // num_lamps, lumens_per_lamp, candela_multiplier, num_vertical, num_horizontal,
    // photometric_type, units_type, width, length, height
    let _num_lamps = next_f64(&mut cursor, "number of lamps")?;
    let _lumens_per_lamp = next_f64(&mut cursor, "lumens per lamp")?;
    let candela_multiplier = next_f64(&mut cursor, "candela multiplier")?;
    let num_vertical = next_usize(&mut cursor, "vertical angle count")?;
    let num_horizontal = next_usize(&mut cursor, "horizontal angle count")?;
    let photometric_type = next_usize(&mut cursor, "photometric type")?;
    let _units_type = next_f64(&mut cursor, "units type")?;
    let _width = next_f64(&mut cursor, "luminaire width")?;
    let _length = next_f64(&mut cursor, "luminaire length")?;
    let _height = next_f64(&mut cursor, "luminaire height")?;

    // Header line 2 (3 fields): ballast_factor, future_use / ballast_lamp_factor, input_watts
    let ballast_factor = next_f64(&mut cursor, "ballast factor")?;
    let future_factor = next_f64(&mut cursor, "ballast-lamp photometric factor")?;
    let _input_watts = next_f64(&mut cursor, "input watts")?;

    if photometric_type != 1 {
        return Err(import_err(format!(
            "unsupported IES photometric type {photometric_type}; only Type C (1) is supported"
        )));
    }
    if num_vertical < 2 || num_horizontal == 0 {
        return Err(import_err(
            "IES profile requires at least 2 vertical angles and 1 horizontal angle",
        ));
    }
    if num_vertical > MAX_IES_ANGLE_COUNT || num_horizontal > MAX_IES_ANGLE_COUNT {
        return Err(import_err(format!(
            "IES angle counts ({num_vertical} vertical, {num_horizontal} horizontal) exceed limit {MAX_IES_ANGLE_COUNT}"
        )));
    }
    if candela_multiplier < 0.0 || ballast_factor < 0.0 || future_factor < 0.0 {
        return Err(import_err("IES photometric multipliers must be non-negative"));
    }

    let total_candela = num_horizontal
        .checked_mul(num_vertical)
        .ok_or_else(|| import_err("IES candela table size overflows"))?;
    if total_candela > MAX_IES_CANDELA_COUNT {
        return Err(import_err(format!(
            "IES candela count {total_candela} exceeds limit {MAX_IES_CANDELA_COUNT}"
        )));
    }
    let required_tokens = num_vertical
        .checked_add(num_horizontal)
        .and_then(|sum| sum.checked_add(total_candela))
        .ok_or_else(|| import_err("IES table token count overflows"))?;
    let remaining_tokens = tokens.len().saturating_sub(cursor);
    if remaining_tokens < required_tokens {
        return Err(import_err(format!(
            "IES file truncated: header requires {required_tokens} values, only {remaining_tokens} remain"
        )));
    }

    let mut vertical_angles = Vec::with_capacity(num_vertical);
    for _ in 0..num_vertical {
        vertical_angles.push(next_f64(&mut cursor, "vertical angle")?);
    }
    validate_angles(&vertical_angles, 0.0, 180.0, "vertical")?;

    let mut horizontal_angles = Vec::with_capacity(num_horizontal);
    for _ in 0..num_horizontal {
        horizontal_angles.push(next_f64(&mut cursor, "horizontal angle")?);
    }
    validate_angles(&horizontal_angles, 0.0, 360.0, "horizontal")?;

    let scale = candela_multiplier * ballast_factor * future_factor;
    let mut candela = Vec::with_capacity(total_candela);
    let mut peak = 0.0_f64;
    for _ in 0..total_candela {
        let raw = next_f64(&mut cursor, "candela value")?;
        if raw < 0.0 {
            return Err(import_err(format!("IES candela value {raw} must be non-negative")));
        }
        let scaled = raw * scale;
        if !scaled.is_finite() {
            return Err(import_err("scaled IES candela value overflowed"));
        }
        peak = peak.max(scaled);
        candela.push(scaled);
    }

    let symmetry = classify_horizontal_symmetry(&horizontal_angles)?;
    let theta_min = vertical_angles[0];
    let theta_max = *vertical_angles.last().unwrap();
    let phi_min = horizontal_angles[0];
    let phi_max = *horizontal_angles.last().unwrap();

    let theta_samples = IES_THETA_SAMPLES;
    let phi_samples = match symmetry {
        IesSymmetry::Axial => 1,
        IesSymmetry::Quadrant | IesSymmetry::Half | IesSymmetry::Full => IES_ASYMMETRIC_PHI_SAMPLES,
    };

    let mut values = Vec::with_capacity((theta_samples as usize) * (phi_samples as usize));
    for row in 0..phi_samples {
        let target_phi = if phi_samples == 1 {
            horizontal_angles[0]
        } else {
            let deg = 360.0 * (row as f64) / ((phi_samples - 1) as f64);
            fold_phi(deg, symmetry)
        };
        for col in 0..theta_samples {
            let u = (col as f64) / ((theta_samples - 1) as f64);
            let target_theta = theta_min + (theta_max - theta_min) * u;
            let raw_val = sample_bilinear(&vertical_angles, &horizontal_angles, &candela, target_theta, target_phi);
            let normalized = if peak > 0.0 {
                (raw_val / peak).clamp(0.0, 1.0)
            } else {
                0.0
            };
            values.push(normalized as f32);
        }
    }

    Ok(IesTable {
        theta_samples,
        phi_samples,
        theta_min_deg: theta_min as f32,
        theta_max_deg: theta_max as f32,
        phi_min_deg: phi_min as f32,
        phi_max_deg: phi_max as f32,
        symmetry,
        values,
    })
}

fn validate_angles(angles: &[f64], min: f64, max: f64, label: &str) -> Result<(), AssetRegistryError> {
    for (idx, &angle) in angles.iter().enumerate() {
        if angle < min || angle > max {
            return Err(import_err(format!(
                "IES {label} angle {angle} is outside {min}..={max}"
            )));
        }
        if idx > 0 && angle <= angles[idx - 1] {
            return Err(import_err(format!("IES {label} angles must be strictly ascending")));
        }
    }
    Ok(())
}

fn classify_horizontal_symmetry(horizontal_angles: &[f64]) -> Result<IesSymmetry, AssetRegistryError> {
    if horizontal_angles.len() == 1 {
        return Ok(IesSymmetry::Axial);
    }
    let first = horizontal_angles[0];
    let last = *horizontal_angles.last().unwrap();
    if first > 1e-3 {
        return Err(import_err(format!(
            "IES horizontal angles must start at 0 degrees for multi-plane Type C photometry (got {first})"
        )));
    }
    if (last - 90.0).abs() <= 1e-3 {
        Ok(IesSymmetry::Quadrant)
    } else if (last - 180.0).abs() <= 1e-3 {
        Ok(IesSymmetry::Half)
    } else {
        Ok(IesSymmetry::Full)
    }
}

/// Fold a horizontal angle in `0..=360` degrees into the authored LM-63
/// symmetry sector.
fn fold_phi(deg: f64, symmetry: IesSymmetry) -> f64 {
    let wrapped = deg.rem_euclid(360.0);
    match symmetry {
        IesSymmetry::Axial => 0.0,
        IesSymmetry::Quadrant => {
            let half = if wrapped > 180.0 { 360.0 - wrapped } else { wrapped };
            if half > 90.0 { 180.0 - half } else { half }
        }
        IesSymmetry::Half => {
            if wrapped > 180.0 {
                360.0 - wrapped
            } else {
                wrapped
            }
        }
        IesSymmetry::Full => wrapped,
    }
}

fn find_bracket(sorted: &[f64], target: f64) -> (usize, usize, f64) {
    if sorted.len() <= 1 || target <= sorted[0] {
        return (0, 0, 0.0);
    }
    let last = sorted.len() - 1;
    if target >= sorted[last] {
        return (last, last, 0.0);
    }
    let hi = sorted.partition_point(|&v| v < target);
    let lo = hi.saturating_sub(1);
    let span = sorted[hi] - sorted[lo];
    let t = if span > 0.0 {
        ((target - sorted[lo]) / span).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (lo, hi, t)
}

fn sample_bilinear(vertical: &[f64], horizontal: &[f64], candela: &[f64], target_theta: f64, target_phi: f64) -> f64 {
    let nv = vertical.len();
    let (v0, v1, tv) = find_bracket(vertical, target_theta);
    let (h0, h1, th) = if horizontal.len() > 1 && target_phi > *horizontal.last().unwrap() {
        // Wrap between the last authored plane and 360 degrees (plane 0).
        let last = horizontal.len() - 1;
        let span = 360.0 - horizontal[last];
        let t = if span > 0.0 {
            ((target_phi - horizontal[last]) / span).clamp(0.0, 1.0)
        } else {
            0.0
        };
        (last, 0, t)
    } else {
        find_bracket(horizontal, target_phi)
    };

    let c00 = candela[h0 * nv + v0];
    let c10 = candela[h0 * nv + v1];
    let c01 = candela[h1 * nv + v0];
    let c11 = candela[h1 * nv + v1];

    let a = c00 + (c10 - c00) * tv;
    let b = c01 + (c11 - c01) * tv;
    a + (b - a) * th
}

#[cfg(test)]
#[path = "tests/ies_importer/mod.rs"]
mod tests;
