use acacia_app::App;
use acacia_core::Aabb2D;
use acacia_core::AssetId;
use acacia_core::RectInt;
use acacia_ecs::{GlobalTransform2D, LocalTransform2D};
use acacia_loader::Handle;
use acacia_navigation::agent_type::AgentType;
use acacia_navigation::config::NavigationConfig;
use acacia_navigation2d::{NavMeshSurface2D, NavigationPlugin2D, NavigationWorld2D};
use acacia_physics2d::{BodyType2D, Rigidbody2D};
use acacia_render2d::{PixelsPerUnit, TextureAtlas};
use acacia_tilemap::{
    TileCell, TileCollision, TileData, TileDef, Tilemap2D, TilemapColliderChild, TilemapPlugin, Tileset,
    generate_tilemap_colliders_system,
};
use glam::{IVec2, UVec2, Vec2};

#[test]
fn tilemap_generated_colliders_block_the_xy_navmesh_under_their_static_parent() {
    let mut app = App::new();
    app.add_plugin(TilemapPlugin);
    app.add_plugin(NavigationPlugin2D);
    app.add_resource(PixelsPerUnit(100.0));
    app.world.resource_mut::<NavigationConfig>().agent_types = vec![AgentType {
        radius: 0.0,
        ..Default::default()
    }];
    let mut full = TileDef::from_rect(Aabb2D::new(Vec2::ZERO, Vec2::splat(100.0)));
    full.collision = Some(TileCollision::Full);
    let mut polygon = full.clone();
    polygon.collision = Some(TileCollision::Shape(vec![
        Vec2::ZERO,
        Vec2::new(100.0, 0.0),
        Vec2::new(0.0, 100.0),
    ]));
    let tileset = Handle::<Tileset>::new(AssetId::new());
    tileset.set_loading();
    tileset.set_loaded(Tileset {
        atlas: Handle::<TextureAtlas>::new(AssetId::new()),
        tile_size: UVec2::splat(100),
        tiles: vec![full, polygon],
    });
    let map = Tilemap2D::with_tiles(
        tileset,
        Handle::<TileData>::new(AssetId::new()),
        RectInt::new(IVec2::ZERO, IVec2::new(2, 1)),
        0,
        0,
        vec![TileCell::new(0), TileCell::new(1)],
    )
    .unwrap();
    let entity = app.world.spawn();
    app.world.add_component(entity, map);
    let transform = LocalTransform2D {
        position: Vec2::new(4.0, 3.0),
        rotation: std::f32::consts::FRAC_PI_2,
        scale: Vec2::new(2.0, 1.0),
    };
    app.world.add_component(entity, transform);
    app.world.add_component(entity, GlobalTransform2D::default());
    app.world.add_component(
        entity,
        Rigidbody2D {
            body_type: BodyType2D::Static,
            ..Default::default()
        },
    );
    let surface = app.world.spawn();
    app.world.add_component(
        surface,
        NavMeshSurface2D {
            outline: vec![
                Vec2::splat(-20.0),
                Vec2::new(20.0, -20.0),
                Vec2::splat(20.0),
                Vec2::new(-20.0, 20.0),
            ],
            ..Default::default()
        },
    );
    generate_tilemap_colliders_system(&mut app.world);
    app.world.propagate_transforms_2d();
    let children = app.world.collect_descendants(entity);
    assert_eq!(children.len(), 2);
    assert!(
        children
            .iter()
            .all(|&child| { app.world.get_component::<TilemapColliderChild>(child).is_some() })
    );
    NavigationWorld2D::bake_scene(&mut app.world, 0).unwrap();
    let full_center = transform.affine().transform_point2(Vec2::splat(0.5));
    let polygon_center = transform.affine().transform_point2(Vec2::new(1.2, 0.2));
    let polygon_bay = transform.affine().transform_point2(Vec2::new(1.8, 0.8));
    {
        let nav = app.world.resource::<NavigationWorld2D>();
        let mesh = nav.get_query(0).unwrap().navmesh();
        assert!(mesh.locate(full_center).is_none());
        assert!(mesh.locate(polygon_center).is_none());
        assert!(mesh.locate(polygon_bay).is_some());
        assert!(mesh.locate(Vec2::ZERO).is_some());
    }
    app.world.get_component_mut::<Rigidbody2D>(entity).unwrap().body_type = BodyType2D::Dynamic;
    NavigationWorld2D::bake_scene(&mut app.world, 0).unwrap();
    let nav = app.world.resource::<NavigationWorld2D>();
    let mesh = nav.get_query(0).unwrap().navmesh();
    assert!(mesh.locate(full_center).is_some());
    assert!(mesh.locate(polygon_center).is_some());
}
