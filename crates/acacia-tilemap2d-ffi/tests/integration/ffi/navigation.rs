use super::*;
use acacia_core::engine::EntityBits;
use acacia_tilemap::{TileNavigation2D, TileNavigationShape2D};
use acacia_tilemap2d_ffi::{acacia_tilemap2d_cell_has_navigation, acacia_tilemap2d_tile_has_navigation};

fn navigation_defs() -> Vec<TileDef2D> {
    let mut full = open_def();
    full.navigation = Some(TileNavigation2D {
        area: 2,
        shape: TileNavigationShape2D::Full,
    });
    let mut polygon = solid_def();
    polygon.navigation = Some(TileNavigation2D {
        area: 0,
        shape: TileNavigationShape2D::Polygons(vec![vec![Vec2::ZERO, Vec2::X, Vec2::Y]]),
    });
    vec![full, polygon, solid_def()]
}

fn query(call: impl FnOnce(Out<'_, u8>) -> StatusCode) -> (StatusCode, u8) {
    let mut has = Slot::new(u8::MAX);
    let status = call(has.out());
    (status, has.get())
}

#[test]
fn navigation_queries_read_full_polygon_and_absent_data_without_a_navigation_feature() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let tileset = loaded_tileset_handle(UVec2::splat(16), navigation_defs());
        let entity = spawn_tilemap_in(
            tileset.clone(),
            rect(-2, 3, 5, 1),
            vec![
                TileCell2D::new(0),
                TileCell2D::transformed(1, true, true, true),
                TileCell2D::new(2),
                TileCell2D::EMPTY,
                TileCell2D::new(99),
            ],
        );
        for (id, expected) in [(0, 1), (1, 1), (2, 0)] {
            assert_eq!(
                query(|out| acacia_tilemap2d_tile_has_navigation(entity, id, out)),
                (StatusCode::Ok, expected)
            );
        }
        for (x, expected) in [(-2, 1), (-1, 1), (0, 0), (1, 0), (2, 0), (3, 0)] {
            assert_eq!(
                query(|out| acacia_tilemap2d_cell_has_navigation(entity, x, 3, out)),
                (StatusCode::Ok, expected)
            );
            scope.with_mut(|world| {
                let tilemap = world
                    .get_component::<Tilemap2D>(acacia_core::Entity::from(entity))
                    .unwrap();
                assert_eq!(
                    tilemap.cell_has_navigation(Vector2Int::new(x, 3), &tileset.get().unwrap()),
                    expected == 1
                );
            });
        }
        for id in [-1, 3, i32::MAX] {
            assert_eq!(
                query(|out| acacia_tilemap2d_tile_has_navigation(entity, id, out)),
                (StatusCode::InvalidArgument, u8::MAX)
            );
        }
    })
    .expect("no world is bound");
}

#[test]
fn navigation_queries_validate_outputs_entities_components_and_assets() {
    assert_eq!(
        query(|out| acacia_tilemap2d_tile_has_navigation(FfiEntity::from(acacia_core::Entity::PLACEHOLDER), 0, out)),
        (StatusCode::InternalError, u8::MAX)
    );
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        assert_eq!(
            acacia_tilemap2d_cell_has_navigation(entity, 0, 0, Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_tilemap2d_tile_has_navigation(entity, 0, Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            query(|out| acacia_tilemap2d_cell_has_navigation(entity, 0, 0, out)),
            (StatusCode::ComponentNotFound, u8::MAX)
        );
        let unloaded = spawn_tilemap(Handle::new(AssetId::new()), UVec2::ONE, vec![TileCell2D::EMPTY]);
        assert_eq!(
            query(|out| acacia_tilemap2d_cell_has_navigation(unloaded, 0, 0, out)),
            (StatusCode::InvalidArgument, u8::MAX)
        );
        assert_eq!(
            query(|out| acacia_tilemap2d_tile_has_navigation(unloaded, 0, out)),
            (StatusCode::InvalidArgument, u8::MAX)
        );
        with_world_mut(|world| {
            world.despawn(acacia_core::Entity::from(entity));
        });
        assert_eq!(
            query(|out| acacia_tilemap2d_tile_has_navigation(entity, 0, out)),
            (StatusCode::EntityDead, u8::MAX)
        );
    })
    .expect("no world is bound");
}

#[test]
fn navigation_cell_query_observes_deferred_set_clear_and_growth() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let tileset = loaded_tileset_handle(UVec2::splat(16), navigation_defs());
        let entity = spawn_tilemap(tileset, UVec2::ONE, vec![TileCell2D::new(2)]);
        enter_deferred();
        begin_script_overlay();
        assert_eq!(acacia_tilemap2d_set_tile(entity, -3, 2, 1, 0, 0), StatusCode::Ok);
        assert_eq!(acacia_tilemap2d_set_tile(entity, 0, 0, 0, 0, 0), StatusCode::Ok);
        assert_eq!(
            query(|out| acacia_tilemap2d_cell_has_navigation(entity, -3, 2, out)),
            (StatusCode::Ok, 1)
        );
        assert_eq!(
            query(|out| acacia_tilemap2d_cell_has_navigation(entity, 0, 0, out)),
            (StatusCode::Ok, 1)
        );
        assert_eq!(acacia_tilemap2d_set_tile(entity, 0, 0, -1, 0, 0), StatusCode::Ok);
        assert_eq!(
            query(|out| acacia_tilemap2d_cell_has_navigation(entity, 0, 0, out)),
            (StatusCode::Ok, 0)
        );
        scope.with_mut(|world| {
            let tilemap = world
                .get_component::<Tilemap2D>(acacia_core::Entity::from(entity))
                .unwrap();
            assert_eq!(tilemap.get_tile(Vector2Int::ZERO), TileCell2D::new(2));
            assert!(tilemap.get_tile(Vector2Int::new(-3, 2)).is_empty());
        });
        end_script_overlay();
        exit_deferred();
        scope.with_mut(flush_core_commands);
        assert_eq!(
            query(|out| acacia_tilemap2d_cell_has_navigation(entity, -3, 2, out)),
            (StatusCode::Ok, 1)
        );
        assert_eq!(
            query(|out| acacia_tilemap2d_cell_has_navigation(entity, 0, 0, out)),
            (StatusCode::Ok, 0)
        );
    })
    .expect("no world is bound");
    reset_dispatch_state();
}
