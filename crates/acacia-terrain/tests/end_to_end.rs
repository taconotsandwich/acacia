//! End-to-end integration tests driving the `acacia-terrain` public API
//! the same way a downstream consumer crate would. Every test uses the
//! re-exports from `acacia_terrain::*` (and the public `tile_loader`
//! module) — no `crate::` paths, no internal module access. A
//! re-export that gets accidentally dropped will fail to compile here.
//!
//! Scope: the static / CPU-side public surface that has landed so far.
//! Once slice 3 introduces ECS systems, this file gains a parallel
//! `tests/streaming_integration.rs`.

use acacia_core::AssetId;
use acacia_loader::loader::{AssetLoader, LoadContext};
use acacia_terrain::tile_loader::{decode_tile, encode_tile, THGT_MAGIC};
use acacia_terrain::{
    HeightmapFormat, HoleMask, RawHoleMask, StoredPhysicsSection, StoredTerrainData,
    StoredTerrainHeader, StoredTerrainLayer, TerrainDataLoader, TerrainTileData,
    TerrainTileDataLoader, TileBlobError, MAX_RESOLUTION,
};
use glam::UVec2;

fn header_fixture() -> StoredTerrainHeader {
    StoredTerrainHeader {
        grid_size: [4, 4],
        tile_world_size: 256.0,
        height_range: [-50.0, 500.0],
        heightmap_resolution: 513,
        heightmap_format: HeightmapFormat::R16Unorm,
        splatmap_resolution: 513,
        collision_resolution: 0,
        tile_path_prefix: String::new(),
    }
}

fn layer_fixture(albedo: AssetId, normal: Option<AssetId>) -> StoredTerrainLayer {
    StoredTerrainLayer {
        name: "Grass".to_string(),
        albedo,
        normal,
        roughness: 0.8,
        roughness_map: None,
        tiling: [8.0, 8.0],
        height_scale: 0.3,
        height_map: None,
    }
}

fn small_tile(resolution: u32, splatmap_count: usize) -> TerrainTileData {
    let pixels = (resolution * resolution) as usize;
    let mut mask = HoleMask::new(resolution);
    mask.set_hole(0, 0, true).unwrap();
    mask.set_hole(resolution / 2, resolution / 3, true).unwrap();
    TerrainTileData {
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
    }
}

// ---------------------------------------------------------------------------
// TerrainDataLoader (TOML)
// ---------------------------------------------------------------------------

#[test]
fn toml_loader_round_trips_multi_layer_terrain() {
    let albedo_a = AssetId::new();
    let normal_a = AssetId::new();
    let albedo_b = AssetId::new();
    let rough_b = AssetId::new();
    let albedo_c = AssetId::new();

    let layers = vec![
        layer_fixture(albedo_a, Some(normal_a)),
        StoredTerrainLayer {
            name: "Rock".to_string(),
            albedo: albedo_b,
            normal: None,
            roughness: 0.9,
            roughness_map: Some(rough_b),
            tiling: [4.0, 4.0],
            height_scale: 0.9,
            height_map: None,
        },
        layer_fixture(albedo_c, None),
    ];
    let stored = StoredTerrainData {
        terrain: header_fixture(),
        layers,
        physics: StoredPhysicsSection::default(),
    };
    let bytes = toml::to_string(&stored).expect("serialize").into_bytes();
    let mut ctx = LoadContext::new(AssetId::new());
    let data = TerrainDataLoader.load(&bytes, &mut ctx).expect("load");

    assert_eq!(data.grid_size, UVec2::new(4, 4));
    assert_eq!(data.tile_world_size, 256.0);
    assert_eq!(data.heightmap_format, HeightmapFormat::R16Unorm);
    assert_eq!(data.layers.len(), 3);
    assert_eq!(data.layers[0].albedo.id(), albedo_a);
    assert_eq!(data.layers[0].normal.as_ref().unwrap().id(), normal_a);
    assert_eq!(data.layers[1].albedo.id(), albedo_b);
    assert!(data.layers[1].normal.is_none());
    assert_eq!(data.layers[1].roughness_map.as_ref().unwrap().id(), rough_b);
    assert_eq!(data.layers[2].albedo.id(), albedo_c);

    // 3 albedos + 1 normal + 1 roughness map = 5 distinct dependencies.
    assert_eq!(ctx.dependencies.len(), 5);
    for expected in [albedo_a, normal_a, albedo_b, rough_b, albedo_c] {
        assert!(
            ctx.dependencies.contains(&expected),
            "missing dependency {expected:?}",
        );
    }
}

