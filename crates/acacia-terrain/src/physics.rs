//! Terrain physics collider integration.
//!
//! Per active tile, the streaming system maintains a heightfield
//! collider in the physics world. Holes (per the tile's [`HoleMask`])
//! are encoded as the [`HOLE_SENTINEL_HEIGHT`] value, which Rapier
//! interprets as "no collision at this vertex".
//!
//! Slice 6 lands:
//!
//! - [`TerrainCollider`]: marker component placed on a [`TerrainTile`]
//!   entity once its collider is in the physics world. A typed marker
//!   rather than a `rapier3d::ColliderHandle` field —
//!   the actual `Collider3D` is the existing
//!   [`acacia_physics3d::Collider3D`] component on the same entity, so
//!   the standard `acacia-physics` insert/remove plumbing handles
//!   collider lifecycle.
//! - [`create_terrain_collider`]: pure function turning a
//!   [`TerrainTileData`] + parent terrain geometry into a
//!   [`ColliderShape3D::Heightfield`]. Decodes the tile's heightmap blob
//!   (R16Unorm or R32Float), reshapes into Rapier's row-major
//!   `Vec<Vec<f32>>`, and substitutes [`HOLE_SENTINEL_HEIGHT`] for
//!   any vertex flagged in the hole mask.
//! - [`sync_terrain_colliders_system`]: ECS system. For every
//!   `TerrainTile` whose state is `Active`, ensures it carries a
//!   [`acacia_physics3d::Collider3D`] with a heightfield shape and the
//!   per-terrain material and collision filter, plus the [`TerrainCollider`]
//!   marker. For tiles whose state transitions away from `Active`, removes
//!   both. When an authoring stroke
//!   ends (the upload system clears a non-empty `dirty_region` and
//!   latches [`TerrainTile::pending_collider_rebuild`]), the system
//!   re-decodes the heightmap and atomically replaces the shape of the
//!   existing `Collider3D` so the physics surface tracks the visible mesh —
//!   rebuilt from the modified heightmap on mouse-up.
//!
//! The failure mode "Rapier collider for hole-only tile" is exercised
//! by the `all_holes_produces_all_sentinel_heights_without_panic` test.

use acacia_core::engine::{ToGlam, ToScript};
use std::collections::HashMap;
use std::sync::Arc;

use acacia_core::{Entity, HeightmapFormat, Resource, Vector3};
use acacia_ecs::Transform3D;
use acacia_ecs::world::World;
use acacia_ecs::{Active, Component};
use acacia_physics3d::engine::{apply_set_collider_shape, apply_set_collider_surface};
use acacia_physics3d::{Collider3D, ColliderShape3D};
use glam::{UVec2, Vec3};
use serde::{Deserialize, Serialize};

use crate::components::{Terrain3D, TerrainTile, TileState};
use crate::data::{TerrainData, TerrainTileData};
use crate::hole_mask::HOLE_SENTINEL_HEIGHT;
use crate::query::sample_height_nearest;

/// Resolve the per-terrain `collision_resolution` setting against the
/// tile's source heightmap resolution. The collider runs on a
/// separately-sized grid so it stays cheap to query and store; the
/// visible mesh resolution is a separate concern. The "typically
/// `heightmap_resolution / 2`" default
/// lives here.
///
/// Rules (all clamped, never panic):
/// - `requested == 0` -> `heightmap_resolution / 2` (with `1` as the
///   floor when halving a tiny resolution would underflow). This is
///   the "auto" path every existing call site uses by default.
/// - `requested > source_resolution` -> clamp DOWN to
///   `source_resolution`. We never oversample the heightfield past the
///   data the tile actually carries.
/// - any other positive value passes through unchanged. The caller is
///   responsible for picking a sensible value (the C# wrapper enforces
///   the power-of-2 / `[8, heightmap_resolution]` envelope before the
///   value reaches the Rust side).
pub fn resolve_collision_resolution(requested: u32, source_resolution: u32) -> u32 {
    if source_resolution == 0 {
        // Defensive: every legal `TerrainTileData` carries a `HoleMask`
        // bounded to `1..=MAX_RESOLUTION`, so this branch is unreachable
        // in practice. Returning `0` here would propagate into the
        // heightfield allocation; returning `1` keeps the shape
        // non-degenerate.
        return 1;
    }
    if requested == 0 {
        // Default: half the heightmap resolution.
        return (source_resolution / 2).max(1);
    }
    requested.min(source_resolution)
}

