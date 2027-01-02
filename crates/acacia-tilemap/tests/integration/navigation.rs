use acacia_app::{App, Time};
use acacia_core::engine::ToScript;
use acacia_core::{AssetId, Rect, RectInt, Vector2, Vector2Int};
use acacia_ecs::{FixedTimestep, WorldTransform2D};
use acacia_loader::Handle;
use acacia_navigation::agent_type::{AgentType, NavAgentTypeId};
use acacia_navigation::settings::NavigationSettings;
use acacia_navigation2d::{NavMeshSource2D, NavigationPlugin2D, NavigationWorld2D};
use acacia_render2d::{PixelsPerUnit, TextureAtlas};
use acacia_tilemap::engine::tilemap2d::Tilemap2DHandles;
use acacia_tilemap::{
    TileCell2D, TileCollision2D, TileData2D, TileDef2D, TileNavigation2D, TileNavigationShape2D, Tilemap2D,
    TilemapPlugin2D, Tileset2D,
};
use glam::{IVec2, UVec2, Vec2};

fn tick(app: &mut App) {
    let mut timestep = app.world.resource_mut::<FixedTimestep>();
    timestep.accumulator = 1.0 / 60.0;
    timestep.delta_secs = 1.0 / 60.0;
    app.update();
}

#[test]
fn tile_navigation_sources_auto_bake_and_tile_edits_update_the_world_mesh() {
    let mut app = App::new();
    app.add_resource(acacia_app::engine::TimeState::new().into_time());
    app.add_resource(FixedTimestep {
        max_iterations: 1,
        ..Default::default()
    });
    app.add_resource(PixelsPerUnit::new(16.0));
    app.add_plugin(TilemapPlugin2D);
    app.add_plugin(NavigationPlugin2D);
    app.world.register_component::<WorldTransform2D>("WorldTransform2D");
    app.world.resource_mut::<NavigationSettings>().agent_types = vec![AgentType {
        radius: 0.0,
        ..Default::default()
    }];
    let mut floor = TileDef2D::from_rect(Rect::from_min_max(Vector2::ZERO, Vector2::splat(16.0)));
    floor.navigation = Some(TileNavigation2D {
        area: 3,
        shape: TileNavigationShape2D::Full,
    });
    let mut wall = floor.clone();
    wall.collision = Some(TileCollision2D::Full);
    let tileset = Handle::<Tileset2D>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&tileset);
    acacia_loader::engine::handle_set_loaded(
        &tileset,
        acacia_tilemap::engine::tilemap2d::new_tileset_2d(
            Handle::<TextureAtlas>::new(AssetId::new()),
            UVec2::splat(16),
            vec![floor, wall],
        ),
    );
    let map = Tilemap2D::default()
        .with_tileset_handle(tileset)
        .with_tile_data_handle(Handle::<TileData2D>::new(AssetId::new()))
        .with_cells(
            TileData2D::new(
                RectInt::new(Vector2Int::ZERO, IVec2::splat(32).to_script()),
                vec![TileCell2D::new(0); 1024],
            )
            .unwrap(),
        );
    let entity = app.world.spawn();
    app.world.add_component(entity, map);
    app.world.add_component(
        entity,
        acacia_ecs::Transform2D::identity()
            .with_local_position(Vector2::new(10.0, 20.0))
            .with_local_scale(Vector2::splat(2.0))
            .to_world(),
    );
    tick(&mut app);
    assert_eq!(
        app.world
            .get_component::<NavMeshSource2D>(entity)
            .unwrap()
            .outlines
            .len(),
        1
    );
    tick(&mut app);
    {
        let nav = app.world.resource::<NavigationWorld2D>();
        let mesh = acacia_navigation2d::engine::query(&nav, NavAgentTypeId::new(0))
            .unwrap()
            .nav_mesh();
        assert_eq!(mesh.polygons().len(), 1);
        assert_eq!(mesh.bounds(), (Vec2::new(10.0, 20.0), Vec2::new(74.0, 84.0)));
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
            .set_tile(cell.to_script(), TileCell2D::new(1))
            .unwrap();
    }
    tick(&mut app);
    assert_eq!(
        app.world
            .get_component::<NavMeshSource2D>(entity)
            .unwrap()
            .obstructions
            .len(),
        1
    );
    tick(&mut app);
    {
        let nav = app.world.resource::<NavigationWorld2D>();
        let mesh = acacia_navigation2d::engine::query(&nav, NavAgentTypeId::new(0))
            .unwrap()
            .nav_mesh();
        assert!(mesh.locate(Vec2::new(31.0, 41.0)).is_none());
        assert!(mesh.locate(Vec2::new(28.0, 41.0)).is_some());
        let path = nav.find_path(
            Vector2::new(28.0, 41.0),
            Vector2::new(38.0, 41.0),
            NavAgentTypeId::new(0),
        );
        assert!(path.is_complete());
        assert!(path.waypoints().len() > 2);
        assert!(
            nav.raycast(
                Vector2::new(28.0, 41.0),
                Vector2::new(38.0, 41.0),
                NavAgentTypeId::new(0)
            )
            .is_some()
        );
    }
    app.world.set_component_enabled::<Tilemap2D>(entity, false);
    tick(&mut app);
    assert!(app.world.get_component::<NavMeshSource2D>(entity).is_none());
    tick(&mut app);
    assert!(
        app.world
            .resource::<NavigationWorld2D>()
            .loaded_agent_types()
            .is_empty()
    );
}
