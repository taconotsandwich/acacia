use crate::engine::tilemap2d::Tilemap2DHandles;
use acacia_core::engine::ToScript;
use acacia_core::{AssetId, Entity, Rect, RectInt, Vector2, Vector2Int};
use acacia_ecs::World;
use acacia_loader::Handle;
use acacia_navigation2d::NavMeshSource2D;
use acacia_render2d::{PixelsPerUnit, TextureAtlas};
use glam::{IVec2, UVec2, Vec2};

use super::{register_components, tilemap_navigation_sources_system};
use crate::{
    TileCell2D, TileCollision2D, TileData2D, TileDef2D, TileNavigation2D, TileNavigationShape2D, Tilemap2D,
    TilemapProjection, Tileset2D,
};

fn world() -> World {
    let mut world = World::new();
    world.register_component::<Tilemap2D>("Tilemap2D");
    register_components(&mut world);
    world.insert_resource(PixelsPerUnit::new(16.0));
    world
}

fn full(area: u8) -> TileDef2D {
    let mut def = TileDef2D::from_rect(Rect::from_min_max(Vector2::ZERO, Vector2::splat(16.0)));
    def.navigation = Some(TileNavigation2D {
        area,
        shape: TileNavigationShape2D::Full,
    });
    def
}

fn tileset(defs: Vec<TileDef2D>, tile_size: UVec2) -> Tileset2D {
    crate::engine::tilemap2d::new_tileset_2d(Handle::<TextureAtlas>::new(AssetId::new()), tile_size, defs)
}

fn spawn(world: &mut World, bounds: RectInt, cells: Vec<TileCell2D>, defs: Vec<TileDef2D>, tile_size: UVec2) -> Entity {
    let handle = Handle::<Tileset2D>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, tileset(defs, tile_size));
    let map = Tilemap2D::default()
        .with_tileset_handle(handle)
        .with_tile_data_handle(Handle::<TileData2D>::new(AssetId::new()))
        .with_cells(TileData2D::new(bounds, cells).unwrap());
    let entity = world.spawn();
    world.add_component(entity, map);
    entity
}

fn source(world: &World, entity: Entity) -> NavMeshSource2D {
    world.get_component::<NavMeshSource2D>(entity).unwrap().clone()
}

#[test]
fn a_full_32_by_32_map_produces_one_quad_and_areas_merge_separately() {
    let mut world = world();
    let large = spawn(
        &mut world,
        RectInt::new(Vector2Int::ZERO, IVec2::splat(32).to_script()),
        vec![TileCell2D::new(0); 1024],
        vec![full(3)],
        UVec2::splat(16),
    );
    let areas = spawn(
        &mut world,
        RectInt::new(Vector2Int::new(-2, 3), Vector2Int::new(2, 1)),
        vec![TileCell2D::new(0), TileCell2D::new(1)],
        vec![full(3), full(5)],
        UVec2::splat(16),
    );
    tilemap_navigation_sources_system(&mut world);
    let large = source(&world, large);
    assert_eq!(large.outlines.len(), 1);
    assert_eq!(large.outlines[0].area.value(), 3);
    assert_eq!(
        large.outlines[0].points,
        vec![
            Vec2::ZERO,
            Vec2::new(32.0, 0.0),
            Vec2::splat(32.0),
            Vec2::new(0.0, 32.0)
        ]
    );
    let areas = source(&world, areas);
    assert_eq!(areas.outlines.len(), 2);
    assert_eq!(areas.outlines[0].area.value(), 3);
    assert_eq!(areas.outlines[1].area.value(), 5);
    assert_eq!(
        areas.outlines[0].points,
        vec![
            Vec2::new(-2.0, 3.0),
            Vec2::new(-1.0, 3.0),
            Vec2::new(-1.0, 4.0),
            Vec2::new(-2.0, 4.0)
        ]
    );
    assert_eq!(
        areas.outlines[1].points,
        vec![
            Vec2::new(-1.0, 3.0),
            Vec2::new(0.0, 3.0),
            Vec2::new(0.0, 4.0),
            Vec2::new(-1.0, 4.0)
        ]
    );
}

#[test]
fn custom_navigation_and_collision_use_cell_flips_and_pixel_coordinates() {
    let mut world = world();
    let points = vec![Vec2::ZERO, Vec2::new(16.0, 0.0), Vec2::new(0.0, 8.0)];
    let mut def = full(7);
    def.navigation.as_mut().unwrap().shape = TileNavigationShape2D::Polygons(vec![points.clone()]);
    def.collision = Some(TileCollision2D::Shape(points));
    let entity = spawn(
        &mut world,
        RectInt::new(Vector2Int::new(1, 2), Vector2Int::ONE),
        vec![TileCell2D::transformed(0, true, false, true)],
        vec![def],
        UVec2::new(16, 8),
    );
    tilemap_navigation_sources_system(&mut world);
    let source = source(&world, entity);
    let expected = vec![Vec2::new(2.0, 1.0), Vec2::new(2.0, 1.5), Vec2::new(1.0, 1.0)];
    assert_eq!(source.outlines.len(), 1);
    assert_eq!(source.outlines[0].area.value(), 7);
    assert_eq!(source.outlines[0].points, expected);
    assert_eq!(source.obstructions, vec![expected]);
}

