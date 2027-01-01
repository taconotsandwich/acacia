use super::*;
use acacia_core::Vector2;

#[test]
fn tile_collision_full_toml_round_trip() {
    let c = StoredTileCollision2D::Full;
    let toml_text = toml::to_string(&c).expect("serialize");
    let parsed: StoredTileCollision2D = toml::from_str(&toml_text).expect("deserialize");
    assert_eq!(parsed, c);
}

#[test]
fn tile_collision_shape_toml_round_trip() {
    let c = StoredTileCollision2D::Shape {
        points: vec![[0.0, 0.0], [16.0, 0.0], [16.0, 16.0], [0.0, 16.0]],
    };
    let toml_text = toml::to_string(&c).expect("serialize");
    let parsed: StoredTileCollision2D = toml::from_str(&toml_text).expect("deserialize");
    assert_eq!(parsed, c);
}

#[test]
fn navigation_roundtrips_full_polygons_and_area_ids() {
    for navigation in [
        StoredTileNavigation2D::Full { area: 0 },
        StoredTileNavigation2D::Full { area: 5 },
        StoredTileNavigation2D::Polygons {
            polygons: vec![vec![[0.0, 0.0], [16.0, 0.0], [0.0, 16.0]]],
            area: 3,
        },
    ] {
        let text = toml::to_string(&navigation).unwrap();
        assert_eq!(toml::from_str::<StoredTileNavigation2D>(&text).unwrap(), navigation);
    }
    assert_eq!(
        toml::from_str::<StoredTileNavigation2D>("kind = 'full'").unwrap(),
        StoredTileNavigation2D::Full { area: 0 }
    );
    let absent: StoredTileDef2D =
        toml::from_str("sprite_rect = { x = 0.0, y = 0.0, width = 16.0, height = 16.0 }\nproperties = {}\n").unwrap();
    assert!(absent.navigation.is_none());
    assert!(!toml::to_string(&absent).unwrap().contains("navigation"));
    assert!(toml::from_str::<StoredTileNavigation2D>("kind = 'full'\nunexpected = true").is_err());
}

#[test]
fn occluder_roundtrips_same_as_collision_and_polygons() {
    for occluder in [
        StoredTileOccluder2D::SameAsCollision {},
        StoredTileOccluder2D::Polygons {
            polygons: vec![vec![[0.0, 0.0], [16.0, 0.0], [0.0, 16.0]]],
        },
    ] {
        let text = toml::to_string(&occluder).unwrap();
        assert_eq!(toml::from_str::<StoredTileOccluder2D>(&text).unwrap(), occluder);
    }
    let absent: StoredTileDef2D =
        toml::from_str("sprite_rect = { x = 0.0, y = 0.0, width = 16.0, height = 16.0 }\nproperties = {}\n").unwrap();
    assert!(absent.occluder.is_none());
    assert!(!toml::to_string(&absent).unwrap().contains("occluder"));
    assert!(toml::from_str::<StoredTileOccluder2D>("kind = 'same_as_collision'\nunexpected = true").is_err());
}

#[test]
fn tile_def_requires_properties_and_rejects_unknown_fields() {
    let missing_properties = toml::from_str::<StoredTileDef2D>(
        r#"
sprite_rect = { x = 0.0, y = 0.0, width = 16.0, height = 16.0 }
"#,
    );
    assert!(missing_properties.is_err());

    let unknown = toml::from_str::<StoredTileDef2D>(
        r#"
sprite_rect = { x = 0.0, y = 0.0, width = 16.0, height = 16.0 }
properties = {}
unexpected = true
"#,
    );
    assert!(unknown.is_err());
}

