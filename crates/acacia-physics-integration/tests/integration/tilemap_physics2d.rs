//! Integration coverage for `generate_tilemap_2d_colliders_system` driven through
//! `App::run_once()`. Mirrors the structure of the tilemap crate's
//! `end_to_end.rs` but exercises the collision-generation path rather than
//! the render-prep path.
//!
//! The 32×32 mixed-pattern test is the coverage gate: every solid
//! tile must be covered by at least one generated `ColliderShape2D::Box` and no
//! collider may overlap an empty cell.
//!
//! The runtime-edit test is the re-generation gate: mutating a tile
//! in-place must cause the system to re-generate the collider set on the next
//! tick.

use acacia_app::App;
use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{AssetId, BodyType, Entity, Rect, RectInt, Vector2, Vector2Int};
use acacia_ecs::transform2d::{Transform2D, WorldTransform2D};
use acacia_loader::Handle;
use acacia_physics2d::{Collider2D, ColliderShape2D, Rigidbody2D};
use acacia_physics2d_rapier::PhysicsPlugin2D;
use acacia_render2d::TextureAtlas;
use acacia_tilemap::engine::tilemap2d::Tilemap2DHandles;
use acacia_tilemap::{
    TileCell2D, TileCollision2D, TileData2D, TileDef2D, Tilemap2D, TilemapColliderChild, TilemapColliderState,
    TilemapPlugin2D, Tileset2D, generate_tilemap_2d_colliders_system,
};
use glam::{UVec2, Vec2};

fn loaded_tileset(tile_size: UVec2, defs: Vec<TileDef2D>) -> Handle<Tileset2D> {
    let atlas_id = AssetId::new();
    let atlas_handle = Handle::<TextureAtlas>::new(atlas_id);
    acacia_loader::engine::handle_set_loading(&atlas_handle);
    acacia_loader::engine::handle_set_loaded(
        &atlas_handle,
        acacia_render2d::engine::texture_atlas_from_data(acacia_render2d::engine::TextureAtlasData {
            width: 64,
            height: 64,
            ..Default::default()
        }),
    );

    let handle = Handle::<Tileset2D>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(
        &handle,
        acacia_tilemap::engine::tilemap2d::new_tileset_2d(atlas_handle, tile_size, defs),
    );
    handle
}

/// Cell bounds of a `size` grid whose min cell is the origin.
fn grid(size: UVec2) -> RectInt {
    RectInt::new(Vector2Int::ZERO, size.as_ivec2().to_script())
}

fn loaded_tile_data(bounds: RectInt, tiles: Vec<TileCell2D>) -> Handle<TileData2D> {
    let h = Handle::<TileData2D>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&h);
    acacia_loader::engine::handle_set_loaded(&h, TileData2D::new(bounds, tiles).unwrap());
    h
}

fn def_full() -> TileDef2D {
    TileDef2D {
        sprite_rect: Rect::from_min_max(Vector2::ZERO, Vector2::splat(16.0)),
        anchor: None,
        collision: Some(TileCollision2D::Full),
        navigation: None,
        occluder: None,
        properties: Default::default(),
        animation: Vec::new(),
        auto_tile: None,
        scene: None,
        draw: true,
    }
}

fn collider_boxes(app: &App, tilemap_entity: Entity) -> Vec<(Transform2D, Vec2)> {
    app.world
        .collect_descendants(tilemap_entity)
        .into_iter()
        .filter_map(|child| {
            let child_marker = app.world.get_component::<TilemapColliderChild>(child)?;
            if child_marker.tilemap != tilemap_entity {
                return None;
            }
            let collider = app.world.get_component::<Collider2D>(child)?;
            let half_extents = match collider.shape() {
                ColliderShape2D::Box { half_extents, .. } => *half_extents,
                _ => return None,
            };
            let lt = app
                .world
                .get_component::<Transform2D>(child)
                .map(|transform| *transform)?;
            Some((lt, half_extents.to_glam()))
        })
        .collect()
}

