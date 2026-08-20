use crate::catalog::Compression;
use crate::error::AssetError;

/// Zstd level used when a caller does not request a specific one. Fast to
/// encode; the choice for dev/release builds where load speed matters most.
#[cfg(any(feature = "authoring", test))]
pub const DEFAULT_ZSTD_LEVEL: i32 = 3;

/// Maximum practical zstd level, used by size-tuned `dist` builds. Slower to
/// encode for the smallest packs; decode cost is level-independent so the
/// runtime pays nothing extra.
#[cfg(any(feature = "authoring", test))]
pub const MAX_ZSTD_LEVEL: i32 = 19;

/// Compress `data` using `method` at the [`DEFAULT_ZSTD_LEVEL`]. Returns the
/// compressed bytes, or the original bytes when `method` is `Compression::None`.
#[cfg(any(feature = "authoring", test))]
pub fn compress(data: &[u8], method: Compression) -> Result<Vec<u8>, AssetError> {
    compress_with_level(data, method, DEFAULT_ZSTD_LEVEL)
}

/// Compress `data` using `method`, requesting `zstd_level` for the zstd path.
/// `zstd_level` is ignored by the `Lz4` and `None` methods. Zstd stores the
/// window information in its frame header, so decode never needs the level.
#[cfg(any(feature = "authoring", test))]
pub fn compress_with_level(
    data: &[u8],
    method: Compression,
    zstd_level: i32,
) -> Result<Vec<u8>, AssetError> {
    match method {
        Compression::None => Ok(data.to_vec()),
        #[cfg(feature = "lz4")]
        Compression::Lz4 => Ok(lz4_flex::compress_prepend_size(data)),
        #[cfg(not(feature = "lz4"))]
        Compression::Lz4 => Err(AssetError::Provider(
            "LZ4 compression is not enabled for this build".to_string(),
        )),
        #[cfg(all(not(target_arch = "wasm32"), feature = "zstd"))]
        Compression::Zstd => {
            zstd::encode_all(std::io::Cursor::new(data), zstd_level).map_err(AssetError::Io)
        }
        #[cfg(not(all(not(target_arch = "wasm32"), feature = "zstd")))]
        Compression::Zstd => {
            let _ = zstd_level;
            Err(AssetError::Provider(
                "zstd compression is not enabled for this build".to_string(),
            ))
        }
    }
}

/// Decompress `data` using `method`. Returns the decompressed bytes, or the
/// original bytes when `method` is `Compression::None`.
pub fn decompress(data: &[u8], method: Compression) -> Result<Vec<u8>, AssetError> {
    match method {
        Compression::None => Ok(data.to_vec()),
        #[cfg(feature = "lz4")]
        Compression::Lz4 => lz4_flex::decompress_size_prepended(data)
            .map_err(|e| AssetError::Deserialize(e.to_string())),
        #[cfg(not(feature = "lz4"))]
        Compression::Lz4 => Err(AssetError::Provider(
            "LZ4-compressed content groups are not enabled for this build".to_string(),
        )),
        #[cfg(all(not(target_arch = "wasm32"), feature = "zstd"))]
        Compression::Zstd => zstd::decode_all(std::io::Cursor::new(data)).map_err(AssetError::Io),
        #[cfg(not(all(not(target_arch = "wasm32"), feature = "zstd")))]
        Compression::Zstd => Err(AssetError::Provider(
            "zstd-compressed content groups are not enabled for this build".to_string(),
        )),
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "tests/compress/mod.rs"]
mod tests;
