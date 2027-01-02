use acacia_loader::catalog::TOML_CATALOG_SCHEMA as FIXTURE_CATALOG_SCHEMA;
use acacia_terrain2d::engine::Terrain2DProfileHandle;

use acacia_core::{AssetId, AssetState, FilterMode, Rect, TextureColorSpace, TextureWrapMode, Vector2};
use std::time::{Duration, Instant};

use acacia_app::App;
use acacia_loader::{AssetServer, Handle, MemoryProvider, TomlCatalog};
use acacia_render2d::{Sprite, SpriteAlphaEncoding, StoredAtlasEntry, StoredSprite, StoredTextureAtlas, TextureAtlas};
use acacia_terrain2d::{
    SHAPE_PROFILE_TYPE_NAME, ShapeMeshCache, ShapePointStyle, ShapeProfile, StoredShapeAngleRange, StoredShapeFill,
    StoredShapeProfile, Terrain2D, TerrainPlugin2D, rebuild_terrain_2d_mesh_system,
};
use glam::Vec2;
use serde::Serialize;

fn encode_fixture(value: &impl Serialize) -> Vec<u8> {
    let value = acacia_binary::to_value(value).expect("fixture must serialize");
    acacia_binary::binary_value::encode(&value).unwrap()
}

fn catalog_entry(id: AssetId, type_name: &str, key: &str, bytes: &[u8]) -> String {
    format!(
        "[[entries]]\n\
         asset_id = \"{id}\"\n\
         type_name = \"{type_name}\"\n\
         content_group = 1\n\
         offset = 0\n\
         compressed_size = {}\n\
         uncompressed_size = {}\n\
         dependencies = []\n\
         keys = [\"{key}\"]\n\n",
        bytes.len(),
        bytes.len(),
    )
}

fn assert_dependencies(server: &AssetServer, id: AssetId, expected: &[AssetId]) {
    let actual = server.dependencies_of(id);
    assert_eq!(actual.len(), expected.len(), "dependencies of {id}: {actual:?}");
    for dependency in expected {
        assert!(
            actual.contains(dependency),
            "asset {id} is missing dependency {dependency}"
        );
    }
}

