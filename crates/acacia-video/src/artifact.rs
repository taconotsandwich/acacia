//! Versioned envelope around the canonical media profile produced at import.

use acacia_loader::AssetError;

/// Content marker for an imported canonical video artifact.
pub const CANONICAL_VIDEO_ARTIFACT_MAGIC: &[u8; 4] = b"AVTR";

/// The first canonical transcode profile understood by the runtime.
///
/// There is no earlier profile to migrate: zero was never an artifact version.
pub const CANONICAL_VIDEO_ARTIFACT_V1: u32 = 1;

const HEADER_LEN: usize = 16;

/// Build the v1 header for a canonical media payload of `payload_len` bytes.
pub fn canonical_video_artifact_header_v1(payload_len: u64) -> [u8; HEADER_LEN] {
    let mut header = [0_u8; HEADER_LEN];
    header[..4].copy_from_slice(CANONICAL_VIDEO_ARTIFACT_MAGIC);
    header[4..8].copy_from_slice(&CANONICAL_VIDEO_ARTIFACT_V1.to_le_bytes());
    header[8..16].copy_from_slice(&payload_len.to_le_bytes());
    header
}

/// Wrap canonical media bytes in the v1 artifact envelope.
pub fn encode_canonical_video_artifact_v1(payload: &[u8]) -> Vec<u8> {
    let payload_len = u64::try_from(payload.len()).expect("slice length always fits u64");
    let mut encoded = Vec::with_capacity(HEADER_LEN + payload.len());
    encoded.extend_from_slice(&canonical_video_artifact_header_v1(payload_len));
    encoded.extend_from_slice(payload);
    encoded
}

/// Return the canonical media payload when `bytes` carry the artifact magic.
///
/// `None` means the bytes are loose media rather than an imported canonical
/// artifact. Once the magic is present, every malformed or unsupported header
/// is an error rather than a fallback to interpreting the envelope as media.
pub fn parse_canonical_video_artifact(bytes: &[u8]) -> Option<Result<&[u8], AssetError>> {
    if !bytes.starts_with(CANONICAL_VIDEO_ARTIFACT_MAGIC) {
        return None;
    }
    Some(parse_inner(bytes))
}

fn parse_inner(bytes: &[u8]) -> Result<&[u8], AssetError> {
    if bytes.len() < HEADER_LEN {
        return Err(format_error("canonical video artifact header is truncated"));
    }

    let version = u32::from_le_bytes(bytes[4..8].try_into().expect("four version bytes"));
    if version > CANONICAL_VIDEO_ARTIFACT_V1 {
        return Err(format_error(format!(
            "canonical video artifact version {version} is newer than supported version {CANONICAL_VIDEO_ARTIFACT_V1}"
        )));
    }
    if version < CANONICAL_VIDEO_ARTIFACT_V1 {
        return Err(format_error(format!(
            "canonical video artifact version {version} is unsupported; expected version {CANONICAL_VIDEO_ARTIFACT_V1}; v1 is the first version and has no predecessor to migrate"
        )));
    }

    let payload_len = u64::from_le_bytes(
        bytes[8..16]
            .try_into()
            .expect("eight canonical payload-length bytes"),
    );
    let payload_len = usize::try_from(payload_len)
        .map_err(|_| format_error("canonical video artifact payload length does not fit usize"))?;
    let end = HEADER_LEN
        .checked_add(payload_len)
        .ok_or_else(|| format_error("canonical video artifact payload range overflows"))?;
    if bytes.len() < end {
        return Err(format_error(format!(
            "canonical video artifact payload is truncated: declared {payload_len} bytes, found {}",
            bytes.len() - HEADER_LEN
        )));
    }
    if bytes.len() > end {
        return Err(format_error(format!(
            "canonical video artifact contains {} trailing bytes",
            bytes.len() - end
        )));
    }
    Ok(&bytes[HEADER_LEN..end])
}

fn format_error(message: impl Into<String>) -> AssetError {
    AssetError::Deserialize(message.into())
}

#[cfg(test)]
#[path = "tests/artifact/mod.rs"]
mod tests;