#[test]
fn mixed_pattern_covers_every_solid_tile_and_misses_every_empty() {
    let mut app = App::new();
    app.add_plugin(TilemapPlugin2D);

    // 32×32 grid. Solid pattern: a 10×10 square in the top-left, plus an
    // isolated 1×1 cell at (20, 20), plus a horizontal strip y=15 from x=12..20.
    // Empty cells: everything else.
    let size = UVec2::new(32, 32);
    let mut tiles = vec![TileCell2D::EMPTY; (size.x * size.y) as usize];
    let mut solid_cells: Vec<(u32, u32)> = Vec::new();
    for y in 0..10 {
        for x in 0..10 {
            tiles[(y * size.x + x) as usize] = TileCell2D::new(0);
            solid_cells.push((x, y));
        }
    }
    tiles[(20 * size.x + 20) as usize] = TileCell2D::new(0);
    solid_cells.push((20, 20));
    for x in 12..20 {
        tiles[(15 * size.x + x) as usize] = TileCell2D::new(0);
        solid_cells.push((x, 15));
    }

    let tileset = loaded_tileset(UVec2::new(16, 16), vec![def_full()]);
    let tile_data = loaded_tile_data(grid(size), tiles.clone());
    let tilemap = Tilemap2D::default()
        .with_tileset_handle(tileset)
        .with_tile_data_handle(tile_data)
        .with_cell_bounds(grid(size))
        .unwrap();

    let entity = app.world.spawn();
    app.world.add_component(entity, tilemap);
    app.world.add_component(entity, Transform2D::default());
    app.world.add_component(entity, WorldTransform2D::default());
    app.world
        .add_component(entity, Rigidbody2D::default().with_body_type(BodyType::Static));

    app.run_once();

    let boxes = collider_boxes(&app, entity);
    assert!(!boxes.is_empty(), "should have generated at least one collider box");

    // tile_world_size = 16 / 100 = 0.16.
    let tile_world = 16.0_f32 / 100.0;

    // Coverage: every solid cell must be inside at least one box. The
    // tilemap entity is at the world origin and cell (cx, cy)'s centre is
    // at local position `(cx + 0.5, cy + 0.5) * tile_world`.
    for (cx, cy) in &solid_cells {
        let cell_center = Vec2::new((*cx as f32 + 0.5) * tile_world, (*cy as f32 + 0.5) * tile_world);
        let covered = boxes.iter().any(|(lt, he)| {
            let dx = (cell_center.x - lt.local_position().x).abs();
            let dy = (cell_center.y - lt.local_position().y).abs();
            dx <= he.x + 1e-4 && dy <= he.y + 1e-4
        });
        assert!(covered, "solid cell ({cx}, {cy}) not covered by any box");
    }

    // No overlap with any empty cell: pick every cell, if it's empty assert
    // no box contains its centre.
    for cy in 0..size.y {
        for cx in 0..size.x {
            let idx = (cy * size.x + cx) as usize;
            if !tiles[idx].is_empty() {
                continue;
            }
            let cell_center = Vec2::new((cx as f32 + 0.5) * tile_world, (cy as f32 + 0.5) * tile_world);
            let touched = boxes.iter().any(|(lt, he)| {
                let dx = (cell_center.x - lt.local_position().x).abs();
                let dy = (cell_center.y - lt.local_position().y).abs();
                // Use strict inequality so a box bordering an empty cell
                // (touching at the edge) does NOT count as "inside".
                dx + 1e-4 < he.x && dy + 1e-4 < he.y
            });
            assert!(!touched, "empty cell ({cx}, {cy}) overlapped by some generated box");
        }
    }
}

