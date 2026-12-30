//! Shared RGBA8 encoding and decoding for baked ANSI/IES LM-63 photometric
//! lookup tables.
//!
//! Layout of an IES `acacia.image.texture` (`ImageFormat::Rgba8`, linear data,
//! mip count 1):
//!
//! - Width: `theta_samples` (`>= 2`, importer uses [`IES_THETA_SAMPLES`]).
//! - Height: `1 + phi_samples` (`phi_samples >= 1`; row 0 is the fixed header,
//!   rows `1..height` store normalized candela values in `[0.0, 1.0]`).
//! - Row 0 (header pixels, little-endian `f32` bytes where noted):
//!   - `(0, 0)`: magic bytes `b"AIES"`
//!   - `(1, 0)`: `[version (= 0), symmetry (0..=3), 0, 255]`
//!   - `(2, 0)`: `theta_min_deg.to_le_bytes()` (`0.0..=180.0`)
//!   - `(3, 0)`: `theta_max_deg.to_le_bytes()` (`theta_min_deg..=180.0`)
//!   - `(4, 0)`: `phi_min_deg.to_le_bytes()` (`0.0..=360.0`)
//!   - `(5, 0)`: `phi_max_deg.to_le_bytes()` (`phi_min_deg..=360.0`)
//!   - `(6..width, 0)`: `[0, 0, 0, 255]`
//! - Rows `1..height` (data pixels):
//!   - `q = round(clamp(value, 0.0, 1.0) * 65535.0) as u16`
//!   - `R = (q >> 8) as u8`, `G = (q & 0xFF) as u8`, `B = 0`, `A = 255`
//!
//! Both the IES importer tests (`acacia-rendering3d-import`) and the GPU LUT
//! upload (`acacia-material`) decode through [`decode_ies_rgba8`].

/// Four-byte magic stored in header pixel `(0, 0)`.
pub const IES_TEXTURE_MAGIC: [u8; 4] = *b"AIES";
/// Encoded IES texture layout version (kept at 0).
pub const IES_TEXTURE_VERSION: u8 = 0;
/// Minimum texture width needed to hold the 6 fixed header pixels.
pub const IES_MIN_HEADER_WIDTH: u32 = 6;
/// Standard vertical-angle (`theta`) resolution baked by the IES importer.
pub const IES_THETA_SAMPLES: u32 = 128;
/// Standard horizontal-angle (`phi`) rows for non-axial profiles (`0..=360`
/// degrees inclusive, with the last row duplicating `0` degrees for seamless
/// bilinear wrap inside a texture atlas).
pub const IES_ASYMMETRIC_PHI_SAMPLES: u32 = 65;

/// Horizontal photometric symmetry recorded from the source LM-63 file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum IesSymmetry {
    /// Single horizontal angle (`0` degrees): rotationally symmetric.
    Axial = 0,
    /// Horizontal angles span `0..=90` degrees (quadrant symmetry).
    Quadrant = 1,
    /// Horizontal angles span `0..=180` degrees (bilateral symmetry).
    Half = 2,
    /// Horizontal angles span `0..=360` degrees (full asymmetric distribution).
    Full = 3,
}

impl IesSymmetry {
    pub fn from_u8(value: u8) -> Option<Self> {
        match value {
            0 => Some(Self::Axial),
            1 => Some(Self::Quadrant),
            2 => Some(Self::Half),
            3 => Some(Self::Full),
            _ => None,
        }
    }
}

/// Decoded normalized IES photometric table.
#[derive(Debug, Clone, PartialEq)]
pub struct IesTable {
    /// Number of vertical (`theta`) samples per row (`>= 6`).
    pub theta_samples: u32,
    /// Number of horizontal (`phi`) rows (`1` for axial, `>= 2` for full
    /// `0..=360` degree wrap).
    pub phi_samples: u32,
    /// Minimum vertical angle in degrees (`0.0..=180.0`).
    pub theta_min_deg: f32,
    /// Maximum vertical angle in degrees (`theta_min_deg..=180.0`).
    pub theta_max_deg: f32,
    /// Minimum authored horizontal angle in degrees (`0.0..=360.0`).
    pub phi_min_deg: f32,
    /// Maximum authored horizontal angle in degrees (`phi_min_deg..=360.0`).
    pub phi_max_deg: f32,
    /// Horizontal symmetry of the source IES file.
    pub symmetry: IesSymmetry,
    /// Row-major normalized candela values in `[0.0, 1.0]`, length
    /// `theta_samples * phi_samples`.
    pub values: Vec<f32>,
}

/// Why encoding or decoding an IES RGBA8 texture failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum IesEncodingError {
    #[error("IES texture dimensions are invalid for header and candela table")]
    InvalidDimensions,
    #[error("IES texture byte length does not match RGBA8 dimensions")]
    InvalidByteLength,
    #[error("IES texture header magic is missing or unrecognized")]
    InvalidMagic,
    #[error("unsupported IES texture encoding version {0}")]
    UnsupportedVersion(u8),
    #[error("unknown IES horizontal symmetry code {0}")]
    InvalidSymmetry(u8),
    #[error("IES angle ranges are non-finite or out of bounds")]
    InvalidAngleRange,
    #[error("IES candela values are non-finite or outside 0..=1")]
    InvalidValues,
}

