use super::*;
use acacia_core::{AssetId, Rect, Vector2};
use std::collections::HashMap;

use crate::tileset::StoredTileDef2D;

fn serialise(stored: &StoredTileset2D) -> Vec<u8> {
    let value = acacia_binary::to_value(stored).expect("serialize");
    acacia_binary::binary_value::encode(&value).unwrap()
}

#[test]
fn loader_resolves_atlas_handle_and_records_dependency() {
    let atlas_id = AssetId::new();
    let stored = StoredTileset2D {
        atlas: atlas_id,
        normal_atlas: None,
        tile_size: [16, 16],
        tiles: vec![StoredTileDef2D {
            sprite_rect: Rect::from_min_max(Vector2::ZERO, Vector2::splat(16.0)),
            anchor: None,
            collision: None,
            navigation: None,
            occluder: None,
            properties: HashMap::new(),
            animation: Vec::new(),
            auto_tile: None,
            scene: None,
            draw: true,
        }],
        auto_tile_sets: Vec::new(),
    };
    let bytes = serialise(&stored);

    let mut ctx = LoadContext::new(AssetId::new());
    let ts = Tileset2DLoader.load(&bytes, &mut ctx).expect("load tileset");
    assert_eq!(ts.atlas.id(), atlas_id);
    assert_eq!(ctx.dependencies, vec![atlas_id]);
    assert_eq!(ts.tile_size, UVec2::new(16, 16));
    assert_eq!(ts.tiles.len(), 1);
    assert!(ts.tiles[0].collision.is_none());
}

#[test]
fn loader_translates_stored_collisions_to_runtime_variants() {
    let stored = StoredTileset2D {
        atlas: AssetId::new(),
        normal_atlas: None,
        tile_size: [8, 8],
        tiles: vec![
            StoredTileDef2D {
                sprite_rect: Rect::from_min_max(Vector2::ZERO, Vector2::splat(8.0)),
                anchor: None,
                collision: Some(StoredTileCollision2D::Full),
                navigation: None,
                occluder: None,
                properties: HashMap::new(),
                animation: Vec::new(),
                auto_tile: None,
                scene: None,
                draw: true,
            },
            StoredTileDef2D {
                sprite_rect: Rect::from_min_max(Vector2::new(8.0, 0.0), Vector2::new(16.0, 8.0)),
                anchor: None,
                collision: Some(StoredTileCollision2D::Shape {
                    points: vec![[0.0, 0.0], [8.0, 0.0], [4.0, 8.0]],
                }),
                navigation: None,
                occluder: None,
                properties: HashMap::new(),
                animation: Vec::new(),
                auto_tile: None,
                scene: None,
                draw: true,
            },
        ],
        auto_tile_sets: Vec::new(),
    };
    let bytes = serialise(&stored);

    let mut ctx = LoadContext::new(AssetId::new());
    let ts = Tileset2DLoader.load(&bytes, &mut ctx).expect("load tileset");
    assert!(matches!(ts.tiles[0].collision, Some(TileCollision2D::Full)));
    match &ts.tiles[1].collision {
        Some(TileCollision2D::Shape(points)) => {
            assert_eq!(points.len(), 3);
            assert_eq!(points[2], Vec2::new(4.0, 8.0));
        }
        other => panic!("expected Shape, got {other:?}"),
    }
}

#[test]
fn loader_carries_per_tile_properties_into_runtime() {
    let stored = StoredTileset2D {
        atlas: AssetId::new(),
        normal_atlas: None,
        tile_size: [16, 16],
        tiles: vec![StoredTileDef2D {
            sprite_rect: Rect::from_min_max(Vector2::ZERO, Vector2::splat(16.0)),
            anchor: None,
            collision: None,
            navigation: None,
            occluder: None,
            properties: {
                let mut m = HashMap::new();
                m.insert("walkable".into(), acacia_binary::Value::Boolean(true));
                m
            },
            animation: Vec::new(),
            auto_tile: None,
            scene: None,
            draw: true,
        }],
        auto_tile_sets: Vec::new(),
    };
    let bytes = serialise(&stored);

    let mut ctx = LoadContext::new(AssetId::new());
    let ts = Tileset2DLoader.load(&bytes, &mut ctx).expect("load tileset");
    assert_eq!(
        ts.tiles[0].properties.get("walkable"),
        Some(&acacia_binary::Value::Boolean(true))
    );
}

