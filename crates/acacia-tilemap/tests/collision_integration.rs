//! Integration coverage for `generate_tilemap_colliders_system` driven through
//! `App::run_once()`. Mirrors the structure of `end_to_end.rs` but exercises
//! the collision-generation path rather than the render-prep path.
//!
//! The 32×32 mixed-pattern test is the spec gate (lines 868–870): every solid
//! tile must be covered by at least one generated `Collider2D::Box` and no
//! collider may overlap an empty cell.
//!
//! The runtime-edit test is the spec gate (lines 876–877): mutating a tile
//! in-place must cause the system to re-generate the collider set on the next
//! tick.

use acacia_app::App;
use acacia_core::{AssetId, Entity};
use acacia_ecs::transform2d::{GlobalTransform2D, LocalTransform2D};
use acacia_loader::Handle;
use acacia_physics2d::{BodyType, Collider2D, Rigidbody2D};
use acacia_sprite::{Rect2, TextureAtlas};
use acacia_tilemap::{
    generate_tilemap_colliders_system, TileCollision, TileData, TileDef, Tilemap,
    TilemapColliderChild, TilemapColliderState, TilemapPlugin, Tileset,
};
use glam::{UVec2, Vec2};

fn loaded_tileset(tile_size: UVec2, defs: Vec<TileDef>) -> Handle<Tileset> {
    let atlas_id = AssetId::new();
    let atlas_handle = Handle::<TextureAtlas>::new(atlas_id);
    atlas_handle.set_loading();
    atlas_handle.set_loaded(TextureAtlas {
        width: 64,
        height: 64,
        ..Default::default()
    });

    let handle = Handle::<Tileset>::new(AssetId::new());
    handle.set_loading();
    handle.set_loaded(Tileset {
        atlas: atlas_handle,
        tile_size,
        tiles: defs,
    });
    handle
}

fn loaded_tile_data(tiles: Vec<Option<u16>>) -> Handle<TileData> {
    let h = Handle::<TileData>::new(AssetId::new());
    h.set_loading();
    h.set_loaded(TileData { tiles });
    h
}

fn def_full() -> TileDef {
    TileDef {
        sprite_rect: Rect2::new(Vec2::ZERO, Vec2::splat(16.0)),
        collision: Some(TileCollision::Full),
        properties: Default::default(),
    }
}

fn collider_boxes(app: &App, tilemap_entity: Entity) -> Vec<(LocalTransform2D, Vec2)> {
    app.world
        .collect_descendants(tilemap_entity)
        .into_iter()
        .filter_map(|child| {
            let child_marker = app.world.get_component::<TilemapColliderChild>(child)?;
            if child_marker.tilemap != tilemap_entity {
                return None;
            }
            let collider = app.world.get_component::<Collider2D>(child)?;
            let half_extents = match collider {
                Collider2D::Box { half_extents } => *half_extents,
                _ => return None,
            };
            let lt = app
                .world
                .get_component::<LocalTransform2D>(child)
                .copied()?;
            Some((lt, half_extents))
        })
        .collect()
}