/// Marker placed on a tile entity once its physics collider is live.
///
/// Rather than carrying a `rapier3d::ColliderHandle`
/// directly, we delegate handle storage to the existing
/// [`acacia_physics3d::Collider3D`] component on the same entity, so this
/// type is a zero-sized marker. Presence of the marker means "this
/// tile's collider has been registered in the physics world"; the
/// streaming/physics sync system uses it to detect first-time
/// collider insertion vs. dirty re-uploads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Component, Serialize, Deserialize)]
pub struct TerrainCollider;

/// Build the [`ColliderShape3D::Heightfield`] of a tile's collider from the
/// tile's heightmap + hole mask. The resulting shape sits at the tile's world-XZ origin
/// and extends `tile_world_size` metres on each side; Y heights are
/// world units (already remapped from R16Unorm via `height_range`).
///
/// Hole vertices are substituted with [`HOLE_SENTINEL_HEIGHT`] so
/// they remove themselves from collision tests.
///
/// `collision_resolution` controls the **physics-side** grid
/// resolution, decoupled from the visible mesh:
///
/// - `0` (the default) -> "auto" -> `source_heightmap_resolution / 2`.
///   Keeps the collider cheap to query without sacrificing visual detail.
/// - any positive value is clamped to the source heightmap resolution
///   so the collider never oversamples.
///
/// The downsample uses strided sampling — `stride =
/// source_resolution / phys_resolution`, then `heights[(i, j)] =
/// src[(i * stride, j * stride)]`. Deterministic, preserves sharp
/// features (cliffs, ridges) that a box-average filter would soften,
/// and matches the "every other vertex" default.
///
/// The tile's resolution is guaranteed `>= 1` because every legal
/// `TerrainTileData` carries a `HoleMask` constructed via
/// `HoleMask::new` / `try_new` / `from_packed`, all of which bound
/// resolution to `1..=MAX_RESOLUTION`. The zero-resolution
/// defensive branch was removed in the slice-6 review pass after the
/// reviewer flagged it as dead code.
pub fn create_terrain_collider(
    tile: &TerrainTileData,
    tile_world_size: f32,
    height_range: (f32, f32),
    format: HeightmapFormat,
    collision_resolution: u32,
) -> ColliderShape3D {
    let heights = decode_height_grid(tile, format, height_range, collision_resolution);
    // Rapier scales the heightfield by `scale.x / (cols - 1)` on X and
    // `scale.z / (rows - 1)` on Z; supplying `tile_world_size` for
    // both axes gives the "tile_world_size metres per tile
    // edge" mapping with Y in raw world units (scale.y = 1.0). The
    // scale is INDEPENDENT of `collision_resolution` — a coarser grid
    // still covers the same `tile_world_size x tile_world_size` patch
    // of world, just with fewer vertices, so Rapier's per-cell math
    // widens to match.
    ColliderShape3D::heightfield(heights, Vector3::new(tile_world_size, 1.0, tile_world_size))
}

/// Build the collider settings of a terrain's tiles: the terrain's material
/// and collision filter, on the default shape that each tile replaces with
/// its heightfield.
pub fn create_terrain_physics_props(data: &TerrainData) -> Collider3D {
    let mut collider = Collider3D::default().with_filter(data.collision_filter);
    apply_set_collider_surface(&mut collider, data.friction, data.restitution);
    collider
}

