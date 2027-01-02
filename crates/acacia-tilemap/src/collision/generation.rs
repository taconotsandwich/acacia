use std::sync::Arc;

use crate::engine::tilemap2d::Tilemap2DHandles;
use acacia_core::Entity;
use acacia_core::engine::{ToGlam, ToScript};
use acacia_ecs::engine::{despawn_children, spawn_child};
use acacia_ecs::transform2d::Transform2D;
use acacia_ecs::world::World;
use acacia_physics2d::engine::apply_set_collider_shape;
use acacia_physics2d::{Collider2D, ColliderShape2D};
use glam::Vec2;

use crate::tilemap::dirty_marks::DirtyInvalidation;
use crate::tilemap::{Tilemap2D, TilemapCollisionChunk};

use super::dependencies::BuiltCollider;
use super::geometry::{ColliderSource, build_collider, chunk_sources, chunks_for_size};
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

    let layout = tilemap.grid(tileset.tile_size, ppu);
    let min = tilemap.cell_bounds().min().to_glam();
    let plans: Vec<ChunkPlan> = chunks
        .into_iter()
        .map(|chunk| {
            let built = match existing.as_deref() {
                Some(state) if !replace_all => state.children.get(&chunk).map_or(&[][..], Vec::as_slice),
                _ => &[],
            };
            ChunkPlan::new(world, chunk, chunk_sources(&tilemap, &tileset, &layout, chunk), built)
        })
        .collect();
    let mut next_state = TilemapColliderState::new(&tilemap, Arc::clone(&tileset), ppu);
    drop(existing);
    drop(tilemap);

    if replace_all {
        despawn_prior_children(world, tilemap_entity);
    } else if let Some(mut state) = world.get_component_mut::<TilemapColliderState>(tilemap_entity) {
        next_state.children = std::mem::take(&mut state.children);
    }
    for plan in plans {
        for stale in plan.stale {
            world.despawn_recursive(stale);
        }
        let built = plan.colliders.into_iter().map(|(source, kept)| BuiltCollider {
            source,
            entity: kept.unwrap_or_else(|| {
                let (position, shape) = build_collider(&source, &tileset, &layout, min, ppu);
                spawn_collider(world, tilemap_entity, plan.chunk, position, shape)
            }),
        });
        let built = built.collect();
        next_state.children.insert(plan.chunk, built);
    }
    world.add_component(tilemap_entity, next_state);
}

/// What becomes of the colliders of one chunk. Children whose tiles are what
/// they were stay, so an edit touches only the colliders it changes.
struct ChunkPlan {
    chunk: TilemapCollisionChunk,
    /// Every collider of the chunk, with the child that already stands for it.
    colliders: Vec<(ColliderSource, Option<Entity>)>,
    /// Children no source asks for.
    stale: Vec<Entity>,
}

impl ChunkPlan {
    /// Match `sources` with the children `built` before. Both are in
    /// [`ColliderSource::order`].
    fn new(world: &World, chunk: TilemapCollisionChunk, sources: Vec<ColliderSource>, built: &[BuiltCollider]) -> Self {
        let mut stale = Vec::new();
        let mut built = built.iter().peekable();
        let colliders = sources
            .into_iter()
            .map(|source| {
                while let Some(gone) = built.next_if(|child| child.source.order() < source.order()) {
                    stale.push(gone.entity);
                }
                let kept = built
                    .next_if(|child| child.source.order() == source.order())
                    .and_then(|child| {
                        let stays = child.source == source && world.is_alive(child.entity);
                        if !stays {
                            stale.push(child.entity);
                        }
                        stays.then_some(child.entity)
                    });
                (source, kept)
            })
            .collect();
        stale.extend(built.map(|child| child.entity));
        Self {
            chunk,
            colliders,
            stale,
        }
    }
}

fn spawn_collider(
    world: &mut World,
    tilemap_entity: Entity,
    chunk: TilemapCollisionChunk,
    position: Vec2,
    shape: ColliderShape2D,
) -> Entity {
    let mut collider = Collider2D::default();
    apply_set_collider_shape(&mut collider, shape);
    let transform = Transform2D::identity().with_local_position(position.to_script());
    let marker = TilemapColliderChild {
        tilemap: tilemap_entity,
        chunk,
    };
    spawn_child(world, tilemap_entity, (collider, transform, marker))
}

fn clear_if_generated(world: &mut World, tilemap_entity: Entity) {
    if world.get_component::<TilemapColliderState>(tilemap_entity).is_none() {
        return;
    }
    despawn_prior_children(world, tilemap_entity);
    world.remove_component::<TilemapColliderState>(tilemap_entity);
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
    despawn_children(world, tilemap_entity, &to_despawn);
}
