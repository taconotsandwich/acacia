use super::test_support::*;
use super::*;
use acacia_app::{SortLayer, SortOrder};
use acacia_core::engine::ToGlam;
use acacia_core::{AssetId, RectInt, Vector2Int};
use acacia_ecs::World;
use acacia_loader::Handle;
use glam::{IVec2, UVec2, Vec2};

use crate::{TileCell2D, tileset::Tileset2D};
use acacia_physics2d::Rigidbody2D;

mod stagger;

// ---- 10x10 all-solid → exactly one box ---------------------------------

#[test]
fn merges_all_solid_10x10_into_one_box() {
    let mut world = setup_world();
    let (tileset, _) = loaded_tileset(UVec2::new(16, 16), vec![def_full()]);
    let e = spawn_tilemap(&mut world, vec![TileCell2D::new(0); 100], UVec2::new(10, 10), tileset);
    world.add_component(e, make_static_body());

    generate_tilemap_2d_colliders_system(&mut world);

    let kids = collider_children(&world, e);
    assert_eq!(kids.len(), 1, "expected exactly one merged box");
    let collider = world.get_component::<Collider2D>(kids[0]).expect("collider on child");
    match collider.shape() {
        ColliderShape2D::Box { half_extents, .. } => {
            // tile_size 16 / ppu 100 = 0.16 per tile; 10 tiles → half = 5 tiles.
            assert!((half_extents.x - 5.0 * 0.16).abs() < 1e-5);
            assert!((half_extents.y - 5.0 * 0.16).abs() < 1e-5);
        }
        other => panic!("expected Box, got {other:?}"),
    }
}

// ---- custom Shape tiles stay individual polygons -----------------------

#[test]
fn custom_shapes_emit_individual_polygons() {
    let mut world = setup_world();
    let triangle = vec![Vec2::new(0.0, 0.0), Vec2::new(16.0, 0.0), Vec2::new(8.0, 16.0)];
    let (tileset, _) = loaded_tileset(UVec2::new(16, 16), vec![def_shape(triangle.clone())]);
    let e = spawn_tilemap(
        &mut world,
        vec![TileCell2D::new(0), TileCell2D::new(0)],
        UVec2::new(2, 1),
        tileset,
    );
    world.add_component(e, make_static_body());

    generate_tilemap_2d_colliders_system(&mut world);

    let kids = collider_children(&world, e);
    assert_eq!(kids.len(), 2, "two polygon children, no merge");
    for child in kids {
        let collider = world.get_component::<Collider2D>(child).unwrap();
        match collider.shape() {
            ColliderShape2D::Polygon { vertices, .. } => {
                assert_eq!(vertices.len(), 3);
                // Vertices scaled by 1/ppu = 1/100 → first vertex at (0, 0)
                // remains (0, 0); last at (8/100, 16/100).
                assert!((vertices[2].x - 0.08).abs() < 1e-5);
                assert!((vertices[2].y - 0.16).abs() < 1e-5);
            }
            other => panic!("expected Polygon, got {other:?}"),
        }
    }
}

#[test]
fn custom_shape_vertices_follow_cell_transforms() {
    let mut world = setup_world();
    let triangle = vec![Vec2::new(0.0, 0.0), Vec2::new(16.0, 0.0), Vec2::new(8.0, 16.0)];
    let (tileset, _) = loaded_tileset(UVec2::splat(16), vec![def_shape(triangle)]);
    let e = spawn_tilemap(
        &mut world,
        vec![TileCell2D::transformed(0, true, false, true)],
        UVec2::ONE,
        tileset,
    );
    world.add_component(e, make_static_body());

    generate_tilemap_2d_colliders_system(&mut world);

    let child = collider_children(&world, e).pop().expect("polygon child");
    let collider = world.get_component::<Collider2D>(child).unwrap();
    let ColliderShape2D::Polygon { vertices, .. } = collider.shape() else {
        panic!("expected transformed polygon");
    };
    let expected = [Vec2::new(0.16, 0.0), Vec2::new(0.16, 0.16), Vec2::new(0.0, 0.08)];
    for (actual, expected) in vertices.iter().zip(expected) {
        assert!((actual.to_glam() - expected).abs().max_element() < 1e-5);
    }
}

// ---- isometric layers: diamonds / parallelograms ------------------------

fn spawn_iso_tilemap(world: &mut World, tiles: Vec<TileCell2D>, size: UVec2, tileset: Handle<Tileset2D>) -> Entity {
    let tilemap = tilemap_at_origin(size, tiles, tileset).with_projection(TilemapProjection::Isometric);
    let e = world.spawn();
    world.add_component(e, tilemap);
    e
}