/// Decode the tile's heightmap blob into a row-major `Vec<Vec<f32>>`
/// the `ColliderShape3D::Heightfield` shape expects. Hole vertices become
/// [`HOLE_SENTINEL_HEIGHT`].
///
/// When `collision_resolution` resolves to a value smaller than the
/// source heightmap resolution, the grid is downsampled via strided
/// sampling (every Nth vertex) — see `create_terrain_collider`'s
/// doc-comment for the rationale. The `(0, 0)` corner is always
/// retained so adjacent tiles still meet at their shared edge.
///
/// Defensive against short / malformed payloads: any out-of-range
/// read falls back to the height-range minimum (or sentinel for
/// holes), mirroring [`crate::query::sample_height_nearest`].
fn decode_height_grid(
    tile: &TerrainTileData,
    format: HeightmapFormat,
    height_range: (f32, f32),
    collision_resolution: u32,
) -> Vec<Vec<f32>> {
    let source_resolution = tile.hole_mask.resolution();
    let phys_resolution = resolve_collision_resolution(collision_resolution, source_resolution);
    // Integer stride into the source grid. `source / phys` is
    // guaranteed `>= 1` by `resolve_collision_resolution` clamping
    // `phys <= source`. The final sample at index `phys - 1` lands at
    // source index `(phys - 1) * stride`, which is always `< source`
    // for `phys <= source` — so we never run off the end.
    let stride = (source_resolution / phys_resolution).max(1) as usize;
    let phys_res = phys_resolution as usize;
    let mut rows = Vec::with_capacity(phys_res);
    for i in 0..phys_resolution {
        let mut row = Vec::with_capacity(phys_res);
        let src_y = (i as usize * stride) as u32;
        for j in 0..phys_resolution {
            let src_x = (j as usize * stride) as u32;
            let is_hole = tile.hole_mask.is_hole(src_x, src_y).unwrap_or(false);
            if is_hole {
                row.push(HOLE_SENTINEL_HEIGHT);
            } else {
                row.push(sample_height_nearest(
                    &tile.heightmap,
                    format,
                    source_resolution,
                    height_range,
                    src_x,
                    src_y,
                ));
            }
        }
        rows.push(row);
    }
    rows
}

/// Retained input snapshots for every live `TerrainCollider` entity.
///
/// Storing the `Arc<TerrainTileData>` and `Arc<TerrainData>` actually built
/// into each tile's `Collider3D` lets `sync_terrain_colliders_system` detect
/// in-place asset reloads via `Arc::ptr_eq` even without `render-3d`, while
/// keeping `TerrainCollider` a zero-sized marker component.
#[derive(Debug, Default)]
struct TerrainColliderCache {
    entries: HashMap<Entity, BuiltColliderInputs>,
}

impl Resource for TerrainColliderCache {}

#[derive(Debug, Clone)]
struct BuiltColliderInputs {
    tile_data: Arc<TerrainTileData>,
    terrain_data: Arc<TerrainData>,
    origin: Vec3,
    collision_resolution: u32,
}

impl BuiltColliderInputs {
    fn matches(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.tile_data, &other.tile_data)
            && Arc::ptr_eq(&self.terrain_data, &other.terrain_data)
            && self.origin == other.origin
            && self.collision_resolution == other.collision_resolution
    }
}

/// ECS sync system: for each `TerrainTile` whose state is `Active` under an
/// enabled [`Terrain3D`], ensure a heightfield `Collider3D` +
/// `TerrainCollider` marker are present. For any other tile, remove both.
///
/// The system needs the parent [`Terrain3D`] component to pick up the
/// `tile_world_size`. The tile's [`TerrainTileData`] is read from the
/// `tile_data` handle on the [`TerrainTile`] component — the system
/// is a no-op for tiles whose handle has no loaded data yet (e.g. a
/// tile in `Loaded` state that the upload system hasn't promoted to
/// `Active`).
pub fn sync_terrain_colliders_system(world: &mut World) {
    let work = collect_collider_work(world);
    for action in work {
        apply_collider_action(world, action);
    }
    prune_dead_collider_cache_entries(world);
}

fn ensure_collider_cache(world: &mut World) {
    if world.get_resource::<TerrainColliderCache>().is_none() {
        world.insert_resource(TerrainColliderCache::default());
    }
}

fn prune_dead_collider_cache_entries(world: &mut World) {
    let dead: Vec<Entity> = world
        .get_resource::<TerrainColliderCache>()
        .map(|cache| {
            cache
                .entries
                .keys()
                .copied()
                .filter(|entity| !world.is_alive(*entity))
                .collect()
        })
        .unwrap_or_default();
    if !dead.is_empty()
        && let Some(mut cache) = world.get_resource_mut::<TerrainColliderCache>()
    {
        for entity in dead {
            cache.entries.remove(&entity);
        }
    }
}

struct ColliderAction {
    entity: Entity,
    kind: ColliderActionKind,
}