#[test]
fn toml_loader_rejects_unknown_layer_field() {
    // Verify the deny_unknown_fields guard fires through the public API.
    let toml = format!(
        r#"
[terrain]
grid_size = [4, 4]
tile_world_size = 256.0
height_range = [-50.0, 500.0]
heightmap_resolution = 513
heightmap_format = "R16Unorm"
splatmap_resolution = 513

[[layers]]
name = "Grass"
albedo = "{}"
roughness = 0.5
albeo = "{}"
tiling = [8.0, 8.0]
height_scale = 0.3
"#,
        AssetId::new(),
        AssetId::new(),
    );
    let mut ctx = LoadContext::new(AssetId::new());
    let err = TerrainDataLoader
        .load(toml.as_bytes(), &mut ctx)
        .expect_err("typo must fail at deserialise");
    assert!(format!("{err:?}").contains("Deserialize"));
}

#[test]
fn toml_loader_extension_is_terrain() {
    assert_eq!(TerrainDataLoader.extensions(), &["terrain"]);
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
fn binary_tile_loader_surfaces_typed_error_on_bad_magic() {
    // The on-disk magic of the heightmap chunk is corrupted. The loader
    // must surface a typed error variant — confirming that consumers
    // can pattern-match on TileBlobError externally.
    let tile = small_tile(8, 1);
    let mut bytes = encode_tile(&tile, HeightmapFormat::R16Unorm).expect("encode");
    // Container header is TILE_MAGIC(8) + coord(8) + count(4) = 20 bytes.
    bytes[20..24].copy_from_slice(b"XXXX");
    let raw_err = decode_tile(&bytes).expect_err("bad THGT");
    match raw_err {
        TileBlobError::BadMagic { expected, .. } => assert_eq!(expected, &THGT_MAGIC[..]),
        other => panic!("expected BadMagic, got {other:?}"),
    }
}

#[test]
fn binary_loader_extension_is_terrain_tile() {
    assert_eq!(TerrainTileDataLoader.extensions(), &["terrain-tile"]);
}

#[test]
fn smallest_spec_legal_tile_round_trips() {
    // Spec section 3 gives 129 as the smallest practical heightmap
    // resolution. End-to-end consumer must be able to round-trip it.
    let tile = small_tile(129, 1);
    let bytes = encode_tile(&tile, HeightmapFormat::R16Unorm).expect("encode 129x129");
    let mut ctx = LoadContext::new(AssetId::new());
    let decoded = TerrainTileDataLoader
        .load(&bytes, &mut ctx)
        .expect("load 129x129");
    assert_eq!(decoded.coord, UVec2::new(1, 2));
    assert_eq!(decoded.hole_mask.resolution(), 129);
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

#[test]
fn tile_loader_load_converts_tile_blob_error_to_asset_error() {
    // `TerrainTileDataLoader.load()` returns AssetError, not
    // TileBlobError. Verify the `From<TileBlobError> for AssetError`
    // conversion fires when downstream consumers go through the loader
    // trait (not the raw decode_tile function).
    use acacia_loader::error::AssetError;
    let mut ctx = LoadContext::new(AssetId::new());
    let err = TerrainTileDataLoader
        .load(&[0u8; 4], &mut ctx)
        .expect_err("decode of 4 bytes must fail");
    // Confirm it's the AssetError type and surfaces an underlying
    // deserialise message — proves the From impl ran.
    match err {
        AssetError::Deserialize(msg) => {
            assert!(
                msg.contains("EOF") || msg.contains("magic"),
                "expected EOF or magic message, got {msg}",
            );
        }
        other => panic!("expected AssetError::Deserialize, got {other:?}"),
    }
}