#[test]
fn isometric_full_tiles_and_collisions_use_the_same_diamond() {
    let mut world = world();
    let mut def = full(3);
    def.collision = Some(TileCollision2D::Full);
    let entity = spawn(
        &mut world,
        RectInt::new(Vector2Int::new(-2, 1), Vector2Int::ONE),
        vec![TileCell2D::new(0)],
        vec![def],
        UVec2::new(16, 8),
    );
    world
        .get_component_mut::<Tilemap2D>(entity)
        .unwrap()
        .set_projection(TilemapProjection::Isometric);
    tilemap_navigation_sources_system(&mut world);
    let source = source(&world, entity);
    let expected = vec![
        Vec2::new(-1.5, 0.5),
        Vec2::new(-2.0, 0.25),
        Vec2::new(-1.5, 0.0),
        Vec2::new(-1.0, 0.25),
    ];
    assert_eq!(source.outlines[0].points, expected);
    assert_eq!(source.obstructions, vec![expected]);
}

#[test]
fn hexagonal_full_tiles_and_collisions_keep_one_hexagon_per_cell() {
    let mut world = world();
    let mut def = full(4);
    def.collision = Some(TileCollision2D::Full);
    let entity = spawn(
        &mut world,
        RectInt::new(Vector2Int::new(0, 0), Vector2Int::new(2, 1)),
        vec![TileCell2D::new(0); 2],
        vec![def],
        UVec2::new(32, 32),
    );
    {
        let mut map = world.get_component_mut::<Tilemap2D>(entity).unwrap();
        map.set_projection(TilemapProjection::Hexagonal);
        map.set_hex_side_length(16);
    }
    tilemap_navigation_sources_system(&mut world);
    let source = source(&world, entity);
    // 32 px pointy hexagons with a 16 px side at 16 px per unit.
    let hexagon = |x: f32| {
        vec![
            Vec2::new(x + 1.0, -0.5),
            Vec2::new(x + 1.0, 0.5),
            Vec2::new(x, 1.0),
            Vec2::new(x - 1.0, 0.5),
            Vec2::new(x - 1.0, -0.5),
            Vec2::new(x, -1.0),
        ]
    };
    assert_eq!(source.outlines.len(), 2, "hexagons never merge");
    assert!(source.outlines.iter().all(|outline| outline.area.value() == 4));
    assert_eq!(source.outlines[0].points, hexagon(0.0));
    assert_eq!(source.outlines[1].points, hexagon(2.0));
    assert_eq!(source.obstructions, vec![hexagon(0.0), hexagon(2.0)]);
}

#[test]
fn tile_asset_projection_and_scale_changes_replace_sources_and_missing_assets_clear_them() {
    let mut world = world();
    let entity = spawn(
        &mut world,
        RectInt::new(Vector2Int::ZERO, Vector2Int::ONE),
        vec![TileCell2D::new(0)],
        vec![full(3)],
        UVec2::splat(16),
    );
    tilemap_navigation_sources_system(&mut world);
    world
        .get_component_mut::<Tilemap2D>(entity)
        .unwrap()
        .set_tile(Vector2Int::ZERO, TileCell2D::EMPTY)
        .unwrap();
    tilemap_navigation_sources_system(&mut world);
    assert!(source(&world, entity).outlines.is_empty());
    world
        .get_component_mut::<Tilemap2D>(entity)
        .unwrap()
        .set_tile(Vector2Int::ZERO, TileCell2D::new(0))
        .unwrap();
    let handle = world
        .get_component::<Tilemap2D>(entity)
        .unwrap()
        .tileset_handle()
        .clone();
    assert!(acacia_loader::engine::handle_reload_with(
        &handle,
        tileset(vec![full(5)], UVec2::splat(32))
    ));
    tilemap_navigation_sources_system(&mut world);
    assert_eq!(source(&world, entity).outlines[0].area.value(), 5);
    assert_eq!(source(&world, entity).outlines[0].points[2], Vec2::splat(2.0));
    *world.resource_mut::<PixelsPerUnit>() = PixelsPerUnit::new(32.0);
    tilemap_navigation_sources_system(&mut world);
    assert_eq!(source(&world, entity).outlines[0].points[2], Vec2::ONE);
    world
        .get_component_mut::<Tilemap2D>(entity)
        .unwrap()
        .set_projection(TilemapProjection::Isometric);
    tilemap_navigation_sources_system(&mut world);
    assert_eq!(
        source(&world, entity).outlines[0].points,
        vec![
            Vec2::new(0.0, 0.5),
            Vec2::new(-0.5, 0.0),
            Vec2::new(0.0, -0.5),
            Vec2::new(0.5, 0.0)
        ]
    );
    world
        .get_component_mut::<Tilemap2D>(entity)
        .unwrap()
        .set_tileset_handle(Handle::new(AssetId::new()));
    tilemap_navigation_sources_system(&mut world);
    assert!(world.get_component::<NavMeshSource2D>(entity).is_none());
}

#[test]
fn inactive_removed_and_disabled_tilemaps_leave_no_owned_source() {
    let mut world = world();
    let entity = spawn(
        &mut world,
        RectInt::new(Vector2Int::ZERO, Vector2Int::ONE),
        vec![TileCell2D::new(0)],
        vec![full(0)],
        UVec2::splat(16),
    );
    tilemap_navigation_sources_system(&mut world);
    world.set_component_enabled::<Tilemap2D>(entity, false);
    tilemap_navigation_sources_system(&mut world);
    assert!(world.get_component::<NavMeshSource2D>(entity).is_none());
    world.set_component_enabled::<Tilemap2D>(entity, true);
    tilemap_navigation_sources_system(&mut world);
    assert_eq!(source(&world, entity).outlines.len(), 1);
    world.set_active(entity, false);
    tilemap_navigation_sources_system(&mut world);
    assert!(world.get_component::<NavMeshSource2D>(entity).is_none());
    world.set_active(entity, true);
    tilemap_navigation_sources_system(&mut world);
    assert_eq!(source(&world, entity).outlines.len(), 1);
    world.remove_component::<Tilemap2D>(entity);
    tilemap_navigation_sources_system(&mut world);
    assert!(world.get_component::<NavMeshSource2D>(entity).is_none());
}
