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
mod tests {
    use super::*;

    #[test]
    fn round_trip_none() {
        let data = b"no compression at all".to_vec();
        let compressed = compress(&data, Compression::None).expect("compress failed");
        let decompressed = decompress(&compressed, Compression::None).expect("decompress failed");
        assert_eq!(decompressed, data);
    }

    #[cfg(feature = "lz4")]
    #[test]
    fn round_trip_lz4() {
        let data: Vec<u8> = (0u8..=255).cycle().take(4096).collect();
        let compressed = compress(&data, Compression::Lz4).expect("compress failed");
        let decompressed = decompress(&compressed, Compression::Lz4).expect("decompress failed");
        assert_eq!(decompressed, data);
    }

    #[cfg(all(not(target_arch = "wasm32"), feature = "zstd"))]
    #[test]
    fn round_trip_zstd() {
        let data: Vec<u8> = b"zstd pattern "
            .iter()
            .cycle()
            .copied()
            .take(4096)
            .collect();
        let compressed = compress(&data, Compression::Zstd).expect("compress failed");
        let decompressed = decompress(&compressed, Compression::Zstd).expect("decompress failed");
        assert_eq!(decompressed, data);
    }

    #[test]
    fn compress_empty_none() {
        let compressed = compress(&[], Compression::None).expect("compress failed");
        let decompressed = decompress(&compressed, Compression::None).expect("decompress failed");
        assert!(decompressed.is_empty());
    }

    #[cfg(feature = "lz4")]
    #[test]
    fn compress_empty_lz4() {
        let compressed = compress(&[], Compression::Lz4).expect("compress failed");
        let decompressed = decompress(&compressed, Compression::Lz4).expect("decompress failed");
        assert!(decompressed.is_empty());
    }

    #[cfg(all(not(target_arch = "wasm32"), feature = "zstd"))]
    #[test]
    fn zstd_level_threading_round_trip() {
        // Both the default level and the max `dist` level must decode to the
        // same bytes -- zstd decode is level-agnostic (the level lives in the
        // frame header, and `decompress` takes no level argument).
        let data: Vec<u8> = b"acacia zstd level threading "
            .iter()
            .cycle()
            .copied()
            .take(64 * 1024)
            .collect();

        let low = compress_with_level(&data, Compression::Zstd, DEFAULT_ZSTD_LEVEL)
            .expect("compress level 3 failed");
        let high = compress_with_level(&data, Compression::Zstd, MAX_ZSTD_LEVEL)
            .expect("compress level 19 failed");

        // A higher level yields a payload no larger than the default level for
        // this highly-compressible input.
        assert!(
            high.len() <= low.len(),
            "level {MAX_ZSTD_LEVEL} ({}) should not exceed level {DEFAULT_ZSTD_LEVEL} ({})",
            high.len(),
            low.len()
        );

        // Both frames decode identically without knowing the encode level.
        let from_low = decompress(&low, Compression::Zstd).expect("decompress low failed");
        let from_high = decompress(&high, Compression::Zstd).expect("decompress high failed");
        assert_eq!(from_low, data);
        assert_eq!(from_high, data);
    }

    #[cfg(all(not(target_arch = "wasm32"), feature = "zstd"))]
    #[test]
    fn compress_empty_zstd() {
        let compressed = compress(&[], Compression::Zstd).expect("compress failed");
        let decompressed = decompress(&compressed, Compression::Zstd).expect("decompress failed");
        assert!(decompressed.is_empty());
    }

    #[test]
    fn large_data_round_trip() {
        // 1 MB of repeating bytes -- highly compressible.
        let data: Vec<u8> = b"ACACIA_COMPRESS_TEST_"
            .iter()
            .cycle()
            .copied()
            .take(1024 * 1024)
            .collect();

        #[cfg(all(feature = "lz4", not(target_arch = "wasm32"), feature = "zstd"))]
        let methods = [Compression::None, Compression::Lz4, Compression::Zstd];
        #[cfg(all(
            feature = "lz4",
            not(all(not(target_arch = "wasm32"), feature = "zstd"))
        ))]
        let methods = [Compression::None, Compression::Lz4];
        #[cfg(all(not(feature = "lz4"), not(target_arch = "wasm32"), feature = "zstd"))]
        let methods = [Compression::None, Compression::Zstd];
        #[cfg(all(
            not(feature = "lz4"),
            not(all(not(target_arch = "wasm32"), feature = "zstd"))
        ))]
        let methods = [Compression::None];

        for method in methods {
            let compressed = compress(&data, method).expect("compress failed");
            let decompressed = decompress(&compressed, method).expect("decompress failed");
            assert_eq!(decompressed, data, "round-trip failed for {method:?}");
        }
    }

    #[cfg(feature = "lz4")]
    #[test]
    fn lz4_compressed_smaller_than_uncompressed() {
        let data: Vec<u8> = b"AAAAAAAAAAAAAAAAAAAAAAAA"
            .iter()
            .cycle()
            .copied()
            .take(10_000)
            .collect();

        let raw = compress(&data, Compression::None).expect("compress failed");
        let compressed = compress(&data, Compression::Lz4).expect("compress failed");

        assert!(
            compressed.len() < raw.len(),
            "LZ4 ({}) should be smaller than uncompressed ({})",
            compressed.len(),
            raw.len()
        );
    }
}