#[test]
fn loader_translates_binary_navigation_data_without_requiring_the_navigation_feature() {
    use crate::tileset::{StoredTileNavigation2D, TileNavigation2D, TileNavigationShape2D};
    let definitions = [
        Some(StoredTileNavigation2D::Full { area: 3 }),
        Some(StoredTileNavigation2D::Polygons {
            polygons: vec![vec![[0.0, 0.0], [16.0, 0.0], [0.0, 16.0]]],
            area: 5,
        }),
        None,
    ]
    .into_iter()
    .map(|navigation| StoredTileDef2D {
        sprite_rect: Rect::from_min_max(Vector2::ZERO, Vector2::splat(16.0)),
        anchor: None,
        collision: None,
        navigation,
        occluder: None,
        properties: HashMap::new(),
        animation: Vec::new(),
        auto_tile: None,
        scene: None,
        draw: true,
    })
    .collect();
    let bytes = serialise(&StoredTileset2D {
        atlas: AssetId::new(),
        normal_atlas: None,
        tile_size: [16, 16],
        tiles: definitions,
        auto_tile_sets: Vec::new(),
    });
    let tileset = Tileset2DLoader
        .load(&bytes, &mut LoadContext::new(AssetId::new()))
        .unwrap();
    assert_eq!(
        tileset.tiles[0].navigation,
        Some(TileNavigation2D {
            area: 3,
            shape: TileNavigationShape2D::Full
        })
    );
    assert_eq!(
        tileset.tiles[1].navigation,
        Some(TileNavigation2D {
            area: 5,
            shape: TileNavigationShape2D::Polygons(vec![vec![Vec2::ZERO, Vec2::new(16.0, 0.0), Vec2::new(0.0, 16.0)]])
        })
    );
    assert!(tileset.tiles[2].navigation.is_none());
}

#[test]
fn loader_rejects_malformed_binary_bytes() {
    let mut ctx = LoadContext::new(AssetId::new());
    let err = Tileset2DLoader
        .load(&[0xff, 0xfe, 0xfd], &mut ctx)
        .expect_err("malformed binary bytes should fail");
    assert!(matches!(err, AssetError::Deserialize(_)));
}

#[test]
fn loader_rejects_non_binary_text_bytes() {
    let mut ctx = LoadContext::new(AssetId::new());
    let err = Tileset2DLoader
        .load(b"this is not = valid = toml", &mut ctx)
        .expect_err("non-binary text bytes should fail");
    assert!(matches!(err, AssetError::Deserialize(_)));
}

#[test]
fn loader_rejects_binary_payload_missing_required_fields() {
    let value = toml::from_str::<acacia_binary::Value>("tiles = []\n").expect("structurally valid value tree");
    let bytes = acacia_binary::binary_value::encode(&value).unwrap();
    let mut ctx = LoadContext::new(AssetId::new());
    let err = Tileset2DLoader
        .load(&bytes, &mut ctx)
        .expect_err("missing required fields must fail");
    assert!(matches!(err, AssetError::Deserialize(_)));
}

#[test]
fn loader_rejects_non_positive_or_non_finite_animation_frame_durations() {
    use crate::tileset::TileAnimationFrame;

    let make_bytes = |duration_secs: f64| {
        let mut value = acacia_binary::to_value(&StoredTileset2D {
            atlas: AssetId::new(),
            normal_atlas: None,
            tile_size: [16, 16],
            tiles: vec![StoredTileDef2D {
                sprite_rect: Rect::from_min_max(Vector2::ZERO, Vector2::splat(16.0)),
                anchor: None,
                collision: None,
                navigation: None,
                occluder: None,
                properties: HashMap::new(),
                animation: vec![TileAnimationFrame {
                    tile_id: 0,
                    duration_secs: 1.0,
                }],
                auto_tile: None,
                scene: None,
                draw: true,
            }],
            auto_tile_sets: Vec::new(),
        })
        .expect("serialize");
        let acacia_binary::Value::Table(root) = &mut value else {
            panic!("expected root table");
        };
        let acacia_binary::Value::Array(tiles) = root.get_mut("tiles").expect("tiles") else {
            panic!("expected tiles array");
        };
        let acacia_binary::Value::Table(tile) = &mut tiles[0] else {
            panic!("expected tile table");
        };
        let acacia_binary::Value::Array(animation) = tile.get_mut("animation").expect("animation") else {
            panic!("expected animation array");
        };
        let acacia_binary::Value::Table(frame) = &mut animation[0] else {
            panic!("expected frame table");
        };
        frame.insert("duration_secs".into(), acacia_binary::Value::Float(duration_secs));
        acacia_binary::binary_value::encode(&value).unwrap()
    };

    let mut ctx = LoadContext::new(AssetId::new());
    Tileset2DLoader
        .load(&make_bytes(0.25), &mut ctx)
        .expect("positive finite duration should load");

    for bad_duration in [0.0, -0.5, 1e40] {
        let err = Tileset2DLoader
            .load(&make_bytes(bad_duration), &mut ctx)
            .expect_err("invalid animation duration must fail");
        assert!(matches!(err, AssetError::Deserialize(_)), "duration={bad_duration}");
    }
}

