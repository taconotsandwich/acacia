//! An edit replaces the colliders it changes and leaves the others alone, on
//! every layout.

use super::*;
use acacia_core::engine::ToScript;

const SIZE: UVec2 = UVec2::new(7, 6);

/// Solid tiles, tiles with a shape of their own and one without collision.
fn tiles() -> Vec<TileCell2D> {
    let tile = |index: u32| match index % 11 {
        3 => TileCell2D::new(1),
        7 => TileCell2D::new(2),
        _ => TileCell2D::new(0),
    };
    (0..SIZE.x * SIZE.y).map(tile).collect()
}

fn tileset() -> Handle<Tileset2D> {
    let triangle = vec![Vec2::ZERO, Vec2::new(16.0, 0.0), Vec2::new(8.0, 16.0)];
    loaded_tileset(
        UVec2::splat(16),
        vec![def_full(), def_shape(triangle), def_no_collision()],
    )
    .0
}

fn spawn(
    world: &mut World,
    projection: TilemapProjection,
    tiles: Vec<TileCell2D>,
    tileset: Handle<Tileset2D>,
) -> Entity {
    let tilemap = tilemap_at_origin(SIZE, tiles, tileset)
        .with_projection(projection)
        .with_hex_side_length(8);
    let entity = spawn_tilemap_in(world, tilemap);
    world.add_component(entity, make_static_body());
    entity
}

/// Where each collider of `tilemap` stands and its shape, in no order.
fn colliders(world: &World, tilemap: Entity) -> Vec<String> {
    let describe = |child: Entity| {
        let position = world.get_component::<Transform2D>(child).unwrap().local_position();
        let collider = world.get_component::<Collider2D>(child).unwrap();
        format!("{position:?} {:?}", collider.shape())
    };
    let mut colliders: Vec<String> = collider_children(world, tilemap).into_iter().map(describe).collect();
    colliders.sort();
    colliders
}

#[test]
fn edited_maps_have_the_colliders_of_maps_built_that_way() {
    for projection in [
        TilemapProjection::Orthogonal,
        TilemapProjection::Isometric,
        TilemapProjection::Staggered,
        TilemapProjection::Hexagonal,
    ] {
        let mut world = setup_world();
        let tileset = tileset();
        let mut tiles = tiles();
        let edited = spawn(&mut world, projection, tiles.clone(), tileset.clone());
        generate_tilemap_2d_colliders_system(&mut world);

        let edits = [
            (UVec2::new(4, 2), TileCell2D::EMPTY),
            (UVec2::new(4, 2), TileCell2D::new(1)),
            (UVec2::new(4, 2), TileCell2D::transformed(1, true, false, false)),
            (UVec2::ZERO, TileCell2D::new(2)),
            (SIZE - 1, TileCell2D::new(1)),
            (UVec2::new(4, 2), TileCell2D::new(0)),
        ];
        for (cell, tile) in edits {
            tiles[(cell.y * SIZE.x + cell.x) as usize] = tile;
            let mut tilemap = world.get_component_mut::<Tilemap2D>(edited).unwrap();
            tilemap.set_tile(cell.as_ivec2().to_script(), tile).unwrap();
            let fresh = spawn(&mut world, projection, tiles.clone(), tileset.clone());
            generate_tilemap_2d_colliders_system(&mut world);
            assert_eq!(
                colliders(&world, edited),
                colliders(&world, fresh),
                "{projection:?}: {tile:?} at {cell}"
            );
            world.despawn_recursive(fresh);
        }
    }
}

#[test]
fn an_edit_replaces_only_the_collider_of_its_cell() {
    for projection in [TilemapProjection::Staggered, TilemapProjection::Hexagonal] {
        let mut world = setup_world();
        let entity = spawn(&mut world, projection, tiles(), tileset());
        generate_tilemap_2d_colliders_system(&mut world);
        let before = collider_children(&world, entity);

        let mut edit = |tile| {
            let mut tilemap = world.get_component_mut::<Tilemap2D>(entity).unwrap();
            tilemap.set_tile(Vector2Int::new(3, 2), tile).unwrap();
            generate_tilemap_2d_colliders_system(&mut world);
            collider_children(&world, entity)
        };
        let without = edit(TileCell2D::EMPTY);
        assert_eq!(without.len(), before.len() - 1);
        assert!(without.iter().all(|child| before.contains(child)));
        let with_shape = edit(TileCell2D::new(1));
        assert_eq!(with_shape.len(), before.len());
        assert!(without.iter().all(|child| with_shape.contains(child)));
    }
}

#[test]
fn a_collider_something_else_removed_comes_back_with_the_next_edit() {
    let mut world = setup_world();
    let entity = spawn(&mut world, TilemapProjection::Hexagonal, tiles(), tileset());
    generate_tilemap_2d_colliders_system(&mut world);
    let before = colliders(&world, entity);
    let removed = collider_children(&world, entity)[5];
    world.despawn_recursive(removed);

    let set = |world: &mut World, tile| {
        let mut tilemap = world.get_component_mut::<Tilemap2D>(entity).unwrap();
        tilemap.set_tile(Vector2Int::ZERO, tile).unwrap();
        generate_tilemap_2d_colliders_system(world);
    };
    set(&mut world, TileCell2D::EMPTY);
    set(&mut world, TileCell2D::new(0));
    assert_eq!(colliders(&world, entity), before);
}