#[test]
fn stored_tileset_toml_round_trip_with_mixed_collision_kinds() {
    let stored = StoredTileset2D {
        atlas: AssetId::new(),
        normal_atlas: None,
        tile_size: [16, 16],
        tiles: vec![
            StoredTileDef2D {
                sprite_rect: Rect::from_min_max(Vector2::ZERO, Vector2::splat(16.0)),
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
                sprite_rect: Rect::from_min_max(Vector2::new(16.0, 0.0), Vector2::new(32.0, 16.0)),
                anchor: Some([96.0, 235.0]),
                collision: Some(StoredTileCollision2D::Shape {
                    points: vec![[0.0, 0.0], [16.0, 0.0], [8.0, 16.0]],
                }),
                navigation: None,
                occluder: None,
                properties: {
                    let mut m = HashMap::new();
                    m.insert("walkable".into(), acacia_binary::Value::Boolean(false));
                    m.insert("damage".into(), acacia_binary::Value::Integer(5));
                    m
                },
                animation: Vec::new(),
                auto_tile: None,
                scene: None,
                draw: true,
            },
            StoredTileDef2D {
                sprite_rect: Rect::from_min_max(Vector2::new(32.0, 0.0), Vector2::new(48.0, 16.0)),
                anchor: None,
                collision: None,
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
    let text = toml::to_string(&stored).expect("serialize");
    let parsed: StoredTileset2D = toml::from_str(&text).expect("deserialize");
    assert_eq!(parsed.atlas, stored.atlas);
    assert_eq!(parsed.tile_size, [16, 16]);
    assert_eq!(parsed.tiles.len(), 3);
    assert!(matches!(parsed.tiles[0].collision, Some(StoredTileCollision2D::Full)));
    match &parsed.tiles[1].collision {
        Some(StoredTileCollision2D::Shape { points }) => {
            assert_eq!(points.len(), 3);
            assert_eq!(points[2], [8.0, 16.0]);
        }
        other => panic!("expected Shape, got {other:?}"),
    }
    assert!(parsed.tiles[2].collision.is_none());
    assert_eq!(
        parsed.tiles[1].properties.get("damage"),
        Some(&acacia_binary::Value::Integer(5))
    );
    assert_eq!(parsed.tiles[0].anchor, None);
    assert_eq!(parsed.tiles[1].anchor, Some([96.0, 235.0]));
    assert!(
        !toml::to_string(&parsed.tiles[0]).unwrap().contains("anchor"),
        "centred tiles must omit the anchor key"
    );
}

#[test]
fn tileset_tile_lookup_returns_definition_or_none() {
    let ts = crate::engine::tilemap2d::new_tileset_2d(
        Handle::<TextureAtlas>::new(AssetId::new()),
        UVec2::new(16, 16),
        vec![
            TileDef2D::from_rect(Rect::from_min_max(Vector2::ZERO, Vector2::splat(16.0))),
            TileDef2D::from_rect(Rect::from_min_max(Vector2::new(16.0, 0.0), Vector2::new(32.0, 16.0))),
        ],
    );
    assert!(ts.tile_by_id(0).is_some());
    assert_eq!(ts.tile_by_id(1).unwrap().sprite_rect.min(), Vector2::new(16.0, 0.0));
    assert!(ts.tile_by_id(2).is_none());
}

#[test]
fn stored_tileset_normal_atlas_is_optional_and_round_trips() {
    let atlas = AssetId::new();
    let without = StoredTileset2D {
        atlas,
        normal_atlas: None,
        tile_size: [16, 16],
        tiles: Vec::new(),
        auto_tile_sets: Vec::new(),
    };
    let text_without = toml::to_string(&without).expect("serialize");
    assert!(
        !text_without.contains("normal_atlas"),
        "absent normal_atlas must be omitted from serialized output"
    );
    assert!(
        !text_without.contains("auto_tile_sets"),
        "empty auto_tile_sets must be omitted from serialized output"
    );
    let parsed_without: StoredTileset2D = toml::from_str(&text_without).expect("deserialize");
    assert_eq!(parsed_without.normal_atlas, None);
    assert!(parsed_without.auto_tile_sets.is_empty());

    let normal_atlas = AssetId::new();
    let with_normal = StoredTileset2D {
        atlas,
        normal_atlas: Some(normal_atlas),
        tile_size: [16, 16],
        tiles: Vec::new(),
        auto_tile_sets: Vec::new(),
    };
    let text_with = toml::to_string(&with_normal).expect("serialize");
    let parsed_with: StoredTileset2D = toml::from_str(&text_with).expect("deserialize");
    assert_eq!(parsed_with.normal_atlas, Some(normal_atlas));
}

#[test]
fn stored_tile_draws_and_has_no_scene_unless_it_says_so() {
    let plain: StoredTileDef2D =
        toml::from_str("sprite_rect = { x = 0.0, y = 0.0, width = 16.0, height = 16.0 }\nproperties = {}\n")
            .expect("plain tile");
    assert!(plain.draw);
    assert_eq!(plain.scene, None);
    let text = toml::to_string(&plain).expect("serialize");
    assert!(!text.contains("draw") && !text.contains("scene"), "{text}");

    let scene = AssetId::new();
    let hidden = StoredTileDef2D {
        scene: Some(scene),
        draw: false,
        ..plain
    };
    let text = toml::to_string(&hidden).expect("serialize");
    let parsed: StoredTileDef2D = toml::from_str(&text).expect("deserialize");
    assert_eq!(parsed.scene, Some(scene));
    assert!(!parsed.draw);

    let from_rect = TileDef2D::from_rect(Rect::from_min_max(Vector2::ZERO, Vector2::splat(16.0)));
    assert!(from_rect.draw);
    assert!(from_rect.scene.is_none());
}