#[test]
fn loader_resolves_companion_normal_atlas_and_skips_nil() {
    let atlas_id = AssetId::new();
    let normal_id = AssetId::new();
    let stored = StoredTileset2D {
        atlas: atlas_id,
        normal_atlas: Some(normal_id),
        tile_size: [16, 16],
        tiles: Vec::new(),
        auto_tile_sets: Vec::new(),
    };
    let mut ctx = LoadContext::new(AssetId::new());
    let ts = Tileset2DLoader
        .load(&serialise(&stored), &mut ctx)
        .expect("load tileset with normal atlas");
    assert_eq!(ctx.dependencies, vec![atlas_id, normal_id]);
    assert_eq!(
        crate::engine::tilemap2d::tileset_2d_normal_atlas_id(&ts),
        Some(normal_id)
    );
    #[cfg(feature = "render")]
    assert_eq!(
        crate::engine::tilemap2d::tileset_2d_normal_atlas(&ts).map(Handle::id),
        Some(normal_id)
    );

    let nil_stored = StoredTileset2D {
        atlas: atlas_id,
        normal_atlas: Some(AssetId::NIL),
        tile_size: [16, 16],
        tiles: Vec::new(),
        auto_tile_sets: Vec::new(),
    };
    let mut nil_ctx = LoadContext::new(AssetId::new());
    let nil_ts = Tileset2DLoader
        .load(&serialise(&nil_stored), &mut nil_ctx)
        .expect("load tileset with nil normal atlas");
    assert_eq!(nil_ctx.dependencies, vec![atlas_id]);
    assert_eq!(crate::engine::tilemap2d::tileset_2d_normal_atlas_id(&nil_ts), None);
}

#[test]
fn loader_translates_binary_occluder_data_without_requiring_the_lighting_feature() {
    let definitions = [
        Some(StoredTileOccluder2D::SameAsCollision {}),
        Some(StoredTileOccluder2D::Polygons {
            polygons: vec![vec![[0.0, 0.0], [16.0, 0.0], [0.0, 16.0]]],
        }),
        None,
    ]
    .into_iter()
    .map(|occluder| StoredTileDef2D {
        sprite_rect: Rect::from_min_max(Vector2::ZERO, Vector2::splat(16.0)),
        anchor: None,
        collision: None,
        navigation: None,
        occluder,
        properties: HashMap::new(),
        animation: Vec::new(),
        auto_tile: None,
        scene: None,
        draw: true,
    })
    .collect();
    let bytes = serialise(&StoredTileset2D {
        atlas: AssetId::new(),
        normal_atlas: None,
        tile_size: [16, 16],
        tiles: definitions,
        auto_tile_sets: Vec::new(),
    });
    let tileset = Tileset2DLoader
        .load(&bytes, &mut LoadContext::new(AssetId::new()))
        .unwrap();
    assert_eq!(tileset.tiles[0].occluder, Some(TileOccluder2D::SameAsCollision));
    assert_eq!(
        tileset.tiles[1].occluder,
        Some(TileOccluder2D::Polygons(vec![vec![
            Vec2::ZERO,
            Vec2::new(16.0, 0.0),
            Vec2::new(0.0, 16.0),
        ]]))
    );
    assert!(tileset.tiles[2].occluder.is_none());
}

