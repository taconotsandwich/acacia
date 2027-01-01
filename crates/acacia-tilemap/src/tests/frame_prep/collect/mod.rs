use super::*;
use acacia_app::{SortLayer, SortOrder};
use acacia_core::{Entity, Vector2};
use acacia_render2d::{Camera2D, ScreenSize};
use glam::UVec2;

use crate::tileset::TileDef2D;

fn loaded_tileset() -> Handle<Tileset2D> {
    let atlas = Handle::<TextureAtlas>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&atlas);
    acacia_loader::engine::handle_set_loaded(&atlas, make_atlas(64, 64));
    let tileset = Handle::<Tileset2D>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&tileset);
    acacia_loader::engine::handle_set_loaded(
        &tileset,
        crate::engine::tilemap2d::new_tileset_2d(
            atlas,
            UVec2::new(16, 16),
            vec![TileDef2D::from_rect(Rect::from_min_max(
                Vector2::ZERO,
                Vector2::splat(16.0),
            ))],
        ),
    );
    tileset
}

fn spawn_tilemap(world: &mut World, tileset: &Handle<Tileset2D>, x: f32) -> Entity {
    let entity = world.spawn();
    let tilemap = Tilemap2D::with_tiles(
        tileset.clone(),
        Handle::new(AssetId::new()),
        bounds(0, 0, 1, 1),
        SortLayer::new(0),
        SortOrder::new(0),
        vec![cell(0)],
    )
    .unwrap();
    world.add_component(entity, tilemap);
    world.add_component(
        entity,
        acacia_ecs::engine::world_transform_2d(Vec2::new(x, 0.0), 0.0, glam::Vec2::ONE),
    );
    entity
}