fn assert_vec2_eq(actual: Vec2, expected: Vec2, context: &str) {
    assert!(
        (actual - expected).abs().max_element() < 1e-5,
        "{context}: got {actual:?}, expected {expected:?}"
    );
}

#[test]
fn colliders_sit_at_the_cells_of_shifted_bounds() {
    let mut world = setup_world();
    // tile_size 16 at default ppu 100: 0.16 world units per cell.
    let (tileset, _) = loaded_tileset(UVec2::new(16, 16), vec![def_full()]);
    let bounds = RectInt::new(Vector2Int::new(-3, 2), Vector2Int::ONE);
    let e = spawn_tilemap_in(&mut world, tilemap_in(bounds, vec![TileCell2D::new(0)], tileset));
    world.add_component(e, make_static_body());

    generate_tilemap_2d_colliders_system(&mut world);

    let kids = collider_children(&world, e);
    assert_eq!(kids.len(), 1);
    let pos = world.get_component::<Transform2D>(kids[0]).unwrap().local_position();
    assert_vec2_eq(
        pos.to_glam(),
        Vec2::new(-2.5 * 0.16, 2.5 * 0.16),
        "centre of cell (-3, 2)",
    );
}

#[test]
fn iso_colliders_sit_at_the_cells_of_shifted_bounds() {
    let mut world = setup_world();
    // tile_size (16, 8) at default ppu 100 → tile_world_size (0.16, 0.08).
    let (tileset, _) = loaded_tileset(UVec2::new(16, 8), vec![def_full()]);
    let bounds = RectInt::new(Vector2Int::new(1, 0), Vector2Int::ONE);
    let tilemap = tilemap_in(bounds, vec![TileCell2D::new(0)], tileset).with_projection(TilemapProjection::Isometric);
    let e = spawn_tilemap_in(&mut world, tilemap);
    world.add_component(e, make_static_body());

    generate_tilemap_2d_colliders_system(&mut world);

    let kids = collider_children(&world, e);
    assert_eq!(kids.len(), 1);
    let pos = world.get_component::<Transform2D>(kids[0]).unwrap().local_position();
    assert_vec2_eq(pos.to_glam(), Vec2::new(0.08, -0.04), "iso centre of cell (1, 0)");
}

#[test]
fn iso_full_cell_emits_diamond_polygon_at_cell_centre() {
    let mut world = setup_world();
    // tile_size (16, 8) at default ppu 100 → tile_world_size (0.16, 0.08).
    let (tileset, _) = loaded_tileset(UVec2::new(16, 8), vec![def_full()]);
    let e = spawn_iso_tilemap(&mut world, vec![TileCell2D::new(0)], UVec2::new(1, 1), tileset);
    world.add_component(e, make_static_body());

    generate_tilemap_2d_colliders_system(&mut world);

    let kids = collider_children(&world, e);
    assert_eq!(kids.len(), 1, "one Full cell → one polygon child");
    let pos = world.get_component::<Transform2D>(kids[0]).unwrap().local_position();
    assert_vec2_eq(pos.to_glam(), Vec2::ZERO, "cell (0,0) centre is the iso origin");
    match world.get_component::<Collider2D>(kids[0]).unwrap().shape() {
        ColliderShape2D::Polygon { vertices, .. } => {
            assert_eq!(vertices.len(), 4);
            // The cell diamond, CCW: top, left, bottom, right.
            assert_vec2_eq(vertices[0].to_glam(), Vec2::new(0.0, 0.04), "top corner");
            assert_vec2_eq(vertices[1].to_glam(), Vec2::new(-0.08, 0.0), "left corner");
            assert_vec2_eq(vertices[2].to_glam(), Vec2::new(0.0, -0.04), "bottom corner");
            assert_vec2_eq(vertices[3].to_glam(), Vec2::new(0.08, 0.0), "right corner");
        }
        other => panic!("expected Polygon for iso Full cell, got {other:?}"),
    };
}