enum ColliderActionKind {
    /// New collider plus the tile's world-space XZ origin (the
    /// `(0, 0)` corner of its heightfield), used to position the
    /// `Transform3D` so Rapier sees the tile at the right
    /// world location. Without the transform every tile collider
    /// would sit at world origin — fine for a 1-tile terrain, broken
    /// for anything else.
    ///
    /// The collider's settings come from the
    /// parent terrain's [`TerrainData::friction`],
    /// [`TerrainData::restitution`], and
    /// [`TerrainData::collision_filter`] — the
    /// `physics_sync_3d` system reads them when it inserts the Rapier
    /// collider so the per-terrain physics material lands on the
    /// actual collision shape.
    Insert(Collider3D, Vec3, BuiltColliderInputs),
    /// Re-decode the heightmap and replace the existing [`Collider3D`]
    /// and its `Transform3D` origin in place. Emitted when an authoring
    /// stroke ended (`pending_collider_rebuild`) or when the tile or
    /// `TerrainData` asset reloaded in place. The [`TerrainCollider`]
    /// marker is left untouched so other systems observing the tile do
    /// not see a transient teardown.
    Rebuild(Collider3D, Vec3, BuiltColliderInputs),
    /// Stroke-end latch is set but the rebuild inputs are no longer
    /// resolvable (handle evicted, parent missing, terrain data
    /// dropped). Clear the latch anyway so the sync stops retrying
    /// the rebuild every tick. A future stroke will re-set the latch
    /// once the tile data is live again.
    ClearStaleRebuildLatch,
    Remove,
}

fn collect_collider_work(world: &World) -> Vec<ColliderAction> {
    let mut work = Vec::new();
    let cache = world.get_resource::<TerrainColliderCache>();
    world.query_each::<(Entity, &TerrainTile, Option<&TerrainCollider>), Active, ()>(|(entity, tile, marker)| {
        let has_marker = marker.is_some();
        let terrain_active = parent_terrain_is_active(world, entity);
        let should_have_collider = tile.state == TileState::Active && terrain_active;
        if should_have_collider && !has_marker {
            if let Some(inputs) = resolve_collider_inputs(world, entity, tile) {
                let (collider, origin) = build_collider_from_inputs(&inputs);
                work.push(ColliderAction {
                    entity,
                    kind: ColliderActionKind::Insert(collider, origin, inputs),
                });
            }
        } else if should_have_collider && has_marker {
            let current_inputs = resolve_collider_inputs(world, entity, tile);
            let cached_matches = match (&current_inputs, cache.as_ref().and_then(|c| c.entries.get(&entity))) {
                (Some(current), Some(cached)) => cached.matches(current),
                _ => false,
            };
            let needs_rebuild = tile.pending_collider_rebuild || (current_inputs.is_some() && !cached_matches);
            if needs_rebuild {
                if let Some(inputs) = current_inputs {
                    let (collider, origin) = build_collider_from_inputs(&inputs);
                    work.push(ColliderAction {
                        entity,
                        kind: ColliderActionKind::Rebuild(collider, origin, inputs),
                    });
                } else {
                    tracing::warn!(
                        "sync_terrain_colliders_system: clearing stale \
                         pending_collider_rebuild latch on tile {:?} — \
                         tile data, parent, or terrain handle is no longer \
                         resolvable",
                        tile.coord,
                    );
                    work.push(ColliderAction {
                        entity,
                        kind: ColliderActionKind::ClearStaleRebuildLatch,
                    });
                }
            }
        } else if !should_have_collider && has_marker {
            work.push(ColliderAction {
                entity,
                kind: ColliderActionKind::Remove,
            });
        } else if !terrain_active && tile.pending_collider_rebuild {
            work.push(ColliderAction {
                entity,
                kind: ColliderActionKind::ClearStaleRebuildLatch,
            });
        }
    });
    work
}

/// Whether the tile's parent [`Terrain3D`] is enabled on an active entity.
/// A disabled terrain keeps its tiles but takes their colliders out of the
/// physics world.
fn parent_terrain_is_active(world: &World, tile_entity: Entity) -> bool {
    world
        .get_component::<acacia_ecs::hierarchy::Parent>(tile_entity)
        .is_some_and(|parent| world.query_one::<&Terrain3D, Active, ()>(parent.0).is_some())
}

/// Cheaply gather the asset `Arc`s and geometry inputs needed to check
/// staleness or build a tile's collider.
fn resolve_collider_inputs(world: &World, tile_entity: Entity, tile: &TerrainTile) -> Option<BuiltColliderInputs> {
    let parent_entity = world
        .get_component::<acacia_ecs::hierarchy::Parent>(tile_entity)
        .map(|p| p.0)?;
    let terrain = world.get_component::<Terrain3D>(parent_entity)?;
    let terrain_data = terrain.terrain_data.get()?;
    let tile_data = tile.tile_data.as_ref().and_then(|h| h.get())?;
    let collision_resolution = if terrain.collision_resolution != 0 {
        terrain.collision_resolution
    } else {
        terrain_data.collision_resolution
    };
    let origin = tile_collider_origin(tile.coord, terrain_data.tile_world_size, terrain.world_origin_xz);
    Some(BuiltColliderInputs {
        tile_data,
        terrain_data,
        origin,
        collision_resolution,
    })
}

