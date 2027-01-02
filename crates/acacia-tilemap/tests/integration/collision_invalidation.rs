use acacia_core::engine::ToScript;
use acacia_tilemap::engine::tilemap2d::Tilemap2DHandles;
use std::collections::{BTreeMap, BTreeSet};

use acacia_core::{AssetId, BodyType, Entity, Rect, RectInt, Vector2, Vector2Int};
use acacia_ecs::World;
use acacia_ecs::hierarchy::{Children, Parent};
use acacia_ecs::transform2d::Transform2D;
use acacia_loader::Handle;
use acacia_physics2d::{Collider2D, ColliderShape2D, Rigidbody2D};
use acacia_render2d::{PixelsPerUnit, TextureAtlas};
use acacia_tilemap::{
    TileCell2D, TileCollision2D, TileData2D, TileDef2D, Tilemap2D, TilemapColliderChild, TilemapColliderState,
    TilemapCollisionChunk, TilemapProjection, Tileset2D, generate_tilemap_2d_colliders_system,
};
use glam::{UVec2, Vec2};

fn setup_world() -> World {
    let mut world = World::new();
    world.register_component::<Tilemap2D>("Tilemap2D");
    world.register_component::<Rigidbody2D>("Rigidbody2D");
    world.register_component::<Collider2D>("Collider2D");
    world.register_component::<Transform2D>("Transform2D");
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");
    world.register_component::<TilemapColliderState>("TilemapColliderState");
    world.register_component::<TilemapColliderChild>("TilemapColliderChild");
    world
}

fn tile_def(collision: TileCollision2D) -> TileDef2D {
    TileDef2D {
        sprite_rect: Rect::from_min_max(Vector2::ZERO, Vector2::splat(16.0)),
        anchor: None,
        collision: Some(collision),
        navigation: None,
        occluder: None,
        properties: Default::default(),
        animation: Vec::new(),
        auto_tile: None,
        scene: None,
        draw: true,
    }
}

fn tileset_value(tile_size: UVec2, definitions: Vec<TileDef2D>) -> Tileset2D {
    acacia_tilemap::engine::tilemap2d::new_tileset_2d(
        Handle::<TextureAtlas>::new(AssetId::new()),
        tile_size,
        definitions,
    )
}

fn loaded_tileset(definitions: Vec<TileDef2D>) -> Handle<Tileset2D> {
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, tileset_value(UVec2::splat(16), definitions));
    handle
}

/// Cell bounds of a `size` grid whose min cell is the origin.
fn grid(size: UVec2) -> RectInt {
    RectInt::new(Vector2Int::ZERO, size.as_ivec2().to_script())
}

fn spawn_tilemap(world: &mut World, tileset: Handle<Tileset2D>, size: UVec2, tiles: Vec<TileCell2D>) -> Entity {
    let tilemap = Tilemap2D::default()
        .with_tileset_handle(tileset)
        .with_tile_data_handle(Handle::<TileData2D>::new(AssetId::new()))
        .with_cells(TileData2D::new(grid(size), tiles).unwrap());
    let entity = world.spawn();
    world.add_component(entity, tilemap);
    world.add_component(entity, Rigidbody2D::default().with_body_type(BodyType::Static));
    entity
}

fn children_by_chunk(world: &World, tilemap: Entity) -> BTreeMap<TilemapCollisionChunk, BTreeSet<Entity>> {
    let mut children = BTreeMap::new();
    for child in world.collect_descendants(tilemap) {
        let Some(marker) = world.get_component::<TilemapColliderChild>(child) else {
            continue;
        };
        if marker.tilemap == tilemap {
            children.entry(marker.chunk).or_insert_with(BTreeSet::new).insert(child);
        }
    }
    children
}

fn all_children(world: &World, tilemap: Entity) -> BTreeSet<Entity> {
    children_by_chunk(world, tilemap).into_values().flatten().collect()
}

fn assert_all_replaced(before: &BTreeSet<Entity>, after: &BTreeSet<Entity>) {
    assert!(!after.is_empty(), "regeneration should still emit colliders");
    assert!(
        before.is_disjoint(after),
        "full invalidation must replace every generated child"
    );
}

