//! Staggered and hexagonal layers build one shape per solid tile, at the
//! tile's own cell.

use super::*;
use acacia_core::Vector2Int;
use acacia_core::engine::{ToGlam, ToScript};
use acacia_tilemap_core::{TilemapStaggerAxis, TilemapStaggerIndex};

fn hex_tilemap(bounds: RectInt, tiles: Vec<TileCell2D>, tileset: Handle<Tileset2D>) -> Tilemap2D {
    tilemap_in(bounds, tiles, tileset)
        .with_projection(TilemapProjection::Hexagonal)
        .with_stagger_axis(TilemapStaggerAxis::Y)
        .with_stagger_index(TilemapStaggerIndex::Odd)
        .with_hex_side_length(8)
}

fn polygon(world: &World, child: Entity) -> Vec<Vec2> {
    match world.get_component::<Collider2D>(child).unwrap().shape() {
        ColliderShape2D::Polygon { vertices, .. } => vertices.clone().to_glam(),
        other => panic!("expected a polygon, got {other:?}"),
    }
}

#[test]
fn solid_hexagons_stay_one_polygon_each_at_their_cell_centres() {
    let mut world = setup_world();
    // 16x16 px pointy hexagons with an 8 px side at ppu 100: rows step
    // 0.12 down and odd rows shift 0.08 right.
    let (tileset, _) = loaded_tileset(UVec2::new(16, 16), vec![def_full()]);
    let bounds = RectInt::new(Vector2Int::new(-1, 0), Vector2Int::new(2, 2));
    let e = spawn_tilemap_in(&mut world, hex_tilemap(bounds, vec![TileCell2D::new(0); 4], tileset));
    world.add_component(e, make_static_body());

    generate_tilemap_2d_colliders_system(&mut world);

    let kids = collider_children(&world, e);
    assert_eq!(kids.len(), 4, "hexagons never merge");
    let mut positions: Vec<Vec2> = kids
        .iter()
        .map(|&kid| {
            world
                .get_component::<Transform2D>(kid)
                .unwrap()
                .local_position()
                .to_glam()
        })
        .collect();
    positions.sort_by(|a, b| (b.y, a.x).partial_cmp(&(a.y, b.x)).unwrap());
    let expected = [
        Vec2::new(-0.16, 0.0),
        Vec2::new(0.0, 0.0),
        Vec2::new(-0.08, -0.12),
        Vec2::new(0.08, -0.12),
    ];
    for (actual, expected) in positions.into_iter().zip(expected) {
        assert_vec2_eq(actual, expected, "hexagon centre");
    }
    let outline = polygon(&world, kids[0]);
    assert_eq!(outline.len(), 6);
    assert_vec2_eq(outline[0], Vec2::new(0.08, -0.04), "right lower corner");
    assert_vec2_eq(outline[2], Vec2::new(0.0, 0.08), "top corner");
}

#[test]
fn staggered_diamonds_stay_one_polygon_each() {
    let mut world = setup_world();
    let (tileset, _) = loaded_tileset(UVec2::new(16, 8), vec![def_full()]);
    let bounds = RectInt::new(Vector2Int::ZERO, Vector2Int::new(3, 1));
    let tilemap = tilemap_in(bounds, vec![TileCell2D::new(0); 3], tileset)
        .with_projection(TilemapProjection::Staggered)
        .with_stagger_axis(TilemapStaggerAxis::X);
    let e = spawn_tilemap_in(&mut world, tilemap);
    world.add_component(e, make_static_body());

    generate_tilemap_2d_colliders_system(&mut world);

    let kids = collider_children(&world, e);
    assert_eq!(kids.len(), 3);
    for kid in kids {
        assert_eq!(polygon(&world, kid).len(), 4, "a diamond per cell");
    }
}

#[test]
fn hexagon_shape_tiles_start_at_their_cell_box_corner() {
    let mut world = setup_world();
    let (tileset, _) = loaded_tileset(
        UVec2::new(16, 16),
        vec![def_shape(vec![Vec2::ZERO, Vec2::new(16.0, 0.0), Vec2::new(8.0, 16.0)])],
    );
    let bounds = RectInt::new(Vector2Int::new(0, 1), Vector2Int::ONE);
    let e = spawn_tilemap_in(&mut world, hex_tilemap(bounds, vec![TileCell2D::new(0)], tileset));
    world.add_component(e, make_static_body());

    generate_tilemap_2d_colliders_system(&mut world);

    let kids = collider_children(&world, e);
    assert_eq!(kids.len(), 1);
    let pos = world.get_component::<Transform2D>(kids[0]).unwrap().local_position();
    // Cell (0, 1) centres at (0.08, -0.12); its box starts half a tile
    // below and left of it.
    assert_vec2_eq(pos.to_glam(), Vec2::new(0.0, -0.2), "box min corner of cell (0, 1)");
}

/// The local positions of `e`'s collider children, left to right.
fn collider_positions(world: &World, e: Entity) -> Vec<Vec2> {
    let mut positions: Vec<Vec2> = collider_children(world, e)
        .into_iter()
        .map(|kid| {
            world
                .get_component::<Transform2D>(kid)
                .unwrap()
                .local_position()
                .to_glam()
        })
        .collect();
    positions.sort_by(|a, b| a.x.total_cmp(&b.x));
    positions
}

#[test]
fn every_layout_setting_moves_the_colliders_to_the_new_cell_centres() {
    let mut world = setup_world();
    let (handle, _) = loaded_tileset(UVec2::new(16, 16), vec![def_full()]);
    let tileset = handle.get().expect("the tileset is loaded");
    let bounds = RectInt::new(Vector2Int::new(0, 1), Vector2Int::new(2, 1));
    let e = spawn_tilemap_in(&mut world, hex_tilemap(bounds, vec![TileCell2D::new(0); 2], handle));
    world.add_component(e, make_static_body());
    generate_tilemap_2d_colliders_system(&mut world);
    let mut before = collider_positions(&world, e);
    assert_vec2_eq(before[0], Vec2::new(0.08, -0.12), "odd row shifts right");

    /// A layout setting and the write that changes it.
    type Change = (&'static str, fn(&mut Tilemap2D));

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
        change(&mut world.get_component_mut::<Tilemap2D>(e).unwrap());
        generate_tilemap_2d_colliders_system(&mut world);

        let after = collider_positions(&world, e);
        assert_ne!(after, before, "{setting} moves the colliders");
        let tilemap = world.get_component::<Tilemap2D>(e).unwrap();
        let mut centres: Vec<Vec2> = [IVec2::new(0, 1), IVec2::new(1, 1)]
            .map(|cell| tilemap.tile_to_local(cell.to_script(), &tileset, 100.0))
            .to_vec()
            .to_glam();
        centres.sort_by(|a, b| a.x.total_cmp(&b.x));
        assert_eq!(after.len(), centres.len());
        for (actual, expected) in after.iter().zip(centres) {
            assert_vec2_eq(*actual, expected, setting);
        }
        before = after;
    }
}