fn build_collider_from_inputs(inputs: &BuiltColliderInputs) -> (Collider3D, Vec3) {
    let shape = create_terrain_collider_from_arcs(&inputs.tile_data, &inputs.terrain_data, inputs.collision_resolution);
    let mut collider = create_terrain_physics_props(&inputs.terrain_data);
    apply_set_collider_shape(&mut collider, shape);
    (collider, inputs.origin)
}

fn create_terrain_collider_from_arcs(
    tile_data: &TerrainTileData,
    terrain_data: &TerrainData,
    collision_resolution: u32,
) -> ColliderShape3D {
    create_terrain_collider(
        tile_data,
        terrain_data.tile_world_size,
        terrain_data.height_range,
        terrain_data.heightmap_format,
        collision_resolution,
    )
}

fn apply_collider_action(world: &mut World, action: ColliderAction) {
    match action.kind {
        ColliderActionKind::Insert(collider, origin, inputs) => {
            world.add_component(action.entity, collider);
            world.add_component(
                action.entity,
                Transform3D::identity().with_local_position(origin.to_script()),
            );
            world.add_component(action.entity, TerrainCollider);
            ensure_collider_cache(world);
            if let Some(mut cache) = world.get_resource_mut::<TerrainColliderCache>() {
                cache.entries.insert(action.entity, inputs);
            }
            if let Some(mut tile) = world
                .get_component::<TerrainTile>(action.entity)
                .map(|tile| tile.clone())
                && tile.pending_collider_rebuild
            {
                tile.pending_collider_rebuild = false;
                world.add_component(action.entity, tile);
            }
        }
        ColliderActionKind::Rebuild(collider, origin, inputs) => {
            world.add_component(action.entity, collider);
            if let Some(mut transform) = world.get_component_mut::<Transform3D>(action.entity) {
                if transform.local_position().to_glam() != origin {
                    transform.set_local_position(origin.to_script());
                }
            } else {
                world.add_component(
                    action.entity,
                    Transform3D::identity().with_local_position(origin.to_script()),
                );
            }
            ensure_collider_cache(world);
            if let Some(mut cache) = world.get_resource_mut::<TerrainColliderCache>() {
                cache.entries.insert(action.entity, inputs);
            }
            if let Some(mut tile) = world
                .get_component::<TerrainTile>(action.entity)
                .map(|tile| tile.clone())
                && tile.pending_collider_rebuild
            {
                tile.pending_collider_rebuild = false;
                world.add_component(action.entity, tile);
            }
        }
        ColliderActionKind::ClearStaleRebuildLatch => {
            if let Some(mut tile) = world
                .get_component::<TerrainTile>(action.entity)
                .map(|tile| tile.clone())
            {
                tile.pending_collider_rebuild = false;
                world.add_component(action.entity, tile);
            }
        }
        ColliderActionKind::Remove => {
            let _ = world.remove_component::<Collider3D>(action.entity);
            let _ = world.remove_component::<TerrainCollider>(action.entity);
            if let Some(mut cache) = world.get_resource_mut::<TerrainColliderCache>() {
                cache.entries.remove(&action.entity);
            }
        }
    }
}

/// Convenience: world-space XZ origin (the `(0, 0)` corner) of a tile.
/// The collider expects to be transformed by this position; the
/// physics-sync system / node-tree system places a `Transform3D`
/// on the tile entity using this value.
///
/// `world_origin_xz` is the parent terrain's
/// [`Terrain3D::world_origin_xz`] field — added so a terrain placed
/// away from the world origin (e.g. centered, or side-by-side with
/// other terrains) gets its colliders at the right world position.
/// Pass `glam::Vec2::ZERO` for the legacy / single-terrain case.
pub fn tile_collider_origin(coord: UVec2, tile_world_size: f32, world_origin_xz: glam::Vec2) -> Vec3 {
    Vec3::new(
        world_origin_xz.x + coord.x as f32 * tile_world_size,
        0.0,
        world_origin_xz.y + coord.y as f32 * tile_world_size,
    )
}

#[cfg(test)]
#[path = "tests/physics/mod.rs"]
mod tests;