fn assert_box_geometry(world: &World, tilemap: Entity, size: UVec2, solid: &[bool], ppu: f32) {
    let mut boxes = Vec::new();
    for child in all_children(world, tilemap) {
        let position = world.get_component::<Transform2D>(child).unwrap().local_position();
        let half_extents = match world.get_component::<Collider2D>(child).unwrap().shape() {
            ColliderShape2D::Box { half_extents, .. } => *half_extents,
            shape => panic!("expected box collider, got {shape:?}"),
        };
        boxes.push((position, half_extents));
    }

    let tile_world = 16.0 / ppu;
    for y in 0..size.y {
        for x in 0..size.x {
            let center = Vec2::new((x as f32 + 0.5) * tile_world, (y as f32 + 0.5) * tile_world);
            let covered = boxes.iter().any(|(position, half_extents)| {
                (center.x - position.x).abs() < half_extents.x && (center.y - position.y).abs() < half_extents.y
            });
            assert_eq!(
                covered,
                solid[(y * size.x + x) as usize],
                "coverage mismatch at cell ({x}, {y})"
            );
        }
    }

    for (index, (a_position, a_half)) in boxes.iter().enumerate() {
        for (b_position, b_half) in &boxes[index + 1..] {
            let overlaps = (a_position.x - b_position.x).abs() < a_half.x + b_half.x
                && (a_position.y - b_position.y).abs() < a_half.y + b_half.y;
            assert!(!overlaps, "generated boxes overlap");
        }
    }
}

#[test]
fn one_boundary_edit_preserves_unaffected_chunk_ids_and_geometry() {
    let mut world = setup_world();
    let size = UVec2::new(128, 1);
    let tileset = loaded_tileset(vec![
        tile_def(TileCollision2D::Full),
        TileDef2D::from_rect(Rect::from_min_max(Vector2::ZERO, Vector2::splat(16.0))),
    ]);
    let entity = spawn_tilemap(&mut world, tileset, size, vec![TileCell2D::new(0); 128]);
    generate_tilemap_2d_colliders_system(&mut world);

    let before = children_by_chunk(&world, entity);
    assert_eq!(before.len(), 2, "128 cells span exactly two chunks");
    assert_eq!(before[&TilemapCollisionChunk { x: 0, y: 0 }].len(), 1);
    assert_eq!(before[&TilemapCollisionChunk { x: 1, y: 0 }].len(), 1);

    world
        .get_component_mut::<Tilemap2D>(entity)
        .unwrap()
        .set_tile(Vector2Int::new(63, 0), TileCell2D::new(1))
        .unwrap();
    generate_tilemap_2d_colliders_system(&mut world);

    let after = children_by_chunk(&world, entity);
    let dirty = TilemapCollisionChunk { x: 0, y: 0 };
    let untouched = TilemapCollisionChunk { x: 1, y: 0 };
    assert_eq!(after[&untouched], before[&untouched]);
    assert!(after[&dirty].is_disjoint(&before[&dirty]));

    let mut solid = vec![true; 128];
    solid[63] = false;
    assert_box_geometry(&world, entity, size, &solid, 100.0);
}

#[test]
fn edit_on_first_cell_of_next_chunk_regenerates_that_chunk_only() {
    let mut world = setup_world();
    let size = UVec2::new(128, 1);
    let tileset = loaded_tileset(vec![
        tile_def(TileCollision2D::Full),
        TileDef2D::from_rect(Rect::from_min_max(Vector2::ZERO, Vector2::splat(16.0))),
    ]);
    let entity = spawn_tilemap(&mut world, tileset, size, vec![TileCell2D::new(0); 128]);
    generate_tilemap_2d_colliders_system(&mut world);
    let before = children_by_chunk(&world, entity);

    world
        .get_component_mut::<Tilemap2D>(entity)
        .unwrap()
        .set_tile(Vector2Int::new(64, 0), TileCell2D::new(1))
        .unwrap();
    generate_tilemap_2d_colliders_system(&mut world);

    let after = children_by_chunk(&world, entity);
    let untouched = TilemapCollisionChunk { x: 0, y: 0 };
    let dirty = TilemapCollisionChunk { x: 1, y: 0 };
    assert_eq!(after[&untouched], before[&untouched]);
    assert!(after[&dirty].is_disjoint(&before[&dirty]));

    let mut solid = vec![true; 128];
    solid[64] = false;
    assert_box_geometry(&world, entity, size, &solid, 100.0);
}

