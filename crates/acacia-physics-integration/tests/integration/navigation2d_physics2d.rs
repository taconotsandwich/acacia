use acacia_app::App;
use acacia_core::engine::ToGlam;
use acacia_core::{AssetId, BodyType, Rect, RectInt, Vector2, Vector2Int};
use acacia_ecs::{Transform2D, WorldTransform2D};
use acacia_loader::Handle;
use acacia_navigation::agent_type::{AgentType, NavAgentTypeId};
use acacia_navigation::settings::NavigationSettings;
use acacia_navigation2d::{NavMeshSurface2D, NavigationPlugin2D, NavigationWorld2D};
use acacia_physics2d::Rigidbody2D;
use acacia_render2d::{PixelsPerUnit, TextureAtlas};
use acacia_tilemap::engine::tilemap2d::Tilemap2DHandles;
use acacia_tilemap::{
    TileCell2D, TileCollision2D, TileData2D, TileDef2D, Tilemap2D, TilemapColliderChild, TilemapPlugin2D, Tileset2D,
    generate_tilemap_2d_colliders_system,
};
use glam::{UVec2, Vec2};

#[test]
fn tilemap_generated_colliders_block_the_xy_nav_mesh_under_their_static_parent() {
    let mut app = App::new();
    app.add_plugin(TilemapPlugin2D);
    app.add_plugin(NavigationPlugin2D);
    app.add_resource(PixelsPerUnit::new(100.0));
    app.world.resource_mut::<NavigationSettings>().agent_types = vec![AgentType {
        radius: 0.0,
        ..Default::default()
    }];
    let mut full = TileDef2D::from_rect(Rect::from_min_max(Vector2::ZERO, Vector2::splat(100.0)));
    full.collision = Some(TileCollision2D::Full);
    let mut polygon = full.clone();
    polygon.collision = Some(TileCollision2D::Shape(vec![
        Vec2::ZERO,
        Vec2::new(100.0, 0.0),
        Vec2::new(0.0, 100.0),
    ]));
    let tileset = Handle::<Tileset2D>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&tileset);
    acacia_loader::engine::handle_set_loaded(
        &tileset,
        acacia_tilemap::engine::tilemap2d::new_tileset_2d(
            Handle::<TextureAtlas>::new(AssetId::new()),
            UVec2::splat(100),
            vec![full, polygon],
        ),
    );
    let map = Tilemap2D::default()
        .with_tileset_handle(tileset)
        .with_tile_data_handle(Handle::<TileData2D>::new(AssetId::new()))
        .with_cells(
            TileData2D::new(
                RectInt::new(Vector2Int::ZERO, Vector2Int::new(2, 1)),
                vec![TileCell2D::new(0), TileCell2D::new(1)],
            )
            .unwrap(),
        );
    let entity = app.world.spawn();
    app.world.add_component(entity, map);
    let transform = Transform2D::identity()
        .with_local_position(Vector2::new(4.0, 3.0))
        .with_local_rotation(std::f32::consts::FRAC_PI_2)
        .with_local_scale(Vector2::new(2.0, 1.0));
    app.world.add_component(entity, transform);
    app.world.add_component(entity, WorldTransform2D::default());
    app.world
        .add_component(entity, Rigidbody2D::default().with_body_type(BodyType::Static));
    let surface = app.world.spawn();
    app.world.add_component(
        surface,
        NavMeshSurface2D::default().with_outline(vec![
            Vector2::splat(-20.0),
            Vector2::new(20.0, -20.0),
            Vector2::splat(20.0),
            Vector2::new(-20.0, 20.0),
        ]),
    );
    generate_tilemap_2d_colliders_system(&mut app.world);
    app.world.propagate_transforms_2d();
    let children = app.world.collect_descendants(entity);
    assert_eq!(children.len(), 2);
    assert!(
        children
            .iter()
            .all(|&child| { app.world.get_component::<TilemapColliderChild>(child).is_some() })
    );
    acacia_navigation2d::engine::bake_scene(&mut app.world, NavAgentTypeId::default()).unwrap();
    let full_center = transform.to_matrix().to_glam().transform_point2(Vec2::splat(0.5));
    let polygon_center = transform.to_matrix().to_glam().transform_point2(Vec2::new(1.2, 0.2));
    let polygon_bay = transform.to_matrix().to_glam().transform_point2(Vec2::new(1.8, 0.8));
    {
        let nav = app.world.resource::<NavigationWorld2D>();
        let mesh = acacia_navigation2d::engine::query(&nav, NavAgentTypeId::default())
            .unwrap()
            .nav_mesh();
        assert!(mesh.locate(full_center).is_none());
        assert!(mesh.locate(polygon_center).is_none());
        assert!(mesh.locate(polygon_bay).is_some());
        assert!(mesh.locate(Vec2::ZERO).is_some());
    }
    app.world
        .get_component_mut::<Rigidbody2D>(entity)
        .unwrap()
        .set_body_type(BodyType::Dynamic);
    acacia_navigation2d::engine::bake_scene(&mut app.world, NavAgentTypeId::default()).unwrap();
    let nav = app.world.resource::<NavigationWorld2D>();
    let mesh = acacia_navigation2d::engine::query(&nav, NavAgentTypeId::default())
        .unwrap()
        .nav_mesh();
    assert!(mesh.locate(full_center).is_some());
    assert!(mesh.locate(polygon_center).is_some());
}
