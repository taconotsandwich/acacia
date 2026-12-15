use std::path::Path;

use super::*;

#[test]
fn sphere_overlap_handles_inside_outside() {
    let tile_min = Vec3::new(0.0, 0.0, 0.0);
    let tile_max = Vec3::new(10.0, 0.0, 10.0);
    assert!(sphere_overlaps_tile_xz((5.0, 5.0), 1.0, tile_min, tile_max));
    assert!(sphere_overlaps_tile_xz((-1.0, 5.0), 2.0, tile_min, tile_max));
    assert!(!sphere_overlaps_tile_xz((50.0, 50.0), 1.0, tile_min, tile_max));
}

#[test]
fn filesystem_source_resolves_path() {
    let src = FilesystemTileSource::new("/tmp/tiles");
    assert_eq!(src.tile_directory(), Path::new("/tmp/tiles"));
    assert_eq!(src.name_pattern(), None);
    let p = src.path_for(TileCoord::new(2, -3));
    assert_eq!(p, Path::new("/tmp/tiles/tile_2_-3.atil"));
}

#[test]
fn filesystem_source_with_pattern() {
    let src = FilesystemTileSource::with_pattern("/tmp", "t-{x}-{z}.bin");
    assert_eq!(src.tile_directory(), Path::new("/tmp"));
    assert_eq!(src.name_pattern(), Some("t-{x}-{z}.bin"));
    let p = src.path_for(TileCoord::new(1, 1));
    assert_eq!(p, Path::new("/tmp/t-1-1.bin"));
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn filesystem_source_io_error_exposes_std_io_source() {
    use std::error::Error;

    let dir = tempfile::tempdir().expect("tempdir");
    let tile_path = dir.path().join("tile_0_0.atil");
    std::fs::create_dir(&tile_path).expect("create directory at tile path");
    let source = FilesystemTileSource::new(dir.path());
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("tokio runtime");
    let error = runtime
        .block_on(source.load_tile_bytes(TileCoord::new(0, 0)))
        .unwrap_err();
    assert!(matches!(error, TileSourceError::Io(_)));
    assert!(
        error
            .source()
            .and_then(|source| source.downcast_ref::<std::io::Error>())
            .is_some()
    );
}