#[test]
fn profile_dependency_graph_loads_headless_and_builds_the_mesh() {
    let atlas_image_id = AssetId::new();
    let fill_image_id = AssetId::new();
    let fill_normal_id = AssetId::new();
    let sprite_normal_id = AssetId::new();
    let atlas_id = AssetId::new();
    let sprite_id = AssetId::new();
    let profile_id = AssetId::new();

    let atlas_bytes = encode_fixture(&StoredTextureAtlas {
        texture: atlas_image_id,
        width: 16,
        height: 16,
        key: "terrain".to_string(),
        sprites: vec![StoredAtlasEntry {
            name: "top".to_string(),
            sprite_id,
            rect: Rect::from_min_max(Vector2::ZERO, Vector2::splat(16.0)),
            pivot: [0.5, 0.5],
        }],
        filter_mode: FilterMode::Nearest,
        alpha_mode: SpriteAlphaEncoding::Straight,
    });
    let sprite_bytes = encode_fixture(&StoredSprite {
        atlas: atlas_id,
        rect: Rect::from_min_max(Vector2::ZERO, Vector2::splat(16.0)),
        trim_rect: None,
        pivot: [0.5, 0.5],
        pixels_per_unit: 16.0,
        border: None,
        mesh: None,
        physics_shape: None,
        normal_map: Some(sprite_normal_id),
        color_space: TextureColorSpace::Srgb,
        premultiplied: false,
        filter: FilterMode::Nearest,
        wrap: TextureWrapMode::Clamp,
    });
    let profile_bytes = encode_fixture(&StoredShapeProfile {
        fill: StoredShapeFill {
            texture: Some(fill_image_id),
            normal_map: Some(fill_normal_id),
            offset: 0.0,
        },
        angle_ranges: vec![StoredShapeAngleRange {
            start: -45.0,
            end: 45.0,
            order: 4,
            sprites: vec![sprite_id],
        }],
        ..StoredShapeProfile::default()
    });
    let assets = [
        (
            atlas_image_id,
            "acacia.image.texture",
            "project://assets/generated/terrain.png",
            b"headless atlas image".to_vec(),
        ),
        (
            fill_image_id,
            "acacia.image.texture",
            "project://assets/terrain-fill.png",
            b"headless fill image".to_vec(),
        ),
        (
            fill_normal_id,
            "acacia.image.texture",
            "project://assets/terrain-fill-normal.png",
            b"headless fill normal image".to_vec(),
        ),
        (
            sprite_normal_id,
            "acacia.image.texture",
            "project://assets/terrain-edge-normal.png",
            b"headless sprite normal image".to_vec(),
        ),
        (
            atlas_id,
            "acacia.render2d.textureatlas",
            "project://assets/generated/terrain.atlas",
            atlas_bytes,
        ),
        (
            sprite_id,
            "acacia.render2d.sprite",
            "project://assets/generated/terrain-top.acaciadata",
            sprite_bytes,
        ),
        (
            profile_id,
            SHAPE_PROFILE_TYPE_NAME,
            "project://assets/terrain-profile.acaciadata",
            profile_bytes,
        ),
    ];
    let mut catalog = format!(
        "schema = {FIXTURE_CATALOG_SCHEMA}\n\n[[groups]]\nid = 1\nfile = \"terrain.bin\"\ncompression = \"none\"\n\n"
    );
    let mut provider = MemoryProvider::new();
    for (id, type_name, key, bytes) in assets {
        catalog.push_str(&catalog_entry(id, type_name, key, &bytes));
        provider.insert(id, bytes);
    }

    let mut app = App::new();
    app.add_plugin(TerrainPlugin2D);
    {
        let mut server = app.world.resource_mut::<AssetServer>();
        server.add_catalog(TomlCatalog::from_toml(&catalog).unwrap());
        server.add_provider(provider);
    }
    {
        let server = app.world.resource::<AssetServer>();
        let profile = server.load::<ShapeProfile>(profile_id);
        let deadline = Instant::now() + Duration::from_secs(5);
        while matches!(profile.state(), AssetState::NotLoaded | AssetState::Loading) {
            assert!(Instant::now() < deadline, "profile dependency load timed out");
            server.process_dependencies();
            std::thread::yield_now();
        }
        assert_eq!(
            profile.state(),
            AssetState::Loaded,
            "{:?}",
            acacia_loader::engine::handle_error(&profile)
        );
        let profile = server.get_handle::<ShapeProfile>(profile_id).unwrap();
        let profile = profile.get().expect("canonical profile must be loaded");
        assert_eq!(
            acacia_terrain2d::engine::shape_profile_fill(&profile).texture,
            Some(fill_image_id)
        );
        assert_eq!(
            acacia_terrain2d::engine::shape_profile_fill(&profile).normal_map,
            Some(fill_normal_id)
        );
        assert_eq!(
            acacia_terrain2d::engine::shape_profile_angle_ranges(&profile)[0].sprites[0].id(),
            sprite_id
        );

        let sprite = server.get_handle::<Sprite>(sprite_id).unwrap();
        assert_eq!(sprite.state(), AssetState::Loaded);
        assert_eq!(sprite.get().unwrap().atlas().id(), atlas_id);
        let atlas = server.get_handle::<TextureAtlas>(atlas_id).unwrap();
        assert_eq!(atlas.state(), AssetState::Loaded);
        let atlas = atlas.get().unwrap();
        assert_eq!(acacia_render2d::engine::atlas_source_texture(&atlas), atlas_image_id);
        assert_eq!(acacia_render2d::engine::atlas_sprites(&atlas)[0].sprite_id, sprite_id);

        assert_dependencies(&server, profile_id, &[fill_image_id, fill_normal_id, sprite_id]);
        assert_dependencies(&server, sprite_id, &[atlas_id, sprite_normal_id]);
        assert_dependencies(&server, atlas_id, &[atlas_image_id]);
        for id in [atlas_image_id, fill_image_id, fill_normal_id, sprite_normal_id] {
            assert_eq!(
                server
                    .get_untyped_handle(id)
                    .expect("image dependency must be tracked")
                    .state(),
                AssetState::Loaded,
            );
            assert_dependencies(&server, id, &[]);
        }
    }

    let mut terrain = Terrain2D::default().with_profile_handle(Handle::new(profile_id));
    let points = [Vec2::ZERO, Vec2::new(4.0, 0.0), Vec2::splat(4.0), Vec2::new(0.0, 4.0)]
        .into_iter()
        .map(|position| acacia_spline::SplinePoint2D {
            position: acacia_core::engine::ToScript::to_script(position),
            ..acacia_spline::SplinePoint2D::default()
        })
        .collect();
    terrain
        .set_spline(
            acacia_spline::Spline2D::default()
                .with_points(points)
                .unwrap()
                .with_closed(true),
            acacia_spline::SplineData::new(vec![ShapePointStyle::default(); 4]),
        )
        .unwrap();
    let entity = app.world.spawn();
    app.world.add_component(entity, terrain);

    rebuild_terrain_2d_mesh_system(&mut app.world);

    let cache = app.world.get_component::<ShapeMeshCache>(entity).unwrap();
    assert_eq!(cache.revision, 1);
    assert_eq!(cache.mesh.fill_indices.len(), 6);
    assert!(!cache.mesh.is_empty());
    assert!(!cache.mesh.edge_batches.is_empty());
    assert!(
        cache
            .mesh
            .edge_batches
            .iter()
            .all(|batch| { batch.atlas == atlas_id && batch.order == 4 && !batch.indices.is_empty() })
    );
    assert!(
        app.world
            .get_component::<Terrain2D>(entity)
            .unwrap()
            .profile_handle()
            .get()
            .is_some()
    );
}
