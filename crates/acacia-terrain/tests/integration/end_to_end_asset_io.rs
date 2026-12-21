//! End-to-end asset-IO integration test.
//!
//! Closes the verification gap where the existing loader tests use
//! synthetic in-memory bytes only — nothing covers the full
//! "write to disk → read from disk → loader.load() → struct"
//! path. A regression in file-I/O wiring would not surface in the
//! unit tests alone.
//!
//! `terrain_tile_round_trips_through_disk` encodes a
//!    `TerrainTileData` to the typed payload envelope, writes it to a tempdir,
//!    reads it back, and calls `TerrainTileDataLoader.load()`.

use acacia_core::{AssetId, HeightmapFormat};
use acacia_loader::loader::{AssetLoader, LoadContext};
use acacia_terrain::tile_loader::{derived::rebuild_derived_tile_data, payload::encode_tile};
use acacia_terrain::{HoleMask, TerrainTileDataLoader};
use glam::UVec2;
use std::fs;
use std::path::PathBuf;

/// Tempdir helper. Returns a path inside `std::env::temp_dir()`
/// with a unique-per-test suffix; the calling test removes the
/// directory at the end. Tests use this rather than the `tempfile`
/// crate to avoid pulling in an extra dev-dependency for a single
/// integration test.
fn tempdir(stem: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("acacia_terrain_{stem}_{nanos}"));
    fs::create_dir_all(&dir).expect("create tempdir");
    dir
}

#[test]
fn terrain_tile_round_trips_through_disk() {
    let dir = tempdir("tile");
    let path = dir.join("tile_0_0.terrain-tile");

    let resolution = 16;
    let pixels = (resolution * resolution) as usize;
    let mut heightmap = Vec::with_capacity(pixels * 2);
    // Linear ramp so the round-trip can confirm the exact bytes survive.
    for i in 0..pixels {
        let value = ((i as u32 * u16::MAX as u32) / pixels as u32) as u16;
        heightmap.extend_from_slice(&value.to_le_bytes());
    }
    use acacia_terrain::engine::terrain3d as te;
    let mut tile = te::new_terrain_tile_data(te::TerrainTileDataFields {
        coord: UVec2::new(3, 7),
        heightmap,
        heightmap_mips: Vec::new(),
        splatmaps: vec![vec![0xab; pixels * 4]],
        hole_mask: HoleMask::new(resolution),
        detail_density: vec![0u8; pixels],
        normal_map: Vec::new(),
    });
    rebuild_derived_tile_data(&mut tile, HeightmapFormat::R16Unorm, (0.0, 1.0), 1.0).expect("derive fixture data");

    let encoded = encode_tile(&tile, HeightmapFormat::R16Unorm).expect("encode");
    fs::write(&path, &encoded).expect("write tile");

    let bytes = fs::read(&path).expect("read tile");
    let mut ctx = LoadContext::new(AssetId::new());
    let decoded = TerrainTileDataLoader
        .load(&bytes, &mut ctx)
        .expect("loader should parse typed terrain tile");
    assert_eq!(te::terrain_tile_data_coord(&decoded), UVec2::new(3, 7));
    assert_eq!(te::terrain_tile_data_heightmap(&decoded).len(), pixels * 2);
    assert_eq!(
        te::terrain_tile_data_heightmap(&decoded),
        te::terrain_tile_data_heightmap(&tile),
        "heightmap bytes match"
    );
    assert_eq!(te::terrain_tile_data_splatmaps(&decoded).len(), 1);
    assert_eq!(
        te::terrain_tile_data_splatmaps(&decoded)[0],
        te::terrain_tile_data_splatmaps(&tile)[0]
    );
    assert_eq!(te::terrain_tile_data_hole_mask(&decoded).resolution(), resolution);
    assert_eq!(te::terrain_tile_data_detail_density(&decoded).len(), pixels);

    let _ = fs::remove_dir_all(&dir);
}
