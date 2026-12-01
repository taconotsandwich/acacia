use acacia_core::PackCompression;

use super::*;

#[test]
fn round_trip_none() {
    let data = b"no compression at all".to_vec();
    let compressed = compress(&data, PackCompression::None).expect("compress failed");
    let decompressed = decompress(&compressed, PackCompression::None).expect("decompress failed");
    assert_eq!(decompressed, data);
}

#[cfg(feature = "lz4")]
#[test]
fn round_trip_lz4() {
    let data: Vec<u8> = (0u8..=255).cycle().take(4096).collect();
    let compressed = compress(&data, PackCompression::Lz4).expect("compress failed");
    let decompressed = decompress(&compressed, PackCompression::Lz4).expect("decompress failed");
    assert_eq!(decompressed, data);
}

#[cfg(feature = "zstd")]
#[test]
fn round_trip_zstd() {
    let data: Vec<u8> = b"zstd pattern ".iter().cycle().copied().take(4096).collect();
    let compressed = compress(&data, PackCompression::Zstd).expect("compress failed");
    let decompressed = decompress(&compressed, PackCompression::Zstd).expect("decompress failed");
    assert_eq!(decompressed, data);
}

#[test]
fn compress_empty_none() {
    let compressed = compress(&[], PackCompression::None).expect("compress failed");
    let decompressed = decompress(&compressed, PackCompression::None).expect("decompress failed");
    assert!(decompressed.is_empty());
}

#[cfg(feature = "lz4")]
#[test]
fn compress_empty_lz4() {
    let compressed = compress(&[], PackCompression::Lz4).expect("compress failed");
    let decompressed = decompress(&compressed, PackCompression::Lz4).expect("decompress failed");
    assert!(decompressed.is_empty());
}

#[cfg(feature = "zstd")]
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

    let low = compress_with_level(&data, PackCompression::Zstd, DEFAULT_ZSTD_LEVEL).expect("compress level 3 failed");
    let high = compress_with_level(&data, PackCompression::Zstd, MAX_ZSTD_LEVEL).expect("compress level 19 failed");

    // A higher level yields a payload no larger than the default level for
    // this highly-compressible input.
    assert!(
        high.len() <= low.len(),
        "level {MAX_ZSTD_LEVEL} ({}) should not exceed level {DEFAULT_ZSTD_LEVEL} ({})",
        high.len(),
        low.len()
    );

    // Both frames decode identically without knowing the encode level.
    let from_low = decompress(&low, PackCompression::Zstd).expect("decompress low failed");
    let from_high = decompress(&high, PackCompression::Zstd).expect("decompress high failed");
    assert_eq!(from_low, data);
    assert_eq!(from_high, data);
}

#[cfg(feature = "zstd")]
#[test]
fn compress_empty_zstd() {
    let compressed = compress(&[], PackCompression::Zstd).expect("compress failed");
    let decompressed = decompress(&compressed, PackCompression::Zstd).expect("decompress failed");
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

    #[cfg(all(feature = "lz4", feature = "zstd"))]
    let methods = [PackCompression::None, PackCompression::Lz4, PackCompression::Zstd];
    #[cfg(all(feature = "lz4", not(feature = "zstd")))]
    let methods = [PackCompression::None, PackCompression::Lz4];
    #[cfg(all(not(feature = "lz4"), feature = "zstd"))]
    let methods = [PackCompression::None, PackCompression::Zstd];
    #[cfg(all(not(feature = "lz4"), not(feature = "zstd")))]
    let methods = [PackCompression::None];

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

    let raw = compress(&data, PackCompression::None).expect("compress failed");
    let compressed = compress(&data, PackCompression::Lz4).expect("compress failed");

    assert!(
        compressed.len() < raw.len(),
        "LZ4 ({}) should be smaller than uncompressed ({})",
        compressed.len(),
        raw.len()
    );
}
