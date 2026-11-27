use super::*;
use acacia_loader::loader::{AssetLoader, LoadContext};

struct TestTilesetLoader;

impl AssetLoader for TestTilesetLoader {
    type Asset = Tileset;

    fn load(
        &self,
        _bytes: &[u8],
        _ctx: &mut LoadContext,
    ) -> Result<Tileset, acacia_loader::AssetError> {
        Ok(Tileset {
            atlas: Handle::<TextureAtlas>::new(AssetId::new()),
            tile_size: UVec2::new(16, 16),
            tiles: Vec::new(),
        })
    }

    fn extensions(&self) -> &[&str] {
        &["test-tileset"]
    }
}

#[test]
fn canonical_handle_resolves_bare_handle_from_asset_server() {
    let id = AssetId::new();
    let mut server = AssetServer::new();
    server.register_loader(TestTilesetLoader);
    let loaded = server.load_from_bytes::<Tileset>(id, b"tileset");
    assert!(loaded.get().is_some());

    let bare = Handle::<Tileset>::new(id);
    assert!(bare.get().is_none());

    let resolved = canonical_tileset_handle(Some(&server), &bare);
    assert_eq!(resolved.id(), id);
    assert!(resolved.get().is_some());
}

#[test]
fn tile_collision_full_toml_round_trip() {
    let c = StoredTileCollision::Full;
    let toml_text = toml::to_string(&c).expect("serialize");
    let parsed: StoredTileCollision = toml::from_str(&toml_text).expect("deserialize");
    assert_eq!(parsed, c);
}

#[test]
fn tile_collision_shape_toml_round_trip() {
    let c = StoredTileCollision::Shape {
        points: vec![[0.0, 0.0], [16.0, 0.0], [16.0, 16.0], [0.0, 16.0]],
    };
    let toml_text = toml::to_string(&c).expect("serialize");
    let parsed: StoredTileCollision = toml::from_str(&toml_text).expect("deserialize");
    assert_eq!(parsed, c);
}

#[test]
fn navigation_roundtrips_full_polygons_and_area_ids() {
    for navigation in [
        StoredTileNavigation::Full { area: 0 },
        StoredTileNavigation::Full { area: 5 },
        StoredTileNavigation::Polygons {
            polygons: vec![vec![[0.0, 0.0], [16.0, 0.0], [0.0, 16.0]]],
            area: 3,
        },
    ] {
        let text = toml::to_string(&navigation).unwrap();
        assert_eq!(
            toml::from_str::<StoredTileNavigation>(&text).unwrap(),
            navigation
        );
    }
    assert_eq!(
        toml::from_str::<StoredTileNavigation>("kind = 'full'").unwrap(),
        StoredTileNavigation::Full { area: 0 }
    );
    let absent: StoredTileDef =
        toml::from_str("sprite_rect = { min = [0.0, 0.0], max = [16.0, 16.0] }\nproperties = {}\n")
            .unwrap();
    assert!(absent.navigation.is_none());
    assert!(!toml::to_string(&absent).unwrap().contains("navigation"));
    assert!(toml::from_str::<StoredTileNavigation>("kind = 'full'\nunexpected = true").is_err());
}

#[test]
fn tile_def_requires_properties_and_rejects_unknown_fields() {
    let missing_properties = toml::from_str::<StoredTileDef>(
        r#"
sprite_rect = { min = [0.0, 0.0], max = [16.0, 16.0] }
"#,
    );
    assert!(missing_properties.is_err());

    let unknown = toml::from_str::<StoredTileDef>(
        r#"
sprite_rect = { min = [0.0, 0.0], max = [16.0, 16.0] }
properties = {}
unexpected = true
"#,
    );
    assert!(unknown.is_err());
}

#[test]
fn stored_tileset_toml_round_trip_with_mixed_collision_kinds() {
    let stored = StoredTileset {
        atlas: AssetId::new(),
        tile_size: [16, 16],
        tiles: vec![
            StoredTileDef {
                sprite_rect: Rect2::new(Vec2::ZERO, Vec2::splat(16.0)),
                anchor: None,
                collision: Some(StoredTileCollision::Full),
                navigation: None,
                properties: HashMap::new(),
                animation: Vec::new(),
            },
            StoredTileDef {
                sprite_rect: Rect2::new(Vec2::new(16.0, 0.0), Vec2::new(32.0, 16.0)),
                anchor: Some([96.0, 235.0]),
                collision: Some(StoredTileCollision::Shape {
                    points: vec![[0.0, 0.0], [16.0, 0.0], [8.0, 16.0]],
                }),
                navigation: None,
                properties: {
                    let mut m = HashMap::new();
                    m.insert("walkable".into(), acacia_binary::Value::Boolean(false));
                    m.insert("damage".into(), acacia_binary::Value::Integer(5));
                    m
                },
                animation: Vec::new(),
            },
            StoredTileDef {
                sprite_rect: Rect2::new(Vec2::new(32.0, 0.0), Vec2::new(48.0, 16.0)),
                anchor: None,
                collision: None,
                navigation: None,
                properties: HashMap::new(),
                animation: Vec::new(),
            },
        ],
    };
    let text = toml::to_string(&stored).expect("serialize");
    let parsed: StoredTileset = toml::from_str(&text).expect("deserialize");
    assert_eq!(parsed.atlas, stored.atlas);
    assert_eq!(parsed.tile_size, [16, 16]);
    assert_eq!(parsed.tiles.len(), 3);
    assert!(matches!(
        parsed.tiles[0].collision,
        Some(StoredTileCollision::Full)
    ));
    match &parsed.tiles[1].collision {
        Some(StoredTileCollision::Shape { points }) => {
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
        !toml::to_string(&parsed.tiles[0])
            .unwrap()
            .contains("anchor"),
        "centred tiles must omit the anchor key"
    );
}

#[test]
fn tileset_tile_lookup_returns_definition_or_none() {
    let ts = Tileset {
        atlas: Handle::<TextureAtlas>::new(AssetId::new()),
        tile_size: UVec2::new(16, 16),
        tiles: vec![
            TileDef::from_rect(Rect2::new(Vec2::ZERO, Vec2::splat(16.0))),
            TileDef::from_rect(Rect2::new(Vec2::new(16.0, 0.0), Vec2::new(32.0, 16.0))),
        ],
    };
    assert!(ts.tile(0).is_some());
    assert_eq!(ts.tile(1).unwrap().sprite_rect.min, Vec2::new(16.0, 0.0));
    assert!(ts.tile(2).is_none());
}
