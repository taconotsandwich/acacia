use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use acacia_core::Entity;
use acacia_ecs::transform2d::LocalTransform2D;
use acacia_ecs::world::World;
use acacia_physics2d::Collider2D;
use glam::{UVec2, Vec2};

use crate::tilemap::{iso_grid_to_local, Projection, Tilemap};
use crate::tileset::TileCollision;

use super::merge::{build_solid_mask, greedy_merge_solids};
use super::{TilemapColliderChild, TilemapColliderState};

pub(super) fn regenerate_one(world: &mut World, tilemap_entity: Entity, ppu: f32) {
    let (tiles, size, projection, tile_world_size, tileset_arc) = {
        let Some(tilemap) = world.get_component::<Tilemap>(tilemap_entity) else {
            return;
        };
        if tilemap.is_empty() {
            return;
        }
        let Some(tileset_arc) = tilemap.tileset().get() else {
            return;
        };
        let tile_world_size = Vec2::new(
            tileset_arc.tile_size.x as f32 / ppu,
            tileset_arc.tile_size.y as f32 / ppu,
        );
        (
            tilemap.tiles().to_vec(),
            tilemap.size(),
            tilemap.projection(),
            tile_world_size,
            tileset_arc,
        )
    };

    let tileset_id = {
        let tilemap = world
            .get_component::<Tilemap>(tilemap_entity)
            .expect("tilemap exists per the candidate scan");
        tilemap.tileset().id()
    };

    let hash = compute_hash(&tiles, tileset_id, tileset_arc.tile_size, projection, ppu);

    if let Some(existing) = world.get_component::<TilemapColliderState>(tilemap_entity) {
        if existing.tiles_hash == hash {
            return;
        }
    }

    despawn_prior_children(world, tilemap_entity);

    let solid_mask = build_solid_mask(&tiles, &tileset_arc, size);
    let merged = greedy_merge_solids(&solid_mask, size);

    for rect in merged {
        let (position, collider) = match projection {
            Projection::Orthogonal => {
                let center = Vec2::new(
                    (rect.x as f32 + rect.w as f32 * 0.5) * tile_world_size.x,
                    (rect.y as f32 + rect.h as f32 * 0.5) * tile_world_size.y,
                );
                let half_extents = Vec2::new(
                    rect.w as f32 * 0.5 * tile_world_size.x,
                    rect.h as f32 * 0.5 * tile_world_size.y,
                );
                (center, Collider2D::Box { half_extents })
            }
            Projection::Isometric => {
                let min = Vec2::new(rect.x as f32 - 0.5, rect.y as f32 - 0.5);
                let max = min + Vec2::new(rect.w as f32, rect.h as f32);
                let centre = iso_grid_to_local((min + max) * 0.5, tile_world_size);
                let vertices = [
                    Vec2::new(min.x, min.y),
                    Vec2::new(min.x, max.y),
                    Vec2::new(max.x, max.y),
                    Vec2::new(max.x, min.y),
                ]
                .into_iter()
                .map(|g| iso_grid_to_local(g, tile_world_size) - centre)
                .collect();
                (centre, Collider2D::Polygon { vertices })
            }
        };
        spawn_child(world, tilemap_entity, position, collider);
    }

    for ty in 0..size.y {
        for tx in 0..size.x {
            let i = (ty as usize) * (size.x as usize) + tx as usize;
            let Some(tile_id) = tiles[i] else { continue };
            let Some(def) = tileset_arc.tiles.get(tile_id as usize) else {
                continue;
            };
            let Some(TileCollision::Shape(points)) = def.collision.as_ref() else {
                continue;
            };
            let vertices: Vec<Vec2> = points
                .iter()
                .map(|p| Vec2::new(p.x / ppu, p.y / ppu))
                .collect();
            let tile_min_local = match projection {
                Projection::Orthogonal => Vec2::new(tx as f32, ty as f32) * tile_world_size,
                Projection::Isometric => {
                    iso_grid_to_local(Vec2::new(tx as f32, ty as f32), tile_world_size)
                        - tile_world_size * 0.5
                }
            };
            spawn_child(
                world,
                tilemap_entity,
                tile_min_local,
                Collider2D::Polygon { vertices },
            );
        }
    }

    world.add_component(tilemap_entity, TilemapColliderState { tiles_hash: hash });
}

fn spawn_child(world: &mut World, tilemap_entity: Entity, position: Vec2, collider: Collider2D) {
    let child = world.spawn();
    world.add_component(child, collider);
    world.add_component(
        child,
        LocalTransform2D {
            position,
            ..Default::default()
        },
    );
    world.add_component(
        child,
        TilemapColliderChild {
            tilemap: tilemap_entity,
        },
    );
    world.set_parent(child, tilemap_entity);
}

fn despawn_prior_children(world: &mut World, tilemap_entity: Entity) {
    let descendants = world.collect_descendants(tilemap_entity);
    let to_despawn: Vec<Entity> = descendants
        .into_iter()
        .filter(|child| {
            world
                .get_component::<TilemapColliderChild>(*child)
                .map(|m| m.tilemap == tilemap_entity)
                .unwrap_or(false)
        })
        .collect();
    for child in to_despawn {
        world.despawn_recursive(child);
    }
}

fn compute_hash(
    tiles: &[Option<u16>],
    tileset_id: acacia_core::AssetId,
    tile_size: UVec2,
    projection: Projection,
    ppu: f32,
) -> u64 {
    let mut hasher = DefaultHasher::new();
    tiles.hash(&mut hasher);
    tileset_id.uuid().hash(&mut hasher);
    tile_size.x.hash(&mut hasher);
    tile_size.y.hash(&mut hasher);
    (projection as u32).hash(&mut hasher);
    ppu.to_bits().hash(&mut hasher);
    hasher.finish()
}
