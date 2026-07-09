use std::io::Read as IoRead;

use base64::Engine as _;
use serde_json::Value;

use super::{Orientation, PropertyValue, RenderOrder, TiledParseError};

pub(super) fn parse_property_value(
    ptype: &str,
    pval: Option<&Value>,
) -> Result<PropertyValue, TiledParseError> {
    match ptype {
        "string" | "unset" => Ok(PropertyValue::String(
            pval.and_then(|x| x.as_str()).unwrap_or("").to_string(),
        )),
        "int" => Ok(PropertyValue::Int(
            pval.and_then(|x| x.as_i64()).unwrap_or(0),
        )),
        "float" => Ok(PropertyValue::Float(
            pval.and_then(|x| x.as_f64()).unwrap_or(0.0),
        )),
        "bool" => Ok(PropertyValue::Bool(
            pval.and_then(|x| x.as_bool()).unwrap_or(false),
        )),
        "file" => Ok(PropertyValue::File(
            pval.and_then(|x| x.as_str()).unwrap_or("").to_string(),
        )),
        "color" => Ok(PropertyValue::Color(
            pval.and_then(|x| x.as_str()).unwrap_or("").to_string(),
        )),
        "object" => Ok(PropertyValue::Object(
            pval.and_then(|x| x.as_u64()).unwrap_or(0) as u32,
        )),
        other => Err(TiledParseError::InvalidValue {
            field: "property.type".to_string(),
            value: other.to_string(),
        }),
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
    v.get(field)
        .and_then(|x| x.as_u64())
        .map(|n| n as u32)
        .ok_or_else(|| TiledParseError::MissingField(field.to_string()))
}

pub(super) fn decode_base64_tile_data(
    data: &str,
    encoding: &str,
    compression: &str,
) -> Result<Vec<u32>, TiledParseError> {
    let raw = if encoding == "base64" {
        base64::engine::general_purpose::STANDARD.decode(data)?
    } else {
        return Err(TiledParseError::Unsupported(format!(
            "encoding: {encoding}"
        )));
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
            zstd::stream::copy_decode(raw.as_slice(), &mut out)
                .map_err(|e| TiledParseError::Zstd(e.to_string()))?;
            out
        }
        other => {
            return Err(TiledParseError::Unsupported(format!(
                "compression: {other}"
            )))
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
        .chunks_exact(4)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .collect())
}
