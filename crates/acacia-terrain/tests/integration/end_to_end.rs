//! End-to-end integration tests driving the `acacia-terrain` public API
//! the same way a downstream consumer crate would. Every test uses the
//! re-exports from `acacia_terrain::*` (and the public `tile_loader`
//! module) — no `crate::` paths, no internal module access. A
//! re-export that gets accidentally dropped will fail to compile here.
//!
//! Scope: the static / CPU-side public surface that has landed so far.
//! Once slice 3 introduces ECS systems, this file gains a parallel
//! `tests/streaming_integration.rs`.

use acacia_core::{AssetId, HeightmapFormat};
use acacia_loader::loader::{AssetLoader, LoadContext};
use acacia_terrain::tile_loader::{derived::rebuild_derived_tile_data, payload::encode_tile};
use acacia_terrain::{HoleMask, MAX_RESOLUTION, RawHoleMask, TerrainTileData, TerrainTileDataLoader};
use glam::UVec2;

fn small_tile(resolution: u32, splatmap_count: usize) -> TerrainTileData {
    let pixels = (resolution * resolution) as usize;
    let mut mask = HoleMask::new(resolution);
    mask.set_hole(0, 0, true).unwrap();
    mask.set_hole(resolution / 2, resolution / 3, true).unwrap();
    let mut tile = acacia_terrain::engine::terrain3d::new_terrain_tile_data(
        acacia_terrain::engine::terrain3d::TerrainTileDataFields {
            coord: UVec2::new(1, 2),
            heightmap: (0..pixels)
                .flat_map(|i| ((i as u16).wrapping_mul(257)).to_le_bytes())
                .collect(),
            heightmap_mips: Vec::new(),
            splatmaps: (0..splatmap_count)
                .map(|i| vec![((i + 1) as u8).wrapping_mul(0x33); pixels * 4])
                .collect(),
            hole_mask: mask,
            detail_density: (0..pixels).map(|i| i as u8).collect(),
            normal_map: Vec::new(),
        },
    );
    rebuild_derived_tile_data(&mut tile, HeightmapFormat::R16Unorm, (0.0, 1.0), 1.0).expect("derive fixture data");
    tile
}

// ---------------------------------------------------------------------------
// TerrainTileDataLoader (binary)
// ---------------------------------------------------------------------------

#[test]
fn binary_tile_round_trips_through_loader() {
    let tile = small_tile(33, 2);
    let bytes = encode_tile(&tile, HeightmapFormat::R16Unorm).expect("encode");
    let mut ctx = LoadContext::new(AssetId::new());
    let decoded = TerrainTileDataLoader.load(&bytes, &mut ctx).expect("load");
    assert_eq!(decoded, tile);
    assert!(ctx.dependencies.is_empty());
}

#[test]
fn binary_loader_extension_is_acaciadata() {
    assert_eq!(TerrainTileDataLoader.extensions(), &["acaciadata"]);
}

#[test]
fn smallest_spec_legal_tile_round_trips() {
    // 129 is the smallest practical heightmap
    // resolution. End-to-end consumer must be able to round-trip it.
    let tile = small_tile(129, 1);
    let bytes = encode_tile(&tile, HeightmapFormat::R16Unorm).expect("encode 129x129");
    let mut ctx = LoadContext::new(AssetId::new());
    let decoded = TerrainTileDataLoader.load(&bytes, &mut ctx).expect("load 129x129");
    assert_eq!(
        acacia_terrain::engine::terrain3d::terrain_tile_data_coord(&decoded),
        UVec2::new(1, 2)
    );
    assert_eq!(
        acacia_terrain::engine::terrain3d::terrain_tile_data_hole_mask(&decoded).resolution(),
        129
    );
}

// ---------------------------------------------------------------------------
// HoleMask through the public API
// ---------------------------------------------------------------------------

#[test]
fn hole_mask_end_to_end_set_get_clear_serde() {
    let mut mask = HoleMask::new(16);
    for (x, y) in [(0, 0), (15, 15), (7, 8)] {
        mask.set_hole(x, y, true).unwrap();
    }
    let json = serde_json::to_string(&mask).expect("serialize");
    let back: HoleMask = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(back, mask);
    for (x, y) in [(0, 0), (15, 15), (7, 8)] {
        assert_eq!(back.is_hole(x, y), Ok(true));
    }
    // A non-hole vertex stays clear after the round-trip.
    assert_eq!(back.is_hole(4, 4), Ok(false));
}

#[test]
fn hole_mask_serde_validates_through_public_api() {
    // RawHoleMask is the public mirror used as the wire form. A
    // length-mismatched raw payload must be rejected by the validating
    // TryFrom — proving consumers cannot bypass the check by routing
    // through RawHoleMask directly.
    let raw = RawHoleMask {
        resolution: 8,
        bits: vec![0u32], // expected 2 words
    };
    let result = HoleMask::try_from(raw);
    assert!(result.is_err());
}

// ---------------------------------------------------------------------------
// Public constants and re-export integrity
// ---------------------------------------------------------------------------

#[test]
fn max_resolution_is_stable_at_8192() {
    // A bump here is a public-API change — flagging it via the test
    // forces a deliberate review.
    assert_eq!(MAX_RESOLUTION, 8192);
}