#[test]
fn iso_merged_block_emits_single_parallelogram() {
    let mut world = setup_world();
    let (tileset, _) = loaded_tileset(UVec2::new(16, 8), vec![def_full()]);
    let e = spawn_iso_tilemap(&mut world, vec![TileCell2D::new(0); 4], UVec2::new(2, 2), tileset);
    world.add_component(e, make_static_body());

    generate_tilemap_2d_colliders_system(&mut world);

    let kids = collider_children(&world, e);
    assert_eq!(kids.len(), 1, "2x2 all-solid block must merge to one polygon");
    let pos = world.get_component::<Transform2D>(kids[0]).unwrap().local_position();
    // Centroid = iso image of the grid-rect centre (0.5, 0.5).
    assert_vec2_eq(pos.to_glam(), Vec2::new(0.0, -0.04), "merged block centroid");
    match world.get_component::<Collider2D>(kids[0]).unwrap().shape() {
        ColliderShape2D::Polygon { vertices, .. } => {
            assert_eq!(vertices.len(), 4);
            // A 2x2 grid block maps to a double-size diamond.
            assert_vec2_eq(vertices[0].to_glam(), Vec2::new(0.0, 0.08), "grid-min corner");
            assert_vec2_eq(vertices[1].to_glam(), Vec2::new(-0.16, 0.0), "grid +y corner");
            assert_vec2_eq(vertices[2].to_glam(), Vec2::new(0.0, -0.08), "grid-max corner");
            assert_vec2_eq(vertices[3].to_glam(), Vec2::new(0.16, 0.0), "grid +x corner");
        }
        other => panic!("expected Polygon for merged iso block, got {other:?}"),
    };
}

#[test]
fn iso_shape_child_sits_at_diamond_bbox_min() {
    let mut world = setup_world();
    let triangle = vec![Vec2::new(0.0, 0.0), Vec2::new(16.0, 0.0), Vec2::new(8.0, 8.0)];
    let (tileset, _) = loaded_tileset(UVec2::new(16, 8), vec![def_shape(triangle)]);
    // 1x2 grid with the shape tile in cell (0, 1).
    let e = spawn_iso_tilemap(
        &mut world,
        vec![TileCell2D::EMPTY, TileCell2D::new(0)],
        UVec2::new(1, 2),
        tileset,
    );
    world.add_component(e, make_static_body());

    generate_tilemap_2d_colliders_system(&mut world);

    let kids = collider_children(&world, e);
    assert_eq!(kids.len(), 1);
    let pos = world.get_component::<Transform2D>(kids[0]).unwrap().local_position();
    // Cell (0,1) centre = iso (-0.08, -0.04); bbox min = centre - tws/2.
    assert_vec2_eq(pos.to_glam(), Vec2::new(-0.16, -0.08), "diamond bbox min corner");
}

#[test]
fn projection_change_regenerates_colliders() {
    let mut world = setup_world();
    let (tileset, _) = loaded_tileset(UVec2::new(16, 8), vec![def_full()]);
    let e = spawn_tilemap(&mut world, vec![TileCell2D::new(0)], UVec2::new(1, 1), tileset);
    world.add_component(e, make_static_body());

    generate_tilemap_2d_colliders_system(&mut world);
    let kids = collider_children(&world, e);
    assert!(matches!(
        world.get_component::<Collider2D>(kids[0]).unwrap().shape(),
        ColliderShape2D::Box { .. }
    ));

    // Flip the projection through the mutation API so the box child is
    // replaced by the iso diamond.
    let tilemap = world.get_component::<Tilemap2D>(e).unwrap().clone();
    world.add_component(e, tilemap.with_projection(TilemapProjection::Isometric));
    generate_tilemap_2d_colliders_system(&mut world);

    let kids = collider_children(&world, e);
    assert_eq!(kids.len(), 1);
    assert!(
        matches!(
            world.get_component::<Collider2D>(kids[0]).unwrap().shape(),
            ColliderShape2D::Polygon { .. }
        ),
        "projection flip must regenerate the collider set"
    );
}

// ---- Box + polygon coexist in one run ----------------------------------

#[test]
fn mixed_full_and_shape_emit_correct_mix() {
    let mut world = setup_world();
    let triangle = vec![Vec2::new(0.0, 0.0), Vec2::new(16.0, 0.0), Vec2::new(8.0, 16.0)];
    // id 0 = Full, id 1 = Shape(triangle).
    let (tileset, _) = loaded_tileset(UVec2::new(16, 16), vec![def_full(), def_shape(triangle)]);
    // 2x2 grid: two Full on the bottom row, two Shape on the top row.
    let tiles = vec![
        TileCell2D::new(0),
        TileCell2D::new(0),
        TileCell2D::new(1),
        TileCell2D::new(1),
    ];
    let e = spawn_tilemap(&mut world, tiles, UVec2::new(2, 2), tileset);
    world.add_component(e, make_static_body());

    generate_tilemap_2d_colliders_system(&mut world);

    let kids = collider_children(&world, e);
    let mut boxes = 0;
    let mut polys = 0;
    for child in kids {
        match world.get_component::<Collider2D>(child).unwrap().shape() {
            ColliderShape2D::Box { .. } => boxes += 1,
            ColliderShape2D::Polygon { .. } => polys += 1,
            other => panic!("unexpected collider {other:?}"),
        }
    }
    assert_eq!(boxes, 1, "two Full tiles merge into one box");
    assert_eq!(polys, 2, "two Shape tiles stay individual");
}