#[test]
fn mixed_pattern_covers_every_solid_tile_and_misses_every_empty() {
    let mut app = App::new();
    app.add_plugin(TilemapPlugin);

    // 32×32 grid. Solid pattern: a 10×10 square in the top-left, plus an
    // isolated 1×1 cell at (20, 20), plus a horizontal strip y=15 from x=12..20.
    // Empty cells: everything else.
    let size = UVec2::new(32, 32);
    let mut tiles: Vec<Option<u16>> = vec![None; (size.x * size.y) as usize];
    let mut solid_cells: Vec<(u32, u32)> = Vec::new();
    for y in 0..10 {
        for x in 0..10 {
            tiles[(y * size.x + x) as usize] = Some(0);
            solid_cells.push((x, y));
        }
    }
    tiles[(20 * size.x + 20) as usize] = Some(0);
    solid_cells.push((20, 20));
    for x in 12..20 {
        tiles[(15 * size.x + x) as usize] = Some(0);
        solid_cells.push((x, 15));
    }

    let tileset = loaded_tileset(UVec2::new(16, 16), vec![def_full()]);
    let tile_data = loaded_tile_data(tiles.clone());
    let tilemap = Tilemap::empty(tileset, tile_data, size, 0, 0);

    let entity = app.world.spawn();
    app.world.add_component(entity, tilemap);
    app.world.add_component(entity, LocalTransform2D::default());
    app.world
        .add_component(entity, GlobalTransform2D::default());
    app.world.add_component(
        entity,
        Rigidbody2D {
            body_type: BodyType::Static,
            ..Default::default()
        },
    );

    app.run_once();

    let boxes = collider_boxes(&app, entity);
    assert!(
        !boxes.is_empty(),
        "should have generated at least one collider box"
    );

    // tile_world_size = 16 / 100 = 0.16.
    let tile_world = 16.0_f32 / 100.0;

    // Coverage: every solid cell must be inside at least one box. The
    // tilemap entity is at the world origin and cell (cx, cy)'s centre is
    // at local position `(cx + 0.5, cy + 0.5) * tile_world`.
    for (cx, cy) in &solid_cells {
        let cell_center = Vec2::new(
            (*cx as f32 + 0.5) * tile_world,
            (*cy as f32 + 0.5) * tile_world,
        );
        let covered = boxes.iter().any(|(lt, he)| {
            let dx = (cell_center.x - lt.position.x).abs();
            let dy = (cell_center.y - lt.position.y).abs();
            dx <= he.x + 1e-4 && dy <= he.y + 1e-4
        });
        assert!(covered, "solid cell ({cx}, {cy}) not covered by any box");
    }

    // No overlap with any empty cell: pick every cell, if it's empty assert
    // no box contains its centre.
    for cy in 0..size.y {
        for cx in 0..size.x {
            let idx = (cy * size.x + cx) as usize;
            if tiles[idx].is_some() {
                continue;
            }
            let cell_center = Vec2::new(
                (cx as f32 + 0.5) * tile_world,
                (cy as f32 + 0.5) * tile_world,
            );
            let touched = boxes.iter().any(|(lt, he)| {
                let dx = (cell_center.x - lt.position.x).abs();
                let dy = (cell_center.y - lt.position.y).abs();
                // Use strict inequality so a box bordering an empty cell
                // (touching at the edge) does NOT count as "inside".
                dx + 1e-4 < he.x && dy + 1e-4 < he.y
            });
            assert!(
                !touched,
                "empty cell ({cx}, {cy}) overlapped by some generated box"
            );
        }
    }
}

#[test]
fn runtime_tile_edit_triggers_regeneration() {
    let mut app = App::new();
    app.add_plugin(TilemapPlugin);

    let size = UVec2::new(2, 2);
    let tileset = loaded_tileset(UVec2::new(16, 16), vec![def_full()]);
    let tile_data = loaded_tile_data(vec![Some(0); 4]);
    let tilemap = Tilemap::empty(tileset, tile_data, size, 0, 0);

    let entity = app.world.spawn();
    app.world.add_component(entity, tilemap);
    app.world.add_component(entity, LocalTransform2D::default());
    app.world
        .add_component(entity, GlobalTransform2D::default());
    app.world.add_component(
        entity,
        Rigidbody2D {
            body_type: BodyType::Static,
            ..Default::default()
        },
    );

    app.run_once();

    let initial = collider_boxes(&app, entity);
    assert_eq!(initial.len(), 1, "2×2 all-solid → exactly one merged box");
    let initial_hash = app
        .world
        .get_component::<TilemapColliderState>(entity)
        .map(|s| s.tiles_hash)
        .expect("state recorded after first run");

    // Edit one cell to None. The exclusive collision system reads the
    // tilemap on the next tick.
    {
        let tilemap = app.world.get_component_mut::<Tilemap>(entity).unwrap();
        tilemap.tiles[3] = None;
    }

    // Driving the system directly verifies regen without depending on the
    // App scheduler running an extra `run_once` (which would also re-run
    // hydration and could mask the test intent).
    generate_tilemap_colliders_system(&mut app.world);

    let after = collider_boxes(&app, entity);
    assert!(
        !after.is_empty(),
        "should still have at least one collider after edit"
    );
    let after_hash = app
        .world
        .get_component::<TilemapColliderState>(entity)
        .map(|s| s.tiles_hash)
        .expect("state still present after edit");
    assert_ne!(
        initial_hash, after_hash,
        "hash must change to reflect the tile edit"
    );

    // Three solid cells in an L-shape (bottom row + top-left) → greedy gen
    // produces 2 boxes (bottom 2×1 row merged, top-left 1×1 standalone).
    assert_eq!(
        after.len(),
        2,
        "L-shape after edit → exactly two boxes, got {}",
        after.len()
    );
}
