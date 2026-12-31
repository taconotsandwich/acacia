use std::io::Read as IoRead;

use acacia_core::Color32;
use base64::Engine as _;
use serde_json::Value;

use acacia_tilemap_core::{TilemapStaggerAxis, TilemapStaggerIndex};

use super::{Orientation, RenderOrder, TiledParseError};

/// Parses a Tiled color: `#RRGGBB`, or `#AARRGGBB` with alpha first, the
/// leading `#` optional.
pub(crate) fn parse_tiled_color(field: &str, value: &str) -> Result<Color32, TiledParseError> {
    let digits = value.strip_prefix('#').unwrap_or(value);
    let rgba = match digits.len() {
        6 => Some(digits.to_string()),
        8 => digits
            .get(2..)
            .zip(digits.get(..2))
            .map(|(rgb, alpha)| format!("{rgb}{alpha}")),
        _ => None,
    };
    rgba.as_deref()
        .and_then(Color32::from_hex)
        .ok_or_else(|| TiledParseError::InvalidValue {
            field: field.to_string(),
            value: value.to_string(),
        })
}

pub(super) fn required_v1_json_version(value: &Value) -> Result<String, TiledParseError> {
    let version = match value.get("version") {
        Some(Value::String(version)) => version.clone(),
        Some(Value::Number(version)) => version.to_string(),
        Some(other) => {
            return Err(TiledParseError::InvalidValue {
                field: "map.version".to_string(),
                value: other.to_string(),
            });
        }
        None => return Err(TiledParseError::MissingField("map.version".to_string())),
    };
    validate_v1_version("map.version", &version)?;
    Ok(version)
}

pub(super) fn validate_v1_version(field: &str, version: &str) -> Result<(), TiledParseError> {
    let major = version
        .split('.')
        .next()
        .and_then(|component| component.parse::<u32>().ok());
    if major == Some(1) {
        Ok(())
    } else {
        Err(TiledParseError::InvalidValue {
            field: field.to_string(),
            value: version.to_string(),
        })
    }
}

pub(super) fn parse_orientation(s: &str) -> Result<Orientation, TiledParseError> {
    match s {
        "orthogonal" => Ok(Orientation::Orthogonal),
        "isometric" => Ok(Orientation::Isometric),
        "staggered" => Ok(Orientation::Staggered),
        "hexagonal" => Ok(Orientation::Hexagonal),
        other => Err(TiledParseError::InvalidValue {
            field: "map.orientation".to_string(),
            value: other.to_string(),
        }),
    }
}

pub(super) fn parse_stagger_axis(s: &str) -> Result<TilemapStaggerAxis, TiledParseError> {
    match s {
        "x" => Ok(TilemapStaggerAxis::X),
        "y" => Ok(TilemapStaggerAxis::Y),
        other => Err(TiledParseError::InvalidValue {
            field: "map.staggeraxis".to_string(),
            value: other.to_string(),
        }),
    }
}

pub(super) fn parse_stagger_index(s: &str) -> Result<TilemapStaggerIndex, TiledParseError> {
    match s {
        "odd" => Ok(TilemapStaggerIndex::Odd),
        "even" => Ok(TilemapStaggerIndex::Even),
        other => Err(TiledParseError::InvalidValue {
            field: "map.staggerindex".to_string(),
            value: other.to_string(),
        }),
    }
}

pub(super) fn parse_render_order(s: &str) -> Result<RenderOrder, TiledParseError> {
    match s {
        "right-down" => Ok(RenderOrder::RightDown),
        "right-up" => Ok(RenderOrder::RightUp),
        "left-down" => Ok(RenderOrder::LeftDown),
        "left-up" => Ok(RenderOrder::LeftUp),
        other => Err(TiledParseError::InvalidValue {
            field: "map.renderorder".to_string(),
            value: other.to_string(),
        }),
    }
}

pub(super) fn req_u32(v: &Value, field: &str) -> Result<u32, TiledParseError> {
    let value = v
        .get(field)
        .ok_or_else(|| TiledParseError::MissingField(field.to_string()))?;
    value
        .as_u64()
        .and_then(|number| u32::try_from(number).ok())
        .ok_or_else(|| TiledParseError::InvalidValue {
            field: field.to_string(),
            value: value.to_string(),
        })
}

pub(super) fn decode_base64_tile_data(
    data: &str,
    encoding: &str,
    compression: &str,
) -> Result<Vec<u32>, TiledParseError> {
    let raw = if encoding == "base64" {
        base64::engine::general_purpose::STANDARD.decode(data)?
    } else {
        return Err(TiledParseError::Unsupported(format!("encoding: {encoding}")));
    };

    let bytes = match compression {
        "" | "none" => raw,
        "zlib" => {
            let mut decoder = flate2::read::ZlibDecoder::new(raw.as_slice());
            let mut out = Vec::new();
            decoder
                .read_to_end(&mut out)
                .map_err(|e| TiledParseError::Compression(e.to_string()))?;
            out
        }
        "gzip" => {
            let mut decoder = flate2::read::GzDecoder::new(raw.as_slice());
            let mut out = Vec::new();
            decoder
                .read_to_end(&mut out)
                .map_err(|e| TiledParseError::Compression(e.to_string()))?;
            out
        }
        "zstd" => {
            let mut out = Vec::new();
            zstd::stream::copy_decode(raw.as_slice(), &mut out).map_err(TiledParseError::Zstd)?;
            out
        }
        other => {
            return Err(TiledParseError::Unsupported(format!("compression: {other}")));
        }
    };

    // Each tile gid is a little-endian u32
    if bytes.len() % 4 != 0 {
        return Err(TiledParseError::Compression(format!(
            "decoded byte length {} is not a multiple of 4",
            bytes.len()
        )));
    }
    Ok(bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .collect())
}
