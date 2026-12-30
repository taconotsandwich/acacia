//! Integration tests for [`TerrainDataLoader`] decoding baked `AVAL`
//! payloads of type `acacia.terrain.terraindata`.

use std::collections::BTreeMap;

use acacia_core::{AssetId, HeightmapFormat};
use acacia_ecs::CollisionFilter;
use acacia_loader::Handle;
use acacia_loader::error::AssetError;
use acacia_loader::loader::{AssetLoader, LoadContext};
use acacia_terrain::engine::terrain3d as te;
use acacia_terrain::{
    StoredPhysicsSection, StoredTerrainData, StoredTerrainHeader, StoredTerrainLayer, StoredTerrainTile, Terrain3D,
    TerrainData, TerrainDataLoader,
};
use glam::UVec2;

fn encode_stored(stored: &StoredTerrainData) -> Vec<u8> {
    let value = acacia_binary::to_value(stored).expect("serialize StoredTerrainData to Value");
    acacia_binary::binary_value::encode(&value).expect("encode StoredTerrainData AVAL")
}

fn valid_stored(
    albedo_grass: AssetId,
    normal_grass: AssetId,
    albedo_rock: AssetId,
    tiles: Vec<StoredTerrainTile>,
) -> StoredTerrainData {
    StoredTerrainData {
        type_name: Some("acacia.terrain.terraindata".to_string()),
        terrain: StoredTerrainHeader {
            grid_size: [2, 2],
            tile_world_size: 128.0,
            height_range: [0.0, 100.0],
            heightmap_resolution: 65,
            heightmap_format: HeightmapFormat::R16Unorm,
            splatmap_resolution: 65,
            collision_resolution: 33,
        },
        layers: vec![
            StoredTerrainLayer {
                name: "grass".to_string(),
                albedo: albedo_grass,
                normal: Some(normal_grass),
                roughness: 0.7,
                roughness_map: None,
                tiling: [4.0, 4.0],
                height_scale: 0.5,
                height_map: None,
            },
            StoredTerrainLayer {
                name: "rock".to_string(),
                albedo: albedo_rock,
                normal: None,
                roughness: 0.9,
                roughness_map: None,
                tiling: [2.0, 2.0],
                height_scale: 0.8,
                height_map: None,
            },
        ],
        physics: StoredPhysicsSection {
            friction: 0.6,
            restitution: 0.1,
            collision_filter: CollisionFilter {
                membership: u32::MAX,
                mask: u32::MAX,
            },
        },
        tiles,
    }
}

#[test]
fn terrain_data_loader_round_trips_and_records_only_layer_dependencies() {
    let albedo_grass = AssetId::new();
    let normal_grass = AssetId::new();
    let albedo_rock = AssetId::new();
    let tile_00 = AssetId::new();
    let tile_10 = AssetId::new();
    let stored = valid_stored(
        albedo_grass,
        normal_grass,
        albedo_rock,
        vec![
            StoredTerrainTile {
                coord: [0, 0],
                tile: tile_00,
            },
            StoredTerrainTile {
                coord: [1, 0],
                tile: tile_10,
            },
        ],
    );
    let bytes = encode_stored(&stored);

    let mut ctx = LoadContext::new(AssetId::new());
    let data = TerrainDataLoader
        .load(&bytes, &mut ctx)
        .expect("load valid TerrainData AVAL");

    assert_eq!(te::terrain_data_grid_size(&data), UVec2::new(2, 2));
    assert_eq!(te::terrain_data_tile_world_size(&data), 128.0);
    assert_eq!(te::terrain_data_height_range(&data), (0.0, 100.0));
    assert_eq!(te::terrain_data_heightmap_resolution(&data), 65);
    assert_eq!(te::terrain_data_heightmap_format(&data), HeightmapFormat::R16Unorm);
    assert_eq!(te::terrain_data_splatmap_resolution(&data), 65);
    assert!((te::terrain_data_friction(&data) - 0.6).abs() < 1e-6);
    assert!((te::terrain_data_restitution(&data) - 0.1).abs() < 1e-6);

    assert_eq!(
        te::terrain_data_tiles(&data),
        &BTreeMap::from([([0, 0], tile_00), ([1, 0], tile_10)])
    );
    assert_eq!(te::terrain_data_tile_id(&data, UVec2::new(1, 0)), Some(tile_10));
    assert_eq!(te::terrain_data_tile_id(&data, UVec2::new(1, 1)), None);

    let layers = te::terrain_data_layers(&data);
    assert_eq!(layers.len(), 2);
    assert_eq!(layers[0].name, "grass");
    assert_eq!(layers[0].albedo.id(), albedo_grass);
    assert_eq!(layers[0].normal.as_ref().map(Handle::id), Some(normal_grass));
    assert!(layers[0].roughness_map.is_none());
    assert!(layers[0].height_map.is_none());
    assert_eq!(layers[1].name, "rock");
    assert_eq!(layers[1].albedo.id(), albedo_rock);
    assert!(layers[1].normal.is_none());

    let deps = &ctx.dependencies;
    assert_eq!(deps, &[albedo_grass, normal_grass, albedo_rock]);
    assert!(
        !deps.contains(&tile_00) && !deps.contains(&tile_10),
        "loading TerrainData must never pull tiles into load dependencies"
    );
}

