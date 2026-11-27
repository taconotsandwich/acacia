use acacia_app::{App, Time};
use acacia_core::AssetId;
use acacia_ecs::{FixedTimestep, GlobalTransform2D};
use acacia_loader::Handle;
use acacia_navigation::agent_type::AgentType;
use acacia_navigation::config::NavigationConfig;
use acacia_navigation2d::{NavMeshSource, NavigationPlugin2D, NavigationWorld2D};
use acacia_render2d::{PixelsPerUnit, Rect2, TextureAtlas};
use acacia_tilemap::{
    RectInt, TileCell, TileCollision, TileData, TileDef, TileNavigation, TileNavigationShape,
    Tilemap2D, TilemapPlugin, Tileset,
};
use glam::{IVec2, UVec2, Vec2};

fn tick(app: &mut App) {
    let timestep = app.world.resource_mut::<FixedTimestep>();
    timestep.accumulator = 1.0 / 60.0;
    timestep.delta_secs = 1.0 / 60.0;
    app.update();
}

#[test]
fn tile_navigation_sources_auto_bake_and_tile_edits_update_the_world_mesh() {
    let mut app = App::new();
    app.add_resource(Time::new());
    app.add_resource(FixedTimestep {
        max_iterations: 1,
        ..Default::default()
    });
    app.add_resource(PixelsPerUnit(16.0));
    app.add_plugin(TilemapPlugin);
    app.add_plugin(NavigationPlugin2D);
    app.world
        .register_component::<GlobalTransform2D>("GlobalTransform2D");
    app.world.resource_mut::<NavigationConfig>().agent_types = vec![AgentType {
        radius: 0.0,
        ..Default::default()
    }];
    let mut floor = TileDef::from_rect(Rect2::new(Vec2::ZERO, Vec2::splat(16.0)));
    floor.navigation = Some(TileNavigation {
        area: 3,
        shape: TileNavigationShape::Full,
    });
    let mut wall = floor.clone();
    wall.collision = Some(TileCollision::Full);
    let tileset = Handle::<Tileset>::new(AssetId::new());
    tileset.set_loading();
    tileset.set_loaded(Tileset {
        atlas: Handle::<TextureAtlas>::new(AssetId::new()),
        tile_size: UVec2::splat(16),
        tiles: vec![floor, wall],
    });
    let map = Tilemap2D::with_tiles(
        tileset,
        Handle::<TileData>::new(AssetId::new()),
        RectInt::new(IVec2::ZERO, IVec2::splat(32)),
        0,
        0,
        vec![TileCell::new(0); 1024],
    )
    .unwrap();
    let entity = app.world.spawn();
    app.world.add_component(entity, map);
    app.world.add_component(
        entity,
        GlobalTransform2D {
            position: Vec2::new(10.0, 20.0),
            scale: Vec2::splat(2.0),
            ..Default::default()
        },
    );
    tick(&mut app);
    assert_eq!(
        app.world
            .get_component::<NavMeshSource>(entity)
            .unwrap()
            .outlines
            .len(),
        1
    );
    tick(&mut app);
    {
        let nav = app.world.resource::<NavigationWorld2D>();
        let mesh = nav.get_query(0).unwrap().navmesh();
        assert_eq!(mesh.polygons().len(), 1);
        assert_eq!(
            mesh.bounds(),
            (Vec2::new(10.0, 20.0), Vec2::new(74.0, 84.0))
        );
        assert!(mesh.polygons().iter().all(|polygon| polygon.area == 3));
    }
    for cell in [
        IVec2::new(10, 10),
        IVec2::new(11, 10),
        IVec2::new(10, 11),
        IVec2::new(11, 11),
    ] {
        app.world
            .get_component_mut::<Tilemap2D>(entity)
            .unwrap()
            .set_tile(cell, TileCell::new(1))
            .unwrap();
    }
    tick(&mut app);
    assert_eq!(
        app.world
            .get_component::<NavMeshSource>(entity)
            .unwrap()
            .obstructions
            .len(),
        1
    );
    tick(&mut app);
    {
        let nav = app.world.resource::<NavigationWorld2D>();
        let mesh = nav.get_query(0).unwrap().navmesh();
        assert!(mesh.locate(Vec2::new(31.0, 41.0)).is_none());
        assert!(mesh.locate(Vec2::new(28.0, 41.0)).is_some());
        let path = nav.find_path(Vec2::new(28.0, 41.0), Vec2::new(38.0, 41.0), 0);
        assert!(path.is_complete());
        assert!(path.waypoints().len() > 2);
        assert!(
            !nav.raycast(Vec2::new(28.0, 41.0), Vec2::new(38.0, 41.0), 0)
                .unwrap()
                .hit
        );
    }
    app.world.set_component_enabled::<Tilemap2D>(entity, false);
    tick(&mut app);
    assert!(app.world.get_component::<NavMeshSource>(entity).is_none());
    tick(&mut app);
    assert!(
        app.world
            .resource::<NavigationWorld2D>()
            .loaded_agent_types()
            .is_empty()
    );
}
