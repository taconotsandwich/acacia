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
