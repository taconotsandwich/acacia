#[cfg(not(target_arch = "wasm32"))]
use std::io::Cursor;

use crate::catalog::Compression;
use crate::error::AssetError;

/// Compress `data` using `method`. Returns the compressed bytes, or the
/// original bytes when `method` is `Compression::None`.
///
/// Wasm32 does not link the `zstd` C library (cc-rs cannot target
/// wasm32-unknown-unknown). On wasm the runtime is expected to ship
/// uncompressed or lz4-compressed catalogs; `Compression::Zstd` is rejected
/// at decompression time.
pub fn compress(data: &[u8], method: Compression) -> Result<Vec<u8>, AssetError> {
    match method {
        Compression::None => Ok(data.to_vec()),
        Compression::Lz4 => Ok(lz4_flex::compress_prepend_size(data)),
        #[cfg(not(target_arch = "wasm32"))]
        Compression::Zstd => zstd::encode_all(Cursor::new(data), 3).map_err(AssetError::Io),
        #[cfg(target_arch = "wasm32")]
        Compression::Zstd => Err(AssetError::Provider(
            "zstd compression is not supported on wasm32; pack assets uncompressed or use lz4"
                .to_string(),
        )),
    }
}

/// Decompress `data` using `method`. Returns the decompressed bytes, or the
/// original bytes when `method` is `Compression::None`.
pub fn decompress(data: &[u8], method: Compression) -> Result<Vec<u8>, AssetError> {
    match method {
        Compression::None => Ok(data.to_vec()),
        Compression::Lz4 => lz4_flex::decompress_size_prepended(data)
            .map_err(|e| AssetError::Deserialize(e.to_string())),
        #[cfg(not(target_arch = "wasm32"))]
        Compression::Zstd => zstd::decode_all(Cursor::new(data)).map_err(AssetError::Io),
        #[cfg(target_arch = "wasm32")]
        Compression::Zstd => Err(AssetError::Provider(
            "zstd decompression is not supported on wasm32; pack assets uncompressed or use lz4"
                .to_string(),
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

    #[test]
    fn round_trip_lz4() {
        let data: Vec<u8> = (0u8..=255).cycle().take(4096).collect();
        let compressed = compress(&data, Compression::Lz4).expect("compress failed");
        let decompressed = decompress(&compressed, Compression::Lz4).expect("decompress failed");
        assert_eq!(decompressed, data);
    }

    #[cfg(not(target_arch = "wasm32"))]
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

    #[test]
    fn compress_empty_lz4() {
        let compressed = compress(&[], Compression::Lz4).expect("compress failed");
        let decompressed = decompress(&compressed, Compression::Lz4).expect("decompress failed");
        assert!(decompressed.is_empty());
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn compress_empty_zstd() {
        let compressed = compress(&[], Compression::Zstd).expect("compress failed");
        let decompressed = decompress(&compressed, Compression::Zstd).expect("decompress failed");
        assert!(decompressed.is_empty());
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn large_data_round_trip() {
        // 1 MB of repeating bytes -- highly compressible.
        let data: Vec<u8> = b"ACACIA_COMPRESS_TEST_"
            .iter()
            .cycle()
            .copied()
            .take(1024 * 1024)
            .collect();

        for method in [Compression::None, Compression::Lz4, Compression::Zstd] {
            let compressed = compress(&data, method).expect("compress failed");
            let decompressed = decompress(&compressed, method).expect("decompress failed");
            assert_eq!(decompressed, data, "round-trip failed for {method:?}");
        }
    }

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