#[test]
fn frame_prep_skips_a_disabled_tilemap_or_inactive_entity() {
    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<Tilemap2D>("Tilemap2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.insert_resource(ScreenSize::new(200, 100));
    world.insert_resource(PixelsPerUnit::new(16.0));
    let camera = world.spawn();
    world.add_component(camera, Camera2D::default());
    world.add_component(camera, WorldTransform2D::default());
    let tileset = loaded_tileset();
    spawn_tilemap(&mut world, &tileset, 0.0);
    let disabled = spawn_tilemap(&mut world, &tileset, 1.0);
    world.set_component_enabled::<Tilemap2D>(disabled, false);
    let inactive = spawn_tilemap(&mut world, &tileset, -1.0);
    world.set_active(inactive, false);

    prepare_tilemap_frame_system(&mut world);

    let frame = world.resource::<TilemapPreparedFrame>();
    let origins: Vec<[f32; 2]> = frame.tilemaps.iter().map(|tilemap| tilemap.info.origin).collect();
    assert_eq!(origins, vec![[0.0, 0.0]]);
}

#[test]
fn a_camera_pan_points_the_cached_tilemap_at_the_new_visible_range() {
    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<Tilemap2D>("Tilemap2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.insert_resource(ScreenSize::new(200, 100));
    world.insert_resource(PixelsPerUnit::new(16.0));
    let camera = world.spawn();
    world.add_component(camera, Camera2D::default());
    world.add_component(camera, WorldTransform2D::default());
    let tilemap = world.spawn();
    world.add_component(
        tilemap,
        Tilemap2D::with_tiles(
            loaded_tileset(),
            Handle::new(AssetId::new()),
            bounds(0, 0, 64, 64),
            SortLayer::new(0),
            SortOrder::new(0),
            vec![cell(0); 64 * 64],
        )
        .unwrap(),
    );
    world.add_component(tilemap, WorldTransform2D::default());
    let prepared = |world: &mut World| {
        prepare_tilemap_frame_system(world);
        world.resource::<TilemapPreparedFrame>().tilemaps[0].clone()
    };

    let first = prepared(&mut world);
    let mut global = world.get_component_mut::<WorldTransform2D>(camera).unwrap();
    *global =
        acacia_ecs::engine::world_transform_2d(Vec2::new(30.0, 20.0), global.rotation(), global.scale().to_glam());
    let panned = prepared(&mut world);
    world.resource_mut::<TilemapFramePrepCache>().clear();
    let fresh = prepared(&mut world);

    assert_ne!(panned.info.range(), first.info.range());
    assert_eq!(panned.info, fresh.info);
    assert_eq!(panned.upload_keys, fresh.upload_keys);
}

#[test]
fn every_layout_setting_redraws_the_cached_tilemap() {
    use crate::tilemap::TilemapProjection;
    use acacia_tilemap_core::{TilemapStaggerAxis, TilemapStaggerIndex};

    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<Tilemap2D>("Tilemap2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.insert_resource(ScreenSize::new(200, 100));
    world.insert_resource(PixelsPerUnit::new(16.0));
    let camera = world.spawn();
    world.add_component(camera, Camera2D::default());
    world.add_component(camera, WorldTransform2D::default());
    let tilemap = world.spawn();
    world.add_component(
        tilemap,
        Tilemap2D::with_tiles(
            loaded_tileset(),
            Handle::new(AssetId::new()),
            bounds(0, 0, 4, 4),
            SortLayer::new(0),
            SortOrder::new(0),
            vec![cell(0); 16],
        )
        .unwrap()
        .with_projection(TilemapProjection::Hexagonal)
        .with_hex_side_length(8),
    );
    world.add_component(tilemap, WorldTransform2D::default());
    let prepared = |world: &mut World| {
        prepare_tilemap_frame_system(world);
        world.resource::<TilemapPreparedFrame>().tilemaps[0].clone()
    };

    /// A layout setting and the write that changes it.
    type Change = (&'static str, fn(&mut Tilemap2D));

    let mut before = prepared(&mut world);
    let changes: [Change; 4] = [
        ("the hex side length", |tilemap| tilemap.set_hex_side_length(16)),
        ("the stagger index", |tilemap| {
            tilemap.set_stagger_index(TilemapStaggerIndex::Even)
        }),
        ("the stagger axis", |tilemap| {
            tilemap.set_stagger_axis(TilemapStaggerAxis::X)
        }),
        ("the projection", |tilemap| {
            tilemap.set_projection(TilemapProjection::Staggered)
        }),
    ];
    for (setting, change) in changes {
        change(&mut world.get_component_mut::<Tilemap2D>(tilemap).unwrap());
        let redrawn = prepared(&mut world);
        world.resource_mut::<TilemapFramePrepCache>().clear();
        let fresh = prepared(&mut world);

        assert_ne!(redrawn.info, before.info, "{setting} moves the drawn cells");
        assert_eq!(redrawn.info, fresh.info, "{setting}: the cached frame is the fresh one");
        before = redrawn;
    }
}

#[test]
fn frame_prep_resolves_bare_atlas_handle_through_asset_server() {
    struct TestAtlasLoader;

    impl acacia_loader::AssetLoader for TestAtlasLoader {
        type Asset = TextureAtlas;

        fn load(
            &self,
            _bytes: &[u8],
            _ctx: &mut acacia_loader::LoadContext,
        ) -> Result<TextureAtlas, acacia_loader::AssetError> {
            Ok(make_atlas(64, 64))
        }

        fn extensions(&self) -> &[&str] {
            &["atlas"]
        }
    }

    let mut server = acacia_loader::AssetServer::new();
    server.register_loader(TestAtlasLoader);
    let atlas_id = AssetId::new();
    let _loaded_atlas = server.load_from_bytes::<TextureAtlas>(atlas_id, &[]);

    let tileset = Handle::<Tileset2D>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&tileset);
    acacia_loader::engine::handle_set_loaded(
        &tileset,
        crate::engine::tilemap2d::new_tileset_2d(
            Handle::<TextureAtlas>::new(atlas_id),
            UVec2::new(16, 16),
            vec![TileDef2D::from_rect(Rect::from_min_max(
                Vector2::ZERO,
                Vector2::splat(16.0),
            ))],
        ),
    );

    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<Tilemap2D>("Tilemap2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.insert_resource(ScreenSize::new(200, 100));
    world.insert_resource(PixelsPerUnit::new(16.0));
    world.insert_resource(server);
    let camera = world.spawn();
    world.add_component(camera, Camera2D::default());
    world.add_component(camera, WorldTransform2D::default());
    spawn_tilemap(&mut world, &tileset, 0.0);

    prepare_tilemap_frame_system(&mut world);

    let frame = world.resource::<TilemapPreparedFrame>();
    assert_eq!(frame.tilemaps.len(), 1);
}

#[test]
fn a_sorting_group_lights_its_tilemap_on_the_group_layer() {
    use acacia_ecs::Parent;
    use acacia_render2d::SortingGroup;

    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<Tilemap2D>("Tilemap2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.register_component::<SortingGroup>("SortingGroup");
    world.register_component::<Parent>("Parent");
    world.insert_resource(ScreenSize::new(200, 100));
    world.insert_resource(PixelsPerUnit::new(16.0));
    let camera = world.spawn();
    world.add_component(camera, Camera2D::default());
    world.add_component(camera, WorldTransform2D::default());
    let tilemap = spawn_tilemap(&mut world, &loaded_tileset(), 0.0);
    let prepared = |world: &mut World| {
        prepare_tilemap_frame_system(world);
        world.resource::<TilemapPreparedFrame>().tilemaps[0].clone()
    };
    let ungrouped = prepared(&mut world);
    assert_eq!(ungrouped.info.sort_layer, 0);

    let group = world.spawn();
    world.add_component(group, SortingGroup::new().with_sort_layer(SortLayer::new(5)));
    world.add_component(tilemap, Parent(group));
    let grouped = prepared(&mut world);
    assert_eq!(grouped.info.sort_layer, 5);
    assert_eq!(grouped.sort_key, ungrouped.sort_key);
    assert_ne!(grouped.upload_keys, ungrouped.upload_keys, "the new layer is uploaded");

    world.set_component_enabled::<SortingGroup>(group, false);
    assert_eq!(prepared(&mut world).info.sort_layer, 0);
}