#[test]
fn custom_polygons_remain_one_child_per_tile_across_chunks() {
    let mut world = setup_world();
    let shape = TileCollision2D::Shape(vec![Vec2::ZERO, Vec2::new(16.0, 0.0), Vec2::new(8.0, 16.0)]);
    let tileset = loaded_tileset(vec![tile_def(shape)]);
    let entity = spawn_tilemap(&mut world, tileset, UVec2::new(65, 1), vec![TileCell2D::new(0); 65]);
    generate_tilemap_2d_colliders_system(&mut world);

    let before = children_by_chunk(&world, entity);
    assert_eq!(all_children(&world, entity).len(), 65);
    assert_eq!(before[&TilemapCollisionChunk { x: 0, y: 0 }].len(), 64);
    assert_eq!(before[&TilemapCollisionChunk { x: 1, y: 0 }].len(), 1);
    assert!(all_children(&world, entity).into_iter().all(|child| matches!(
        world.get_component::<Collider2D>(child).as_deref().map(Collider2D::shape),
        Some(ColliderShape2D::Polygon { .. })
    )));

    world
        .get_component_mut::<Tilemap2D>(entity)
        .unwrap()
        .set_tile(Vector2Int::new(0, 0), TileCell2D::EMPTY)
        .unwrap();
    generate_tilemap_2d_colliders_system(&mut world);
    let after = children_by_chunk(&world, entity);

    assert_eq!(all_children(&world, entity).len(), 64);
    assert_eq!(
        after[&TilemapCollisionChunk { x: 1, y: 0 }],
        before[&TilemapCollisionChunk { x: 1, y: 0 }]
    );
}

#[test]
fn full_dependencies_and_bulk_data_replace_all_children() {
    let mut world = setup_world();
    let size = UVec2::new(128, 1);
    let tileset = loaded_tileset(vec![tile_def(TileCollision2D::Full)]);
    let entity = spawn_tilemap(&mut world, tileset.clone(), size, vec![TileCell2D::new(0); 128]);
    generate_tilemap_2d_colliders_system(&mut world);

    let mut before = all_children(&world, entity);
    world
        .get_component_mut::<Tilemap2D>(entity)
        .unwrap()
        .set_projection(TilemapProjection::Isometric);
    generate_tilemap_2d_colliders_system(&mut world);
    let mut after = all_children(&world, entity);
    assert_all_replaced(&before, &after);

    before = after;
    world.insert_resource(PixelsPerUnit::new(64.0));
    generate_tilemap_2d_colliders_system(&mut world);
    after = all_children(&world, entity);
    assert_all_replaced(&before, &after);

    before = after;
    assert!(acacia_loader::engine::handle_reload_with(
        &tileset,
        tileset_value(
            UVec2::new(32, 16),
            vec![tile_def(TileCollision2D::Shape(vec![
                Vec2::ZERO,
                Vec2::new(32.0, 0.0),
                Vec2::new(16.0, 16.0),
            ]))],
        )
    ));
    generate_tilemap_2d_colliders_system(&mut world);
    after = all_children(&world, entity);
    assert_all_replaced(&before, &after);

    before = after;
    let mut replacement = vec![TileCell2D::new(0); 128];
    replacement[4] = TileCell2D::EMPTY;
    replacement[80] = TileCell2D::EMPTY;
    let replacement_data = TileData2D::new(grid(size), replacement).unwrap();
    acacia_tilemap::engine::tilemap2d::tilemap_2d_apply_tile_data(
        &mut world.get_component_mut::<Tilemap2D>(entity).unwrap(),
        &replacement_data,
    );
    generate_tilemap_2d_colliders_system(&mut world);
    after = all_children(&world, entity);
    assert_all_replaced(&before, &after);

    before = after;
    world
        .get_component_mut::<Tilemap2D>(entity)
        .unwrap()
        .resize_bounds(grid(UVec2::new(129, 1)))
        .unwrap();
    generate_tilemap_2d_colliders_system(&mut world);
    after = all_children(&world, entity);
    assert_all_replaced(&before, &after);
}