#[test]
fn loader_rejects_empty_degenerate_or_non_finite_occluder_polygons() {
    let make_bytes = |polygons: Vec<Vec<[f32; 2]>>| {
        serialise(&StoredTileset2D {
            atlas: AssetId::new(),
            normal_atlas: None,
            tile_size: [16, 16],
            tiles: vec![StoredTileDef2D {
                sprite_rect: Rect::from_min_max(Vector2::ZERO, Vector2::splat(16.0)),
                anchor: None,
                collision: None,
                navigation: None,
                occluder: Some(StoredTileOccluder2D::Polygons { polygons }),
                properties: HashMap::new(),
                animation: Vec::new(),
                auto_tile: None,
                scene: None,
                draw: true,
            }],
            auto_tile_sets: Vec::new(),
        })
    };

    for (label, polygons) in [
        ("empty polygon list", Vec::new()),
        ("empty polygon", vec![Vec::new()]),
        ("two-vertex polygon", vec![vec![[0.0, 0.0], [16.0, 0.0]]]),
    ] {
        let mut ctx = LoadContext::new(AssetId::new());
        let err = Tileset2DLoader
            .load(&make_bytes(polygons), &mut ctx)
            .expect_err(&format!("{label} must fail loading"));
        assert!(matches!(err, AssetError::Deserialize(_)), "{label}: {err:?}");
    }

    // `acacia_binary::Value::Float` stores `f64`, so a finite `f64` beyond
    // `f32::MAX` encodes cleanly and overflows to `f32` infinity on decode.
    for (label, coord) in [
        ("overflow +inf x", [1e40_f64, 0.0]),
        ("overflow -inf y", [0.0, -1e40_f64]),
    ] {
        let mut value = acacia_binary::to_value(&StoredTileset2D {
            atlas: AssetId::new(),
            normal_atlas: None,
            tile_size: [16, 16],
            tiles: vec![StoredTileDef2D {
                sprite_rect: Rect::from_min_max(Vector2::ZERO, Vector2::splat(16.0)),
                anchor: None,
                collision: None,
                navigation: None,
                occluder: Some(StoredTileOccluder2D::Polygons {
                    polygons: vec![vec![[0.0, 0.0], [16.0, 0.0], [0.0, 16.0]]],
                }),
                properties: HashMap::new(),
                animation: Vec::new(),
                auto_tile: None,
                scene: None,
                draw: true,
            }],
            auto_tile_sets: Vec::new(),
        })
        .expect("serialize");
        let acacia_binary::Value::Table(root) = &mut value else {
            panic!("expected root table");
        };
        let acacia_binary::Value::Array(tiles) = root.get_mut("tiles").expect("tiles") else {
            panic!("expected tiles array");
        };
        let acacia_binary::Value::Table(tile) = &mut tiles[0] else {
            panic!("expected tile table");
        };
        let acacia_binary::Value::Table(occluder) = tile.get_mut("occluder").expect("occluder") else {
            panic!("expected occluder table");
        };
        let acacia_binary::Value::Array(polygons) = occluder.get_mut("polygons").expect("polygons") else {
            panic!("expected polygons array");
        };
        let acacia_binary::Value::Array(poly) = &mut polygons[0] else {
            panic!("expected polygon array");
        };
        poly[1] = acacia_binary::Value::Array(vec![
            acacia_binary::Value::Float(coord[0]),
            acacia_binary::Value::Float(coord[1]),
        ]);
        let bytes = acacia_binary::binary_value::encode(&value).unwrap();
        let mut ctx = LoadContext::new(AssetId::new());
        let err = Tileset2DLoader
            .load(&bytes, &mut ctx)
            .expect_err(&format!("{label} must fail loading"));
        assert!(matches!(err, AssetError::Deserialize(_)), "{label}: {err:?}");
    }
}