fn validate_table_header(
    theta_samples: u32,
    phi_samples: u32,
    theta_min_deg: f32,
    theta_max_deg: f32,
    phi_min_deg: f32,
    phi_max_deg: f32,
) -> Result<(), IesEncodingError> {
    if theta_samples < IES_MIN_HEADER_WIDTH || phi_samples == 0 {
        return Err(IesEncodingError::InvalidDimensions);
    }
    let angles = [theta_min_deg, theta_max_deg, phi_min_deg, phi_max_deg];
    if !angles.iter().all(|a| a.is_finite())
        || theta_min_deg < 0.0
        || theta_max_deg > 180.0
        || theta_min_deg > theta_max_deg
        || phi_min_deg < 0.0
        || phi_max_deg > 360.0
        || phi_min_deg > phi_max_deg
    {
        return Err(IesEncodingError::InvalidAngleRange);
    }
    Ok(())
}

/// Encode `table` into a linear RGBA8 pixel buffer `(width, height, rgba)`.
pub fn encode_ies_rgba8(table: &IesTable) -> Result<(u32, u32, Vec<u8>), IesEncodingError> {
    validate_table_header(
        table.theta_samples,
        table.phi_samples,
        table.theta_min_deg,
        table.theta_max_deg,
        table.phi_min_deg,
        table.phi_max_deg,
    )?;
    let expected_values = (table.theta_samples as usize)
        .checked_mul(table.phi_samples as usize)
        .ok_or(IesEncodingError::InvalidDimensions)?;
    if table.values.len() != expected_values {
        return Err(IesEncodingError::InvalidValues);
    }
    if table.values.iter().any(|v| !v.is_finite() || *v < 0.0 || *v > 1.0) {
        return Err(IesEncodingError::InvalidValues);
    }

    let width = table.theta_samples;
    let height = table
        .phi_samples
        .checked_add(1)
        .ok_or(IesEncodingError::InvalidDimensions)?;
    let byte_len = (width as usize)
        .checked_mul(height as usize)
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or(IesEncodingError::InvalidDimensions)?;
    let mut rgba = vec![0u8; byte_len];

    // Row 0: fixed metadata header.
    let write_pixel = |buf: &mut [u8], col: u32, bytes: [u8; 4]| {
        let offset = (col as usize) * 4;
        buf[offset..offset + 4].copy_from_slice(&bytes);
    };
    write_pixel(&mut rgba, 0, IES_TEXTURE_MAGIC);
    write_pixel(&mut rgba, 1, [IES_TEXTURE_VERSION, table.symmetry as u8, 0, 255]);
    write_pixel(&mut rgba, 2, table.theta_min_deg.to_le_bytes());
    write_pixel(&mut rgba, 3, table.theta_max_deg.to_le_bytes());
    write_pixel(&mut rgba, 4, table.phi_min_deg.to_le_bytes());
    write_pixel(&mut rgba, 5, table.phi_max_deg.to_le_bytes());
    for col in IES_MIN_HEADER_WIDTH..width {
        write_pixel(&mut rgba, col, [0, 0, 0, 255]);
    }

    // Rows 1..height: 16-bit normalized candela over R (high byte) and G (low byte).
    let row_bytes = (width as usize) * 4;
    for (index, &value) in table.values.iter().enumerate() {
        let q = (value.clamp(0.0, 1.0) * 65_535.0).round() as u16;
        let offset = row_bytes + index * 4;
        rgba[offset] = (q >> 8) as u8;
        rgba[offset + 1] = (q & 0xFF) as u8;
        rgba[offset + 2] = 0;
        rgba[offset + 3] = 255;
    }

    Ok((width, height, rgba))
}

/// Decode a linear RGBA8 IES texture produced by [`encode_ies_rgba8`].
///
/// Both the IES importer tests and the GPU upload read IES textures through
/// this single function.
pub fn decode_ies_rgba8(width: u32, height: u32, rgba: &[u8]) -> Result<IesTable, IesEncodingError> {
    if width < IES_MIN_HEADER_WIDTH || height < 2 {
        return Err(IesEncodingError::InvalidDimensions);
    }
    let expected_bytes = (width as usize)
        .checked_mul(height as usize)
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or(IesEncodingError::InvalidDimensions)?;
    if rgba.len() != expected_bytes {
        return Err(IesEncodingError::InvalidByteLength);
    }

    let read_pixel = |col: u32| -> [u8; 4] {
        let offset = (col as usize) * 4;
        [rgba[offset], rgba[offset + 1], rgba[offset + 2], rgba[offset + 3]]
    };

    if read_pixel(0) != IES_TEXTURE_MAGIC {
        return Err(IesEncodingError::InvalidMagic);
    }
    let meta = read_pixel(1);
    if meta[0] != IES_TEXTURE_VERSION {
        return Err(IesEncodingError::UnsupportedVersion(meta[0]));
    }
    let symmetry = IesSymmetry::from_u8(meta[1]).ok_or(IesEncodingError::InvalidSymmetry(meta[1]))?;
    let theta_min_deg = f32::from_le_bytes(read_pixel(2));
    let theta_max_deg = f32::from_le_bytes(read_pixel(3));
    let phi_min_deg = f32::from_le_bytes(read_pixel(4));
    let phi_max_deg = f32::from_le_bytes(read_pixel(5));

    let phi_samples = height - 1;
    validate_table_header(
        width,
        phi_samples,
        theta_min_deg,
        theta_max_deg,
        phi_min_deg,
        phi_max_deg,
    )?;

    let row_bytes = (width as usize) * 4;
    let count = (width as usize) * (phi_samples as usize);
    let mut values = Vec::with_capacity(count);
    for index in 0..count {
        let offset = row_bytes + index * 4;
        let q = u16::from_be_bytes([rgba[offset], rgba[offset + 1]]);
        values.push(f32::from(q) / 65_535.0);
    }

    Ok(IesTable {
        theta_samples: width,
        phi_samples,
        theta_min_deg,
        theta_max_deg,
        phi_min_deg,
        phi_max_deg,
        symmetry,
        values,
    })
}

#[cfg(test)]
#[path = "tests/ies_encoding.rs"]
mod tests;
