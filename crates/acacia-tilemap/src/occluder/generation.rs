use crate::engine::tilemap2d::Tilemap2DHandles;
use acacia_core::Entity;
use acacia_core::engine::{ToGlam, ToScript};
use acacia_ecs::Active;
use acacia_ecs::transform2d::Transform2D;
use acacia_ecs::world::World;
use acacia_light2d::ShadowCaster;

use crate::tilemap::dirty_marks::DirtyInvalidation;
use crate::tilemap::{Tilemap2D, TilemapCollisionChunk};

use super::geometry::{GeneratedOccluder, generate_occluders};
use super::{TilemapOccluderChild, TilemapOccluderState};

pub(super) fn regenerate_one(world: &mut World, tilemap_entity: Entity, ppu: f32) {
    let Some(query) = world.query_one::<&Tilemap2D, Active, ()>(tilemap_entity) else {
        clear_if_generated(world, tilemap_entity);
        return;
    };
    let tilemap = query.get();
    if tilemap.is_empty() || !ppu.is_finite() || ppu <= 0.0 {
        drop(query);
        clear_if_generated(world, tilemap_entity);
        return;
    }
    let Some(tileset) = tilemap
        .tileset_handle()
        .get()
        .filter(|ts| ts.tile_size().to_glam().min_element() > 0)
    else {
        drop(query);
        clear_if_generated(world, tilemap_entity);
        return;
    };

    let existing = world.get_component::<TilemapOccluderState>(tilemap_entity);
    if existing
        .as_deref()
        .is_some_and(|state| state.is_current(tilemap, &tileset, ppu))
    {
        return;
    }

    let all_chunks = || TilemapCollisionChunk::chunks_for_size(tilemap.cell_bounds().size().to_glam().as_uvec2());
    let (replace_all, chunks) = match existing.as_deref() {
        None => (true, all_chunks()),
        Some(state) if !state.dependencies_match(tilemap, &tileset, ppu) => (true, all_chunks()),
        Some(state) => match tilemap.collision_invalidation_since(state.tilemap_revision()) {
            DirtyInvalidation::All => (true, all_chunks()),
            DirtyInvalidation::Keys(chunks) => (false, chunks),
            DirtyInvalidation::None => {
                // Only non-chunk metadata (tint, sort layer/order, layer color)
                // changed: keep every existing occluder child and advance the
                // observed revision.
                let revision = tilemap.content_revision();
                drop(existing);
                drop(query);
                if let Some(mut state) = world.get_component_mut::<TilemapOccluderState>(tilemap_entity) {
                    state.set_tilemap_revision(revision);
                }
                return;
            }
        },
    };

    let generated = generate_occluders(tilemap, &tileset, ppu, &chunks);
    let next_state = TilemapOccluderState::new(tilemap, tileset, ppu);
    drop(existing);
    drop(query);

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

fn spawn_child(world: &mut World, tilemap_entity: Entity, generated: GeneratedOccluder) {
    let Ok(caster) = ShadowCaster::default().with_shape(generated.vertices.to_script()) else {
        return;
    };
    let child = world.spawn();
    world.add_component(child, caster);
    world.add_component(
        child,
        Transform2D::identity().with_local_position(generated.position.to_script()),
    );
    world.add_component(
        child,
        TilemapOccluderChild {
            tilemap: tilemap_entity,
            chunk: generated.chunk,
        },
    );
    world.set_parent(child, tilemap_entity);
}

fn clear_if_generated(world: &mut World, tilemap_entity: Entity) {
    if world.get_component::<TilemapOccluderState>(tilemap_entity).is_none() {
        return;
    }
    despawn_prior_children(world, tilemap_entity);
    world.remove_component::<TilemapOccluderState>(tilemap_entity);
}

fn despawn_dirty_children(world: &mut World, tilemap_entity: Entity, chunks: &[TilemapCollisionChunk]) {
    let descendants = world.collect_descendants(tilemap_entity);
    let to_despawn: Vec<Entity> = descendants
        .into_iter()
        .filter(|child| {
            world
                .get_component::<TilemapOccluderChild>(*child)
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
                .get_component::<TilemapOccluderChild>(*child)
                .is_some_and(|marker| marker.tilemap == tilemap_entity)
        })
        .collect();
    for child in to_despawn {
        world.despawn_recursive(child);
    }
}