#[test]
fn runtime_tile_edit_triggers_regeneration() {
    let mut app = App::new();
    app.add_plugin(TilemapPlugin2D);

    let size = UVec2::new(2, 2);
    let tileset = loaded_tileset(UVec2::new(16, 16), vec![def_full()]);
    let tile_data = loaded_tile_data(grid(size), vec![TileCell2D::new(0); 4]);
    let tilemap = Tilemap2D::default()
        .with_tileset_handle(tileset)
        .with_tile_data_handle(tile_data)
        .with_cell_bounds(grid(size))
        .unwrap();

    let entity = app.world.spawn();
    app.world.add_component(entity, tilemap);
    app.world.add_component(entity, Transform2D::default());
    app.world.add_component(entity, WorldTransform2D::default());
    app.world
        .add_component(entity, Rigidbody2D::default().with_body_type(BodyType::Static));

    app.run_once();

    let initial = collider_boxes(&app, entity);
    assert_eq!(initial.len(), 1, "2×2 all-solid → exactly one merged box");
    let initial_revision = app
        .world
        .get_component::<TilemapColliderState>(entity)
        .map(|state| state.tilemap_revision())
        .expect("state recorded after first run");

    // Clear one cell. The exclusive collision system reads the
    // tilemap on the next tick.
    {
        let mut tilemap = app.world.get_component_mut::<Tilemap2D>(entity).unwrap();
        tilemap.set_tile(Vector2Int::new(1, 1), TileCell2D::EMPTY).unwrap();
    }

    // Driving the system directly verifies regen without depending on the
    // App scheduler running an extra `run_once` (which would also re-run
    // hydration and could mask the test intent).
    generate_tilemap_2d_colliders_system(&mut app.world);

    let after = collider_boxes(&app, entity);
    assert!(!after.is_empty(), "should still have at least one collider after edit");
    let after_revision = app
        .world
        .get_component::<TilemapColliderState>(entity)
        .map(|state| state.tilemap_revision())
        .expect("state still present after edit");
    assert_ne!(
        initial_revision, after_revision,
        "revision must change to reflect the tile edit"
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

/// End-to-end: drop a dynamic body onto a tilemap configured as a static
/// compound collider, run the combined `TilemapPlugin2D` + `PhysicsPlugin2D`
/// schedule for enough ticks for gravity to pull the body down, and assert
/// the body comes to rest above the tilemap's surface rather than tunneling
/// through.
///
/// This is the smoke test that proves tilemap-generated children are
/// actually consumed by `acacia_physics2d::ChildColliderQuery2D` and folded
/// into the parent body's compound shape inside rapier — i.e. the contract
/// the tilemap collision system relies on is honored end-to-end across both
/// plugins.
#[test]
fn dynamic_body_lands_on_tilemap_via_compound_collider() {
    let mut app = App::new();
    app.add_plugin(TilemapPlugin2D);
    app.add_plugin(PhysicsPlugin2D);

    // 4×1 tilemap of fully-solid tiles. tile_size = 16 px, ppu = 100 →
    // tile_world_size = 0.16. Cells occupy world rect [0, 0] – [0.64, 0.16].
    let size = UVec2::new(4, 1);
    let tiles = vec![TileCell2D::new(0); 4];
    let tileset = loaded_tileset(UVec2::new(16, 16), vec![def_full()]);
    let tile_data = loaded_tile_data(grid(size), tiles);
    let tilemap = Tilemap2D::default()
        .with_tileset_handle(tileset)
        .with_tile_data_handle(tile_data)
        .with_cell_bounds(grid(size))
        .unwrap();

    let map_entity = app.world.spawn();
    app.world.add_component(map_entity, tilemap);
    app.world.add_component(map_entity, Transform2D::default());
    app.world.add_component(map_entity, WorldTransform2D::default());
    app.world
        .add_component(map_entity, Rigidbody2D::default().with_body_type(BodyType::Static));

    // Dynamic ball above the strip's centre at x = 0.32 (centre of 4 cells
    // of width 0.16) and y = 2.0 (well above the top of the tiles at 0.16).
    let ball = app.world.spawn();
    app.world.add_component(ball, Rigidbody2D::default());
    app.world.add_component(
        ball,
        Collider2D::default().with_shape(ColliderShape2D::circle(0.05)).unwrap(),
    );
    let ball_start = Vec2::new(0.32, 2.0);
    app.world.add_component(
        ball,
        Transform2D::identity().with_local_position(ball_start.to_script()),
    );
    app.world.add_component(
        ball,
        acacia_ecs::Transform2D::identity()
            .with_local_position(ball_start.to_script())
            .to_world(),
    );

    // First frame: hydration + collision gen run in PreRender. Physics2D's
    // sync sees the new children on the NEXT FixedUpdate. Run enough ticks
    // (300 @ 1/60s = 5s sim time) for the ball to fall ~2 units under -9.81
    // gravity and settle.
    for _ in 0..300 {
        app.update();
    }

    let final_pos = app
        .world
        .get_component::<WorldTransform2D>(ball)
        .map(|gt| gt.position())
        .expect("ball still has transform");

    // Must have fallen — otherwise the body isn't being simulated at all.
    assert!(
        final_pos.y < 1.5,
        "ball did not fall under gravity, y = {} (started at {})",
        final_pos.y,
        ball_start.y
    );

    // Must have landed on top of the tile strip, not punched through. Tile
    // tops are at y = 0.16; ball radius is 0.05. Centre y at rest is
    // ≈ 0.21 (tile top + radius). Allow some solver slop. The crucial
    // assertion is that the ball didn't tunnel below the tile bottom
    // (y < 0.0), which would mean the compound collider wasn't honored.
    assert!(
        final_pos.y > 0.10,
        "ball tunneled through the tilemap, y = {} — tilemap-generated \
         compound collider not picked up by physics2d",
        final_pos.y
    );
    // Sanity: still horizontally above the strip (no weird drift off the
    // side). The strip spans x = [0, 0.64]; ball started at x = 0.32.
    assert!(
        final_pos.x > -0.5 && final_pos.x < 1.0,
        "ball drifted off the tilemap horizontally, x = {}",
        final_pos.x
    );
}
