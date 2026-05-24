//! End-to-end asset-IO integration test.
//!
//! Closes the verification gap where the existing loader tests use
//! synthetic in-memory bytes only — nothing covers the full
//! "write to disk → read from disk → loader.load() → struct"
//! path. A regression in file-I/O wiring (encoding error, missing
//! magic, LZ4 wrapper handling) would not surface in the unit
//! tests alone.
//!
//! Two scenarios exercised here:
//!
//! 1. `terrain_descriptor_round_trips_through_disk`: emits a
//!    `.terrain` TOML to a tempdir and round-trips it via
//!    `TerrainDataLoader.load()` against the bytes read back from
//!    disk. Validates the TOML parser + asset-path resolution
//!    against real I/O.
//! 2. `terrain_tile_round_trips_through_disk_with_lz4`: encodes a
//!    `TerrainTileData` to bytes via `encode_tile`, wraps with
//!    `wrap_lz4`, writes to a tempdir, reads back, and calls
//!    `TerrainTileDataLoader.load()`. Validates the binary
//!    encoder + LZ4 wrapper + chunk parser against real file I/O.

use acacia_core::AssetId;
use acacia_loader::loader::{AssetLoader, LoadContext};
use acacia_terrain::tile_loader::encode_tile;
use acacia_terrain::{
    wrap_lz4, HeightmapFormat, HoleMask, TerrainDataLoader, TerrainTileData, TerrainTileDataLoader,
};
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
fn terrain_descriptor_round_trips_through_disk() {
    let dir = tempdir("descriptor");
    let path = dir.join("scene.terrain");
    let toml = r#"
[terrain]
grid_size = [2, 2]
tile_world_size = 64.0
height_range = [0.0, 100.0]
heightmap_resolution = 65
heightmap_format = "R16Unorm"
splatmap_resolution = 65

[[layers]]
name = "grass"
albedo = "00000000-0000-0000-0000-000000000001"
roughness = 0.5
tiling = [4.0, 4.0]
height_scale = 0.5
"#;
    fs::write(&path, toml).expect("write descriptor");

    let bytes = fs::read(&path).expect("read descriptor");
    let mut ctx = LoadContext::new(AssetId::new());
    let data = TerrainDataLoader
        .load(&bytes, &mut ctx)
        .expect("loader should parse round-tripped TOML");
    assert_eq!(data.grid_size, UVec2::new(2, 2));
    assert_eq!(data.tile_world_size, 64.0);
    assert_eq!(data.height_range, (0.0, 100.0));
    assert_eq!(data.heightmap_resolution, 65);
    assert_eq!(data.heightmap_format, HeightmapFormat::R16Unorm);
    assert_eq!(data.layers.len(), 1);
    assert_eq!(data.layers[0].name, "grass");
    // The loader registers the texture handle as a dependency so
    // the asset server preloads it.
    assert_eq!(ctx.dependencies.len(), 1);

    let _ = fs::remove_dir_all(&dir);
}

/// Confirms the checked-in sample asset under
/// `assets/terrain/example.terrain` actually parses through the
/// `TerrainDataLoader`. If a future edit to either the loader or
/// the sample breaks the contract, this test fails before authors
/// hit the same parse error.
#[test]
fn shipped_sample_descriptor_parses_through_loader() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("workspace root")
        .join("assets/terrain/example.terrain");
    if !path.exists() {
        eprintln!("skipping: sample descriptor not found at {path:?}");
        return;
    }
    let bytes = fs::read(&path).expect("read sample");
    let mut ctx = LoadContext::new(AssetId::new());
    let data = TerrainDataLoader
        .load(&bytes, &mut ctx)
        .expect("sample descriptor should parse");
    assert!(!data.layers.is_empty(), "sample should have layers");
    assert_eq!(data.grid_size, UVec2::new(2, 2));
}

#[test]
fn terrain_tile_round_trips_through_disk_with_lz4() {
    let dir = tempdir("tile");
    let path = dir.join("tile_0_0.terrain-tile");

    let resolution = 16;
    let pixels = (resolution * resolution) as usize;
    let mut heightmap = Vec::with_capacity(pixels * 2);
    // Linear ramp so the round-trip can confirm the exact bytes
    // survive both LZ4 and the chunk encoder.
    for i in 0..pixels {
        let value = ((i as u32 * u16::MAX as u32) / pixels as u32) as u16;
        heightmap.extend_from_slice(&value.to_le_bytes());
    }
    let tile = TerrainTileData {
        coord: UVec2::new(3, 7),
        heightmap,
        heightmap_mips: Vec::new(),
        splatmaps: vec![vec![0xab; pixels * 4]],
        hole_mask: HoleMask::new(resolution),
        detail_density: vec![0u8; pixels],
        normal_map: Vec::new(),
    };

    // Encode -> wrap -> write -> read -> load.
    let raw = encode_tile(&tile, HeightmapFormat::R16Unorm).expect("encode");
    let wrapped = wrap_lz4(&raw);
    fs::write(&path, &wrapped).expect("write tile");

    let bytes = fs::read(&path).expect("read tile");
    let mut ctx = LoadContext::new(AssetId::new());
    let decoded = TerrainTileDataLoader
        .load(&bytes, &mut ctx)
        .expect("loader should decompress + parse LZ4-wrapped tile");
    assert_eq!(decoded.coord, UVec2::new(3, 7));
    assert_eq!(decoded.heightmap.len(), pixels * 2);
    assert_eq!(decoded.heightmap, tile.heightmap, "heightmap bytes match");
    assert_eq!(decoded.splatmaps.len(), 1);
    assert_eq!(decoded.splatmaps[0], tile.splatmaps[0]);
    assert_eq!(decoded.hole_mask.resolution(), resolution);
    assert_eq!(decoded.detail_density.len(), pixels);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn terrain_tile_round_trips_through_disk_uncompressed() {
    // Same round-trip but skipping `wrap_lz4` confirms the loader
    // is correctly back-compat with uncompressed payloads (the LZ4
    // detection short-circuits when the wrapper magic is absent).
    let dir = tempdir("tile_raw");
    let path = dir.join("tile_0_0.terrain-tile");

    let resolution = 8;
    let pixels = (resolution * resolution) as usize;
    let tile = TerrainTileData {
        coord: UVec2::new(0, 0),
        heightmap: vec![0u8; pixels * 2],
        heightmap_mips: Vec::new(),
        splatmaps: Vec::new(),
        hole_mask: HoleMask::new(resolution),
        detail_density: vec![0u8; pixels],
        normal_map: Vec::new(),
    };
    let bytes = encode_tile(&tile, HeightmapFormat::R16Unorm).expect("encode");
    fs::write(&path, &bytes).expect("write tile");

    let read_back = fs::read(&path).expect("read tile");
    let mut ctx = LoadContext::new(AssetId::new());
    let decoded = TerrainTileDataLoader
        .load(&read_back, &mut ctx)
        .expect("loader should parse uncompressed tile");
    assert_eq!(decoded, tile);

    let _ = fs::remove_dir_all(&dir);
}