#[test]
fn loader_loads_valid_auto_tiles_and_rejects_invalid_ones_with_asset_deserialize_error() {
    use acacia_tilemap_core::{
        AutoTileMode, AutoTileTransforms, StoredAutoTile, StoredAutoTileSet, StoredAutoTileTerrain,
    };

    let valid_set = StoredAutoTileSet {
        name: "Walls".into(),
        mode: AutoTileMode::Sides,
        terrains: vec![StoredAutoTileTerrain {
            name: "Stone".into(),
            color: [0.5, 0.5, 0.5, 1.0],
        }],
        transforms: AutoTileTransforms::default(),
    };
    let stored = StoredTileset2D {
        atlas: AssetId::new(),
        normal_atlas: None,
        tile_size: [16, 16],
        tiles: vec![StoredTileDef2D {
            sprite_rect: Rect::from_min_max(Vector2::ZERO, Vector2::splat(16.0)),
            anchor: None,
            collision: None,
            navigation: None,
            occluder: None,
            properties: HashMap::new(),
            animation: Vec::new(),
            auto_tile: Some(StoredAutoTile {
                set: 0,
                terrain: Some(0),
                peering: vec![0, -1, 0, -1, -1, -1, -1, -1],
                above: None,
                below: None,
                weight: 1.5,
            }),
            scene: None,
            draw: true,
        }],
        auto_tile_sets: vec![valid_set.clone()],
    };
    let ts = Tileset2DLoader
        .load(&serialise(&stored), &mut LoadContext::new(AssetId::new()))
        .expect("valid auto-tile tileset should load");
    assert_eq!(crate::engine::tilemap2d::tileset_2d_auto_tile_sets(&ts).len(), 1);
    let tile_auto = ts.tiles[0].auto_tile.expect("tile 0 auto_tile");
    assert_eq!(tile_auto.set, 0);
    assert_eq!(tile_auto.terrain, Some(0));
    assert_eq!(tile_auto.peering[0], Some(0));
    assert_eq!(tile_auto.peering[1], None);
    assert_eq!(tile_auto.weight, 1.5);

    let mut vertical_2d = stored.clone();
    vertical_2d.tiles[0].auto_tile.as_mut().unwrap().above = Some(0);
    let err = Tileset2DLoader
        .load(&serialise(&vertical_2d), &mut LoadContext::new(AssetId::new()))
        .expect_err("2D tileset must reject above/below peering");
    assert!(matches!(err, AssetError::Deserialize(_)));

    let mut unused_corner = stored.clone();
    unused_corner.tiles[0].auto_tile.as_mut().unwrap().peering[4] = 0;
    let err = Tileset2DLoader
        .load(&serialise(&unused_corner), &mut LoadContext::new(AssetId::new()))
        .expect_err("Sides mode must reject non-empty corner slot");
    assert!(matches!(err, AssetError::Deserialize(_)));

    let mut bad_terrain = stored;
    bad_terrain.tiles[0].auto_tile.as_mut().unwrap().terrain = Some(1);
    let err = Tileset2DLoader
        .load(&serialise(&bad_terrain), &mut LoadContext::new(AssetId::new()))
        .expect_err("out-of-range terrain must fail");
    assert!(matches!(err, AssetError::Deserialize(_)));
}

fn scene_stored_tile(scene: Option<AssetId>, draw: bool) -> StoredTileDef2D {
    StoredTileDef2D {
        sprite_rect: Rect::from_min_max(Vector2::ZERO, Vector2::splat(16.0)),
        anchor: None,
        collision: None,
        navigation: None,
        occluder: None,
        properties: HashMap::new(),
        animation: Vec::new(),
        auto_tile: None,
        scene,
        draw,
    }
}

#[test]
fn loader_carries_scene_and_draw_and_waits_for_the_scene() {
    let atlas = AssetId::new();
    let scene = AssetId::new();
    let stored = StoredTileset2D {
        atlas,
        normal_atlas: None,
        tile_size: [16, 16],
        tiles: vec![
            scene_stored_tile(Some(scene), false),
            scene_stored_tile(None, true),
            scene_stored_tile(Some(AssetId::NIL), true),
        ],
        auto_tile_sets: Vec::new(),
    };

    let mut ctx = LoadContext::new(AssetId::new());
    let tileset = Tileset2DLoader
        .load(&serialise(&stored), &mut ctx)
        .expect("load tileset");

    assert_eq!(tileset.tiles[0].scene.map(|scene| scene.id()), Some(scene));
    assert!(!tileset.tiles[0].draw);
    assert!(tileset.tiles[1].scene.is_none());
    assert!(tileset.tiles[1].draw);
    assert!(tileset.tiles[2].scene.is_none());
    assert_eq!(ctx.dependencies, vec![atlas, scene]);
}