// ---- opt-in: no Rigidbody2D ⇒ no colliders -----------------------------

#[test]
fn no_rigidbody_means_no_colliders() {
    let mut world = setup_world();
    let (tileset, _) = loaded_tileset(UVec2::new(16, 16), vec![def_full()]);
    let e = spawn_tilemap(&mut world, vec![TileCell2D::new(0); 4], UVec2::new(2, 2), tileset);
    // No Rigidbody2D added.

    generate_tilemap_2d_colliders_system(&mut world);

    assert!(collider_children(&world, e).is_empty(), "no body ⇒ no colliders");
    assert!(
        world.get_component::<TilemapColliderState>(e).is_none(),
        "state should not be written when system is a no-op"
    );
}

// ---- skip paths --------------------------------------------------------

#[test]
fn empty_tilemap_emits_no_children() {
    let mut world = setup_world();
    let (tileset, _) = loaded_tileset(UVec2::new(16, 16), vec![def_full()]);
    // Empty bounds ⇒ tilemap.is_empty() == true.
    let tilemap = Tilemap2D::empty(
        tileset,
        Handle::new(AssetId::new()),
        RectInt::default(),
        SortLayer::new(0),
        SortOrder::new(0),
    );
    let e = world.spawn();
    world.add_component(e, tilemap);
    world.add_component(e, make_static_body());

    generate_tilemap_2d_colliders_system(&mut world);

    assert!(collider_children(&world, e).is_empty());
    assert!(world.get_component::<TilemapColliderState>(e).is_none());
}

#[test]
fn unloaded_tileset_skips() {
    let mut world = setup_world();
    // Build a Handle that is NOT loaded (just `new`, no `set_loaded`).
    let tileset_handle = Handle::<Tileset2D>::new(AssetId::new());
    let e = spawn_tilemap(
        &mut world,
        vec![TileCell2D::new(0); 4],
        UVec2::new(2, 2),
        tileset_handle,
    );
    world.add_component(e, make_static_body());

    generate_tilemap_2d_colliders_system(&mut world);

    assert!(collider_children(&world, e).is_empty());
    assert!(world.get_component::<TilemapColliderState>(e).is_none());
}

// ---- regen on tile change ---------------------------------------------

#[test]
fn regenerates_when_tiles_change() {
    let mut world = setup_world();
    let (tileset, _) = loaded_tileset(UVec2::new(16, 16), vec![def_full(), def_no_collision()]);
    let e = spawn_tilemap(&mut world, vec![TileCell2D::new(0); 4], UVec2::new(2, 2), tileset);
    world.add_component(e, make_static_body());

    generate_tilemap_2d_colliders_system(&mut world);
    let first_run = collider_children(&world, e).len();
    assert_eq!(first_run, 1, "2x2 all-solid → one merged box");

    // Make the top-right cell empty (no collision id 1).
    {
        let mut tilemap = world.get_component_mut::<Tilemap2D>(e).unwrap();
        tilemap.set_tile(Vector2Int::new(1, 0), TileCell2D::new(1)).unwrap();
    }

    generate_tilemap_2d_colliders_system(&mut world);
    let second_run = collider_children(&world, e);
    // The new mask is `[Full, _, Full, Full]` — three solid cells in an
    // L-shape. Greedy emits the bottom-row 2x1 box first, then a single
    // cell on the top-left, totalling 2 children.
    assert_eq!(
        second_run.len(),
        2,
        "L-shape after edit → exactly two boxes, got {}",
        second_run.len()
    );
}

#[test]
fn idempotent_when_unchanged() {
    let mut world = setup_world();
    let (tileset, _) = loaded_tileset(UVec2::new(16, 16), vec![def_full()]);
    let e = spawn_tilemap(&mut world, vec![TileCell2D::new(0); 4], UVec2::new(2, 2), tileset);
    world.add_component(e, make_static_body());

    generate_tilemap_2d_colliders_system(&mut world);
    let kids_after_first = collider_children(&world, e);
    let snapshot: Vec<Entity> = kids_after_first.clone();

    generate_tilemap_2d_colliders_system(&mut world);
    generate_tilemap_2d_colliders_system(&mut world);

    let kids_now = collider_children(&world, e);
    assert_eq!(kids_now, snapshot, "rerun must not despawn or respawn children");
}