#[test]
fn terrain_data_loader_reads_collision_filter() {
    let mut stored = valid_stored(AssetId::new(), AssetId::new(), AssetId::new(), Vec::new());
    stored.physics.collision_filter = CollisionFilter {
        membership: 2,
        mask: 12,
    };
    let bytes = encode_stored(&stored);

    let mut ctx = LoadContext::new(AssetId::new());
    let data = TerrainDataLoader.load(&bytes, &mut ctx).expect("load filtered terrain");
    let handle = Handle::<TerrainData>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, data);
    let terrain = Terrain3D::default().with_terrain_data(handle);
    assert_eq!(
        terrain.collision_filter(),
        Some(CollisionFilter {
            membership: 2,
            mask: 12,
        })
    );
    assert_eq!(terrain.grid_size(), UVec2::new(2, 2));
    assert_eq!(terrain.tile_world_size(), 128.0);
}

#[test]
fn terrain_data_loader_accepts_sparse_terrain_with_no_tiles() {
    let stored = valid_stored(AssetId::new(), AssetId::new(), AssetId::new(), Vec::new());
    let bytes = encode_stored(&stored);
    let mut ctx = LoadContext::new(AssetId::new());
    let data = TerrainDataLoader
        .load(&bytes, &mut ctx)
        .expect("empty tile list is valid for sparse or scripted terrains");
    assert!(te::terrain_data_tiles(&data).is_empty());
}

#[test]
fn terrain_data_loader_rejects_invalid_header_and_resolution() {
    let mut zero_tile = valid_stored(AssetId::new(), AssetId::new(), AssetId::new(), Vec::new());
    zero_tile.terrain.tile_world_size = 0.0;
    let err = TerrainDataLoader::decode_stored(&encode_stored(&zero_tile)).expect_err("zero tile size must fail");
    assert!(matches!(err, AssetError::Deserialize(_)), "got {err:?}");

    for resolution in [64, 66] {
        let mut off = valid_stored(AssetId::new(), AssetId::new(), AssetId::new(), Vec::new());
        off.terrain.heightmap_resolution = resolution;
        let err = TerrainDataLoader::decode_stored(&encode_stored(&off)).expect_err("tiles could not share edges");
        let AssetError::Deserialize(message) = err else {
            panic!("expected deserialize error, got {err:?}");
        };
        assert!(message.contains("power of two plus one"), "unexpected error: {message}");
    }
}

#[test]
fn terrain_data_loader_rejects_nil_out_of_bounds_and_duplicate_tiles() {
    let mut nil_tile = valid_stored(
        AssetId::new(),
        AssetId::new(),
        AssetId::new(),
        vec![StoredTerrainTile {
            coord: [0, 0],
            tile: AssetId::NIL,
        }],
    );
    let err = TerrainDataLoader::decode_stored(&encode_stored(&nil_tile)).expect_err("nil tile id must fail");
    assert!(
        matches!(err, AssetError::Deserialize(ref m) if m.contains("nil")),
        "got {err:?}"
    );

    nil_tile.tiles = vec![StoredTerrainTile {
        coord: [2, 0],
        tile: AssetId::new(),
    }];
    let err = TerrainDataLoader::decode_stored(&encode_stored(&nil_tile)).expect_err("out-of-bounds coord must fail");
    assert!(
        matches!(err, AssetError::Deserialize(ref m) if m.contains("outside")),
        "got {err:?}"
    );

    nil_tile.tiles = vec![
        StoredTerrainTile {
            coord: [1, 1],
            tile: AssetId::new(),
        },
        StoredTerrainTile {
            coord: [1, 1],
            tile: AssetId::new(),
        },
    ];
    let err = TerrainDataLoader::decode_stored(&encode_stored(&nil_tile)).expect_err("duplicate coord must fail");
    assert!(
        matches!(err, AssetError::Deserialize(ref m) if m.contains("duplicate")),
        "got {err:?}"
    );
}

#[test]
fn terrain_data_loader_rejects_missing_physics_section() {
    let value: acacia_binary::Value = toml::from_str(
        r#"
type = "acacia.terrain.terraindata"
layers = []
tiles = []

[terrain]
grid_size = [1, 1]
tile_world_size = 64.0
height_range = [0.0, 10.0]
heightmap_resolution = 17
heightmap_format = "r16_unorm"
splatmap_resolution = 17
collision_resolution = 0
"#,
    )
    .expect("parse TOML without physics");
    let bytes = acacia_binary::binary_value::encode(&value).expect("encode AVAL");
    let err = TerrainDataLoader::decode_stored(&bytes).expect_err("missing physics section must fail");
    let AssetError::Deserialize(message) = err else {
        panic!("expected deserialize error, got {err:?}");
    };
    assert!(message.contains("physics"), "unexpected error: {message}");
}
