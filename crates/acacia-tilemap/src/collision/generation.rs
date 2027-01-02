use crate::engine::tilemap2d::Tilemap2DHandles;
use acacia_core::Entity;
use acacia_core::engine::{ToGlam, ToScript};
use acacia_ecs::transform2d::Transform2D;
use acacia_ecs::world::World;
use acacia_physics2d::Collider2D;
use acacia_physics2d::engine::apply_set_collider_shape;

use crate::tilemap::dirty_marks::DirtyInvalidation;
use crate::tilemap::{Tilemap2D, TilemapCollisionChunk};

use super::geometry::{GeneratedCollider, chunks_for_size, generate_colliders};
use super::{TilemapColliderChild, TilemapColliderState};

pub(super) fn regenerate_one(world: &mut World, tilemap_entity: Entity, ppu: f32) {
    let Some(tilemap) = world.get_component::<Tilemap2D>(tilemap_entity) else {
        return;
    };
    if tilemap.is_empty() {
        drop(tilemap);
        clear_if_generated(world, tilemap_entity);
        return;
    }
    let Some(tileset) = tilemap.tileset_handle().get() else {
        drop(tilemap);
        clear_if_generated(world, tilemap_entity);
        return;
    };

    let existing = world.get_component::<TilemapColliderState>(tilemap_entity);
    if existing
        .as_deref()
        .is_some_and(|state| state.is_current(&tilemap, &tileset, ppu))
    {
        return;
    }

    let all_chunks = || chunks_for_size(tilemap.cell_bounds().size().to_glam().as_uvec2());
    let (replace_all, chunks) = match existing.as_deref() {
        None => (true, all_chunks()),
        Some(state) if !state.dependencies_match(&tilemap, &tileset, ppu) => (true, all_chunks()),
        Some(state) => match tilemap.collision_invalidation_since(state.tilemap_revision()) {
            DirtyInvalidation::All => (true, all_chunks()),
            DirtyInvalidation::Keys(chunks) => (false, chunks),
            DirtyInvalidation::None => (true, all_chunks()),
        },
    };

    let generated = generate_colliders(&tilemap, &tileset, ppu, &chunks);
    let next_state = TilemapColliderState::new(&tilemap, tileset, ppu);
    drop(existing);
    drop(tilemap);

    if replace_all {
        despawn_prior_children(world, tilemap_entity);
    } else {
        despawn_dirty_children(world, tilemap_entity, &chunks);
    }
    for child in generated {
        spawn_child(world, tilemap_entity, child);
    }
    world.add_component(tilemap_entity, next_state);
}

fn spawn_child(world: &mut World, tilemap_entity: Entity, generated: GeneratedCollider) {
    let mut collider = Collider2D::default();
    apply_set_collider_shape(&mut collider, generated.shape);
    let child = world.spawn();
    world.add_component(child, collider);
    world.add_component(
        child,
        Transform2D::identity().with_local_position(generated.position.to_script()),
    );
    world.add_component(
        child,
        TilemapColliderChild {
            tilemap: tilemap_entity,
            chunk: generated.chunk,
        },
    );
    world.set_parent(child, tilemap_entity);
}

fn clear_if_generated(world: &mut World, tilemap_entity: Entity) {
    if world.get_component::<TilemapColliderState>(tilemap_entity).is_none() {
        return;
    }
    despawn_prior_children(world, tilemap_entity);
    world.remove_component::<TilemapColliderState>(tilemap_entity);
}

fn despawn_dirty_children(world: &mut World, tilemap_entity: Entity, chunks: &[TilemapCollisionChunk]) {
    let descendants = world.collect_descendants(tilemap_entity);
    let to_despawn: Vec<Entity> = descendants
        .into_iter()
        .filter(|child| {
            world
                .get_component::<TilemapColliderChild>(*child)
                .is_some_and(|marker| marker.tilemap == tilemap_entity && chunks.contains(&marker.chunk))
        })
        .collect();
    for child in to_despawn {
        world.despawn_recursive(child);
    }
}

fn despawn_prior_children(world: &mut World, tilemap_entity: Entity) {
    let descendants = world.collect_descendants(tilemap_entity);
    let to_despawn: Vec<Entity> = descendants
        .into_iter()
        .filter(|child| {
            world
                .get_component::<TilemapColliderChild>(*child)
                .is_some_and(|marker| marker.tilemap == tilemap_entity)
        })
        .collect();
    for child in to_despawn {
        world.despawn_recursive(child);
    }
}
