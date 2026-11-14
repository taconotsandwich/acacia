//! End-to-end dependency loading for the dedicated-server tilemap slice.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use acacia_app::App;
use acacia_core::AssetId;
use acacia_ecs::transform2d::{GlobalTransform2D, LocalTransform2D};
use acacia_loader::{AssetServer, Handle, HandleState, MemoryProvider, TomlCatalog};
use acacia_physics2d::{BodyType2D, Rigidbody2D};
use acacia_render2d::{
    AlphaMode, FilterMode, Rect2, StoredAtlasEntry, StoredTextureAtlas, TextureAtlas,
};
use acacia_tilemap::{
    RectInt, TileCell, TileData, Tilemap2D, TilemapColliderChild, TilemapPlugin, Tileset,
};
use glam::{IVec2, Vec2};
use serde::Serialize;

#[derive(Serialize)]
struct FixtureTileset {
    atlas: AssetId,
    tile_size: [u32; 2],
    tiles: Vec<FixtureTile>,
}

#[derive(Serialize)]
struct FixtureTile {
    sprite_rect: Rect2,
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

fn catalog_entry(
    id: AssetId,
    type_name: &str,
    key: &str,
    bytes: &[u8],
    dependencies: &[AssetId],
) -> String {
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
            rect: Rect2::new(Vec2::ZERO, Vec2::splat(16.0)),
            pivot: [0.5, 0.5],
        }],
        filter_mode: FilterMode::Nearest,
        alpha_mode: AlphaMode::Straight,
    });
    let tileset_bytes = encode_fixture(&FixtureTileset {
        atlas: atlas_id,
        tile_size: [16, 16],
        tiles: vec![FixtureTile {
            sprite_rect: Rect2::new(Vec2::ZERO, Vec2::splat(16.0)),
            anchor: None,
            collision: Some(FixtureCollision::Full),
            properties: HashMap::new(),
        }],
    });

    let mut catalog = String::from(
        "schema = 1\n\n[[groups]]\nid = 1\nfile = \"authored.bin\"\ncompression = \"none\"\n\n",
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
    app.add_plugin(TilemapPlugin);
    {
        let server = app.world.resource_mut::<AssetServer>();
        server.add_catalog(TomlCatalog::from_toml(&catalog).unwrap());
        server.add_provider(provider);
    }

    let tileset = app
        .world
        .resource::<AssetServer>()
        .load::<Tileset>(tileset_id);
    let deadline = Instant::now() + Duration::from_secs(5);
    while tileset.state() == HandleState::Loading {
        assert!(
            Instant::now() < deadline,
            "tileset dependency load timed out"
        );
        app.world.resource::<AssetServer>().process_dependencies();
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(
        tileset.state(),
        HandleState::Loaded,
        "{:?}",
        tileset.error()
    );

    {
        let server = app.world.resource::<AssetServer>();
        let atlas = server
            .get_handle::<TextureAtlas>(atlas_id)
            .expect("atlas dependency must have a typed handle");
        assert_eq!(atlas.state(), HandleState::Loaded);
        let atlas = atlas.get().unwrap();
        assert_eq!(atlas.source_texture, texture_id);
        assert_eq!(atlas.width, 16);
        assert_eq!(atlas.sprites_by_name.get("solid"), Some(&0));
        assert_eq!(
            server
                .get_untyped_handle(texture_id)
                .expect("source texture dependency must be tracked")
                .state(),
            HandleState::Loaded,
        );
    }

    let tile_data = Handle::<TileData>::new(AssetId::new());
    tile_data.set_loading();
    let one_cell = RectInt::new(IVec2::ZERO, IVec2::ONE);
    tile_data.set_loaded(TileData::new(one_cell, vec![TileCell::new(0)]).unwrap());
    let entity = app.world.spawn();
    app.world
        .add_component(entity, Tilemap2D::empty(tileset, tile_data, one_cell, 0, 0));
    app.world.add_component(entity, LocalTransform2D::default());
    app.world
        .add_component(entity, GlobalTransform2D::default());
    app.world.add_component(
        entity,
        Rigidbody2D {
            body_type: BodyType2D::Static,
            ..Default::default()
        },
    );

    app.run_once();

    assert_eq!(
        app.world
            .get_component::<Tilemap2D>(entity)
            .unwrap()
            .tiles(),
        vec![TileCell::new(0)],
    );
    assert!(app.world.collect_descendants(entity).iter().any(|child| {
        app.world
            .get_component::<TilemapColliderChild>(*child)
            .is_some()
    }));
}
