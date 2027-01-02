//! End-to-end dependency loading for the dedicated-server tilemap slice.

use acacia_loader::catalog::TOML_CATALOG_SCHEMA as FIXTURE_CATALOG_SCHEMA;
use acacia_tilemap::engine::tilemap2d::Tilemap2DHandles;

use acacia_core::Rect;
use acacia_core::RectInt;
use std::collections::HashMap;
use std::time::{Duration, Instant};

use acacia_app::App;
use acacia_core::AssetState;
use acacia_core::{AssetId, BodyType, FilterMode, Vector2, Vector2Int};
use acacia_ecs::transform2d::{Transform2D, WorldTransform2D};
use acacia_loader::{AssetServer, Handle, MemoryProvider, TomlCatalog};
use acacia_physics2d::Rigidbody2D;
use acacia_render2d::{SpriteAlphaEncoding, StoredAtlasEntry, StoredTextureAtlas, TextureAtlas};
use acacia_tilemap::{TileCell2D, TileData2D, Tilemap2D, TilemapColliderChild, TilemapPlugin2D, Tileset2D};
use serde::Serialize;

#[derive(Serialize)]
struct FixtureTileset {
    atlas: AssetId,
    tile_size: [u32; 2],
    tiles: Vec<FixtureTile>,
}

#[derive(Serialize)]
struct FixtureTile {
    sprite_rect: Rect,
    anchor: Option<[f32; 2]>,
    collision: Option<FixtureCollision>,
    properties: HashMap<String, acacia_binary::Value>,
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum FixtureCollision {
    Full,
}

fn encode_fixture(value: &impl Serialize) -> Vec<u8> {
    let value = acacia_binary::to_value(value).expect("fixture must serialize");
    acacia_binary::binary_value::encode(&value).unwrap()
}

fn catalog_entry(id: AssetId, type_name: &str, key: &str, bytes: &[u8], dependencies: &[AssetId]) -> String {
    let dependencies = dependencies
        .iter()
        .map(|dependency| format!("\"{dependency}\""))
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "[[entries]]\n\
         asset_id = \"{id}\"\n\
         type_name = \"{type_name}\"\n\
         content_group = 1\n\
         offset = 0\n\
         compressed_size = {}\n\
         uncompressed_size = {}\n\
         dependencies = [{dependencies}]\n\
         keys = [\"{key}\"]\n\n",
        bytes.len(),
        bytes.len(),
    )
}

#[test]
fn authored_tileset_dependency_chain_hydrates_and_generates_collision() {
    let texture_id = AssetId::new();
    let atlas_id = AssetId::new();
    let tileset_id = AssetId::new();
    let sprite_id = AssetId::new();

    let texture_bytes = b"headless texture dependency".to_vec();
    let atlas_bytes = encode_fixture(&StoredTextureAtlas {
        texture: texture_id,
        width: 16,
        height: 16,
        key: "terrain".to_string(),
        sprites: vec![StoredAtlasEntry {
            name: "solid".to_string(),
            sprite_id,
            rect: Rect::from_min_max(Vector2::ZERO, Vector2::splat(16.0)),
            pivot: [0.5, 0.5],
        }],
        filter_mode: FilterMode::Nearest,
        alpha_mode: SpriteAlphaEncoding::Straight,
    });
    let tileset_bytes = encode_fixture(&FixtureTileset {
        atlas: atlas_id,
        tile_size: [16, 16],
        tiles: vec![FixtureTile {
            sprite_rect: Rect::from_min_max(Vector2::ZERO, Vector2::splat(16.0)),
            anchor: None,
            collision: Some(FixtureCollision::Full),
            properties: HashMap::new(),
        }],
    });

    let mut catalog = format!(
        "schema = {FIXTURE_CATALOG_SCHEMA}\n\n[[groups]]\nid = 1\nfile = \"authored.bin\"\ncompression = \"none\"\n\n"
    );
    catalog.push_str(&catalog_entry(
        texture_id,
        "acacia.image.texture",
        "project://assets/generated/terrain.tex",
        &texture_bytes,
        &[],
    ));
    catalog.push_str(&catalog_entry(
        atlas_id,
        "acacia.render2d.textureatlas",
        "project://assets/generated/terrain.atlas",
        &atlas_bytes,
        &[texture_id],
    ));
    catalog.push_str(&catalog_entry(
        tileset_id,
        "acacia.tilemap.tileset",
        "project://assets/generated/terrain.acaciadata",
        &tileset_bytes,
        &[atlas_id],
    ));

    let mut provider = MemoryProvider::new();
    provider.insert(texture_id, texture_bytes);
    provider.insert(atlas_id, atlas_bytes);
    provider.insert(tileset_id, tileset_bytes);

    let mut app = App::new();
    app.add_plugin(TilemapPlugin2D);
    {
        let mut server = app.world.resource_mut::<AssetServer>();
        server.add_catalog(TomlCatalog::from_toml(&catalog).unwrap());
        server.add_provider(provider);
    }

    let tileset = app.world.resource::<AssetServer>().load::<Tileset2D>(tileset_id);
    let deadline = Instant::now() + Duration::from_secs(5);
    while tileset.state() == AssetState::Loading {
        assert!(Instant::now() < deadline, "tileset dependency load timed out");
        app.world.resource::<AssetServer>().process_dependencies();
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(
        tileset.state(),
        AssetState::Loaded,
        "{:?}",
        acacia_loader::engine::handle_error(&tileset)
    );

    {
        let server = app.world.resource::<AssetServer>();
        let atlas = server
            .get_handle::<TextureAtlas>(atlas_id)
            .expect("atlas dependency must have a typed handle");
        assert_eq!(atlas.state(), AssetState::Loaded);
        let atlas = atlas.get().unwrap();
        assert_eq!(acacia_render2d::engine::atlas_source_texture(&atlas), texture_id);
        assert_eq!(atlas.width(), 16);
        assert_eq!(
            acacia_render2d::engine::atlas_sprites_by_name(&atlas).get("solid"),
            Some(&0)
        );
        assert_eq!(
            server
                .get_untyped_handle(texture_id)
                .expect("source texture dependency must be tracked")
                .state(),
            AssetState::Loaded,
        );
    }

    let tile_data = Handle::<TileData2D>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&tile_data);
    let one_cell = RectInt::new(Vector2Int::ZERO, Vector2Int::ONE);
    acacia_loader::engine::handle_set_loaded(&tile_data, TileData2D::new(one_cell, vec![TileCell2D::new(0)]).unwrap());
    let entity = app.world.spawn();
    app.world.add_component(
        entity,
        Tilemap2D::default()
            .with_tileset_handle(tileset)
            .with_tile_data_handle(tile_data)
            .with_cell_bounds(one_cell)
            .unwrap(),
    );
    app.world.add_component(entity, Transform2D::default());
    app.world.add_component(entity, WorldTransform2D::default());
    app.world
        .add_component(entity, Rigidbody2D::default().with_body_type(BodyType::Static));

    app.run_once();

    assert_eq!(
        app.world.get_component::<Tilemap2D>(entity).unwrap().tiles(),
        vec![TileCell2D::new(0)],
    );
    assert!(
        app.world
            .collect_descendants(entity)
            .iter()
            .any(|child| { app.world.get_component::<TilemapColliderChild>(*child).is_some() })
    );
}