// ---- robustness --------------------------------------------------------

#[test]
fn out_of_bounds_tile_id_is_skipped_silently() {
    let mut world = setup_world();
    // Tileset2D has one entry; tile id 99 will be out of range.
    let (tileset, _) = loaded_tileset(UVec2::new(16, 16), vec![def_full()]);
    let e = spawn_tilemap(
        &mut world,
        vec![
            TileCell2D::new(99),
            TileCell2D::new(0),
            TileCell2D::new(0),
            TileCell2D::new(0),
        ],
        UVec2::new(2, 2),
        tileset,
    );
    world.add_component(e, make_static_body());

    generate_tilemap_2d_colliders_system(&mut world);

    // Only the three valid Full cells contribute; greedy_merge produces a
    // 2x1 box (bottom row) and a 1x1 box (top-right), total 2.
    let kids = collider_children(&world, e);
    assert_eq!(kids.len(), 2, "OOB id treated as non-solid, no panic");
}

#[test]
fn skips_a_disabled_tilemap_or_body() {
    let mut world = setup_world();
    let (tileset, _) = loaded_tileset(UVec2::new(16, 16), vec![def_full()]);
    let spawn = |world: &mut World| {
        let entity = spawn_tilemap(world, vec![TileCell2D::new(0)], UVec2::ONE, tileset.clone());
        world.add_component(entity, make_static_body());
        entity
    };
    let disabled_map = spawn(&mut world);
    world.set_component_enabled::<Tilemap2D>(disabled_map, false);
    let disabled_body = spawn(&mut world);
    world.set_component_enabled::<Rigidbody2D>(disabled_body, false);
    let enabled = spawn(&mut world);

    generate_tilemap_2d_colliders_system(&mut world);

    assert!(collider_children(&world, disabled_map).is_empty());
    assert!(collider_children(&world, disabled_body).is_empty());
    assert_eq!(collider_children(&world, enabled).len(), 1);
}

#[test]
fn clears_generated_colliders_when_tilemap_becomes_empty() {
    let mut world = setup_world();
    let (tileset, _) = loaded_tileset(UVec2::new(16, 16), vec![def_full()]);
    let e = spawn_tilemap(&mut world, vec![TileCell2D::new(0)], UVec2::ONE, tileset.clone());
    world.add_component(e, make_static_body());

    generate_tilemap_2d_colliders_system(&mut world);
    assert_eq!(collider_children(&world, e).len(), 1);
    assert!(world.get_component::<TilemapColliderState>(e).is_some());

    {
        let mut tilemap = world.get_component_mut::<Tilemap2D>(e).unwrap();
        tilemap
            .resize_bounds(RectInt::new(Vector2Int::ZERO, Vector2Int::ZERO))
            .unwrap();
    }

    generate_tilemap_2d_colliders_system(&mut world);
    assert!(collider_children(&world, e).is_empty());
    assert!(world.get_component::<TilemapColliderState>(e).is_none());
}

#[test]
fn a_cloned_tilemap_builds_its_own_collider_children() {
    let mut world = setup_world();
    let (tileset, _) = loaded_tileset(UVec2::new(16, 16), vec![def_full()]);
    let tilemap = spawn_tilemap(&mut world, vec![TileCell2D::new(0); 4], UVec2::new(2, 2), tileset);
    world.add_component(tilemap, make_static_body());
    let decoration = world.spawn();
    world.add_component(decoration, Transform2D::default());
    world.set_parent(decoration, tilemap);
    generate_tilemap_2d_colliders_system(&mut world);
    let original_colliders = collider_children(&world, tilemap);
    assert_eq!(original_colliders.len(), 1);

    let copy = world
        .clone_entity_recursive(tilemap, None)
        .expect("live tilemap clones");

    assert!(
        collider_children(&world, copy).is_empty(),
        "the copy leaves generated children out"
    );
    assert!(world.get_component::<TilemapColliderState>(copy).is_none());
    assert_eq!(world.collect_descendants(copy).len(), 1, "the authored child is copied");

    generate_tilemap_2d_colliders_system(&mut world);

    let copy_colliders = collider_children(&world, copy);
    assert_eq!(copy_colliders.len(), 1);
    assert_ne!(copy_colliders, original_colliders);
    assert_eq!(
        world
            .get_component::<TilemapColliderChild>(copy_colliders[0])
            .unwrap()
            .tilemap,
        copy
    );
    assert_eq!(collider_children(&world, tilemap), original_colliders);
}
