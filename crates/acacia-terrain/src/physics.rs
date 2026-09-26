//! Terrain physics collider integration.
//!
//! Spec the design notes §7 ("Physics Integration"). Per active tile,
//! the streaming system maintains a heightfield collider in the
//! physics world. Holes (per the tile's [`HoleMask`]) are encoded as
//! the [`HOLE_SENTINEL_HEIGHT`] value, which Rapier interprets as
//! "no collision at this vertex".
//!
//! Slice 6 lands:
//!
//! - [`TerrainCollider`]: marker component placed on a [`TerrainTile`]
//!   entity once its collider is in the physics world. Replaces the
//!   spec's `rapier3d::ColliderHandle` field with a typed marker —
//!   the actual `Collider3D` is the existing
//!   [`acacia_physics3d::Collider3D`] component on the same entity, so
//!   the standard `acacia-physics` insert/remove plumbing handles
//!   collider lifecycle.
//! - [`create_terrain_collider`]: pure function turning a
//!   [`TileData`] + parent terrain geometry into a
//!   [`Collider3D::Heightfield`]. Decodes the tile's heightmap blob
//!   (R16Unorm or R32Float), reshapes into Rapier's row-major
//!   `Vec<Vec<f32>>`, and substitutes [`HOLE_SENTINEL_HEIGHT`] for
//!   any vertex flagged in the hole mask.
//! - [`sync_terrain_colliders_system`]: ECS system. For every
//!   `TerrainTile` whose state is `Active`, ensures it carries a
//!   [`acacia_physics3d::Collider3D::Heightfield`] + [`TerrainCollider`]
//!   marker, plus a [`acacia_physics3d::ColliderProps3D`] (carrying the
//!   per-terrain friction + restitution) and a
//!   [`acacia_physics3d::Layers3D`] (carrying the per-terrain
//!   collision-group membership). For tiles whose state transitions
//!   away from `Active`, removes all four. When an authoring stroke
//!   ends (the upload system clears a non-empty `dirty_region` and
//!   latches [`TerrainTile::pending_collider_rebuild`]), the system
//!   re-decodes the heightmap and atomically replaces the existing
//!   `Collider3D` so the physics surface tracks the visible mesh —
//!   per spec §7 line ~717 ("rebuilt from the modified heightmap on
//!   mouse-up").
//!
//! Phase Gate failure-mode "Rapier collider for hole-only tile"
//! (spec §15 line 1909) is exercised by the
//! `all_holes_produces_all_sentinel_heights_without_panic` test.

use acacia_core::Entity;
use acacia_ecs::world::World;
use acacia_ecs::LocalTransform3D;
use acacia_ecs::{Active, Component};
use acacia_physics3d::{Collider3D, ColliderProps3D, Layers3D, PhysicsMaterial3D};
use glam::{Quat, UVec2, Vec3};
use serde::{Deserialize, Serialize};

use crate::components::{Terrain3D, TerrainTile, TileState};
use crate::data::{HeightmapFormat, TerrainData, TileData};
use crate::hole_mask::HOLE_SENTINEL_HEIGHT;
use crate::query::sample_height_nearest;

/// Resolve the per-terrain `collision_resolution` setting against the
/// tile's source heightmap resolution. Per spec §7 ("Physics
/// Integration"), the collider runs on a separately-sized grid so it
/// stays cheap to query and store; the visible mesh resolution is a
/// separate concern. The "typically `heightmap_resolution / 2`" default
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
        // Defensive: every legal `TileData` carries a `HoleMask`
        // bounded to `1..=MAX_RESOLUTION`, so this branch is unreachable
        // in practice. Returning `0` here would propagate into the
        // `Collider3D::heightfield` allocation; returning `1` keeps the
        // shape non-degenerate.
        return 1;
    }
    if requested == 0 {
        // Spec default: half the heightmap resolution.
        return (source_resolution / 2).max(1);
    }
    requested.min(source_resolution)
}

/// Marker placed on a tile entity once its physics collider is live.
///
/// The spec models this as carrying a `rapier3d::ColliderHandle`
/// directly; we delegate handle storage to the existing
/// [`acacia_physics3d::Collider3D`] component on the same entity, so this
/// type is a zero-sized marker. Presence of the marker means "this
/// tile's collider has been registered in the physics world"; the
/// streaming/physics sync system uses it to detect first-time
/// collider insertion vs. dirty re-uploads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Component, Serialize, Deserialize)]
pub struct TerrainCollider;

/// Build a [`Collider3D::Heightfield`] from a tile's heightmap + hole
/// mask. The resulting collider sits at the tile's world-XZ origin
/// and extends `tile_world_size` metres on each side; Y heights are
/// world units (already remapped from R16Unorm via `height_range`).
///
/// Hole vertices are substituted with [`HOLE_SENTINEL_HEIGHT`] per
/// spec §7 so they remove themselves from collision tests.
///
/// `collision_resolution` controls the **physics-side** grid
/// resolution, decoupled from the visible mesh:
///
/// - `0` (the default) -> "auto" -> `source_heightmap_resolution / 2`,
///   per spec §7 ("typically `heightmap_resolution / 2`"). Keeps the
///   collider cheap to query without sacrificing visual detail.
/// - any positive value is clamped to the source heightmap resolution
///   so the collider never oversamples.
///
/// The downsample uses strided sampling — `stride =
/// source_resolution / phys_resolution`, then `heights[(i, j)] =
/// src[(i * stride, j * stride)]`. Deterministic, preserves sharp
/// features (cliffs, ridges) that a box-average filter would soften,
/// and matches the spec's implicit choice when it phrases the default
/// as "every other vertex".
///
/// The tile's resolution is guaranteed `>= 1` because every legal
/// `TileData` carries a `HoleMask` constructed via
/// `HoleMask::new` / `try_new` / `from_packed`, all of which bound
/// resolution to `1..=MAX_RESOLUTION`. The zero-resolution
/// defensive branch was removed in the slice-6 review pass after the
/// reviewer flagged it as dead code.
pub fn create_terrain_collider(
    tile: &TileData,
    tile_world_size: f32,
    height_range: (f32, f32),
    format: HeightmapFormat,
    collision_resolution: u32,
) -> Collider3D {
    let heights = decode_height_grid(tile, format, height_range, collision_resolution);
    // Rapier scales the heightfield by `scale.x / (cols - 1)` on X and
    // `scale.z / (rows - 1)` on Z; supplying `tile_world_size` for
    // both axes gives the spec's "tile_world_size metres per tile
    // edge" mapping with Y in raw world units (scale.y = 1.0). The
    // scale is INDEPENDENT of `collision_resolution` — a coarser grid
    // still covers the same `tile_world_size x tile_world_size` patch
    // of world, just with fewer vertices, so Rapier's per-cell math
    // widens to match.
    Collider3D::heightfield(heights, Vec3::new(tile_world_size, 1.0, tile_world_size))
}

/// Build the [`ColliderProps3D`] + [`Layers3D`] components the
/// physics-sync system reads when it inserts a tile collider into
/// Rapier. Spec §7 `[physics]` block: the per-terrain `friction`,
/// `restitution`, and `collision_groups_membership` values land on
/// these components so the existing
/// [`acacia_physics3d::systems::physics_sync`] path picks them up via
/// the same `build_rapier_collider` pipeline used by every other
/// collider in the engine.
///
/// `TerrainData::collision_groups_filter` is intentionally NOT
/// forwarded to a per-collider override here — the existing
/// physics filter pipeline is project-wide
/// [`acacia_physics3d::CollisionMatrix3D`]; the per-terrain `filter`
/// field is preserved on [`TerrainData`] for asset round-tripping
/// (and for the C# mirror) but the project-wide matrix is what
/// actually filters at runtime. Wiring a per-collider filter
/// override would require extending `Layers3D`, which is out of scope
/// for this slice.
pub fn create_terrain_physics_props(data: &TerrainData) -> (ColliderProps3D, Layers3D) {
    let props = ColliderProps3D {
        material: PhysicsMaterial3D {
            friction: data.friction,
            restitution: data.restitution,
            ..PhysicsMaterial3D::default()
        },
        ..ColliderProps3D::default()
    };
    let layers = Layers3D::from_bits(data.collision_groups_membership);
    (props, layers)
}

/// Decode the tile's heightmap blob into a row-major `Vec<Vec<f32>>`
/// the `Collider3D::Heightfield` shape expects. Hole vertices become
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
    tile: &TileData,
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

/// ECS sync system: for each `TerrainTile` whose state is `Active`,
/// ensure a `Collider3D::Heightfield` + `TerrainCollider` marker are
/// present. For tiles whose state is anything else, remove both.
///
/// The system needs the parent [`Terrain3D`] component to pick up the
/// `tile_world_size`. The tile's [`TileData`] is read from the
/// `tile_data` handle on the [`TerrainTile`] component — the system
/// is a no-op for tiles whose handle has no loaded data yet (e.g. a
/// tile in `Loaded` state that the upload system hasn't promoted to
/// `Active`).
pub fn sync_terrain_colliders_system(world: &mut World) {
    let work = collect_collider_work(world);
    for action in work {
        apply_collider_action(world, action);
    }
}

struct ColliderAction {
    entity: Entity,
    kind: ColliderActionKind,
}

enum ColliderActionKind {
    /// New collider plus the tile's world-space XZ origin (the
    /// `(0, 0)` corner of its heightfield), used to position the
    /// `LocalTransform3D` so Rapier sees the tile at the right
    /// world location. Without the transform every tile collider
    /// would sit at world origin — fine for a 1-tile terrain, broken
    /// for anything else.
    ///
    /// The [`ColliderProps3D`] + [`Layers3D`] are populated from the
    /// parent terrain's [`TerrainData::friction`],
    /// [`TerrainData::restitution`], and
    /// [`TerrainData::collision_groups_membership`] — the
    /// `physics_sync` system reads them when it inserts the Rapier
    /// collider so the per-terrain physics material lands on the
    /// actual collision shape.
    Insert(Collider3D, Vec3, ColliderProps3D, Layers3D),
    /// Re-decode the heightmap and overwrite the existing
    /// [`Collider3D`] in place. Emitted when the upload system has
    /// just cleared a `dirty_region` on an `Active` tile (i.e. an
    /// authoring stroke ended). The `LocalTransform3D`,
    /// [`ColliderProps3D`], [`Layers3D`], and [`TerrainCollider`]
    /// marker are left untouched so other systems observing the
    /// tile do not see a transient teardown.
    Rebuild(Collider3D),
    /// Stroke-end latch is set but the rebuild inputs are no longer
    /// resolvable (handle evicted, parent missing, terrain data
    /// dropped). Clear the latch anyway so the persistence side
    /// stops re-encoding and spawning write threads every tick. A
    /// future stroke will re-set the latch once the tile data is
    /// live again.
    ///
    /// We pick the "clear immediately" policy over a retry-with-cap
    /// because the failure modes are all "the world moved on": the
    /// tile got evicted between persistence and physics, the parent
    /// terrain despawned, etc. Retrying a few more ticks is unlikely
    /// to make the inputs reappear; if they DO reappear the next
    /// stroke will latch again naturally.
    ClearStaleRebuildLatch,
    Remove,
}

fn collect_collider_work(world: &World) -> Vec<ColliderAction> {
    let mut work = Vec::new();
    let tile_tid = acacia_core::ComponentTypeId::of::<TerrainTile>();
    for table in world.archetypes().tables(Active) {
        if !table.has_component(tile_tid) {
            continue;
        }
        for (_, entity) in table.rows(Active) {
            if !world.is_component_enabled::<TerrainTile>(entity) {
                continue;
            }
            let Some(tile) = world.get_component::<TerrainTile>(entity) else {
                continue;
            };
            let has_marker = world.get_component::<TerrainCollider>(entity).is_some();
            let should_have_collider = tile.state == TileState::Active;
            if should_have_collider && !has_marker {
                if let Some((collider, origin, props, layers)) =
                    build_collider_for_tile(world, entity, &tile)
                {
                    work.push(ColliderAction {
                        entity: entity,
                        kind: ColliderActionKind::Insert(collider, origin, props, layers),
                    });
                }
            } else if should_have_collider && has_marker && tile.pending_collider_rebuild {
                // Stroke-end rebuild: an authoring tool modified the
                // heightmap during the previous frame and the upload
                // system has now flushed the GPU dirty rect; rebuild
                // the heightfield collider so the physics surface
                // matches the visible mesh. Spec §7 line ~717.
                if let Some((collider, _origin, _props, _layers)) =
                    build_collider_for_tile(world, entity, &tile)
                {
                    work.push(ColliderAction {
                        entity: entity,
                        kind: ColliderActionKind::Rebuild(collider),
                    });
                } else {
                    // The latch is set but we cannot rebuild — the
                    // tile's data handle / parent terrain is no
                    // longer resolvable. Without this branch the
                    // latch would stay set forever and the
                    // persistence system would re-encode + spawn a
                    // fresh write thread every tick (a thread spawn
                    // storm against a tile we can't actually rebuild).
                    // Clear the latch so the pipeline returns to
                    // steady state. Logged at warn so the editor
                    // surfaces the misordering if it ever happens
                    // outside the eviction race.
                    tracing::warn!(
                        "sync_terrain_colliders_system: clearing stale \
                         pending_collider_rebuild latch on tile {:?} — \
                         tile data, parent, or terrain handle is no longer \
                         resolvable (likely evicted between persistence and \
                         physics phases)",
                        tile.coord,
                    );
                    work.push(ColliderAction {
                        entity: entity,
                        kind: ColliderActionKind::ClearStaleRebuildLatch,
                    });
                }
            } else if !should_have_collider && has_marker {
                work.push(ColliderAction {
                    entity: entity,
                    kind: ColliderActionKind::Remove,
                });
            }
        }
    }
    work
}

fn build_collider_for_tile(
    world: &World,
    tile_entity: Entity,
    tile: &TerrainTile,
) -> Option<(Collider3D, Vec3, ColliderProps3D, Layers3D)> {
    // Walk up to the parent Terrain3D to get tile_world_size + format.
    let parent_entity = world
        .get_component::<acacia_ecs::hierarchy::Parent>(tile_entity)
        .map(|p| p.0)?;
    let terrain = world.get_component::<Terrain3D>(parent_entity)?;
    let terrain_data = terrain.terrain_data.get()?;
    let tile_data = tile.tile_data.as_ref().and_then(|h| h.get())?;
    let world_origin = terrain.world_origin_xz;
    let tile_world_size = terrain.tile_world_size;
    // Per-terrain `collision_resolution` takes precedence over the
    // asset's value: the Rust-side `Terrain3D` field is what C# scripts
    // and the scene loader write through; the `TerrainData` value is
    // the on-disk default that the loader records. Falling back to
    // the asset's value (when the component still holds the
    // default-zero "auto") keeps `terrain.toml`-driven overrides
    // working without forcing every spawn site to copy them in.
    let collision_resolution = if terrain.collision_resolution != 0 {
        terrain.collision_resolution
    } else {
        terrain_data.collision_resolution
    };
    let collider =
        create_terrain_collider_from_arcs(&tile_data, &terrain_data, collision_resolution);
    let (props, layers) = create_terrain_physics_props(&terrain_data);
    // Position the tile entity at its world-space `(0, 0)` corner
    // plus the parent terrain's `world_origin_xz`. Rapier's
    // `HeightField` is sized to one tile, so this LocalTransform3D
    // is what places it correctly in the physics world.
    let origin = tile_collider_origin(tile.coord, tile_world_size, world_origin);
    Some((collider, origin, props, layers))
}

fn create_terrain_collider_from_arcs(
    tile_data: &TileData,
    terrain_data: &TerrainData,
    collision_resolution: u32,
) -> Collider3D {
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
        ColliderActionKind::Insert(collider, origin, props, layers) => {
            world.add_component(action.entity, collider);
            world.add_component(action.entity, props);
            world.add_component(action.entity, layers);
            world.add_component(
                action.entity,
                LocalTransform3D {
                    position: origin,
                    rotation: Quat::IDENTITY,
                    scale: Vec3::ONE,
                },
            );
            world.add_component(action.entity, TerrainCollider);
            // First-time insert already reads the freshest tile
            // data, so drop any stale rebuild latch the tile may
            // have carried across a prior unload/reload cycle.
            if let Some(mut tile) = world
                .get_component::<TerrainTile>(action.entity)
                .map(|tile| tile.clone())
            {
                if tile.pending_collider_rebuild {
                    tile.pending_collider_rebuild = false;
                    world.add_component(action.entity, tile);
                }
            }
        }
        ColliderActionKind::Rebuild(collider) => {
            // Atomic replace: `add_component` overwrites an
            // existing component of the same type, so in-flight
            // physics queries observe either the pre-edit or the
            // post-edit collider — never a partially-initialised
            // shape. ColliderProps3D / Layers3D / LocalTransform3D /
            // TerrainCollider marker are reused as-is (none of
            // them change on an edit).
            world.add_component(action.entity, collider);
            // Clear the latch so subsequent ticks don't keep
            // rebuilding the collider until another stroke flips
            // it back on.
            if let Some(mut tile) = world
                .get_component::<TerrainTile>(action.entity)
                .map(|tile| tile.clone())
            {
                tile.pending_collider_rebuild = false;
                world.add_component(action.entity, tile);
            }
        }
        ColliderActionKind::ClearStaleRebuildLatch => {
            // Just clear the latch — no collider work. See the
            // `ClearStaleRebuildLatch` doc-comment for the rationale.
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
            let _ = world.remove_component::<ColliderProps3D>(action.entity);
            let _ = world.remove_component::<Layers3D>(action.entity);
            let _ = world.remove_component::<TerrainCollider>(action.entity);
            // LocalTransform3D stays — it's a generic position
            // component the scene system may have wired elsewhere.
            // Removing it would risk breaking tile entities that
            // serve other purposes after they leave the Active
            // state.
        }
    }
}

/// Convenience: world-space XZ origin (the `(0, 0)` corner) of a tile.
/// The collider expects to be transformed by this position; the
/// physics-sync system / node-tree system places a `LocalTransform3D`
/// on the tile entity using this value.
///
/// `world_origin_xz` is the parent terrain's
/// [`Terrain3D::world_origin_xz`] field — added so a terrain placed
/// away from the world origin (e.g. centered, or side-by-side with
/// other terrains) gets its colliders at the right world position.
/// Pass `glam::Vec2::ZERO` for the legacy / single-terrain case.
pub fn tile_collider_origin(
    coord: UVec2,
    tile_world_size: f32,
    world_origin_xz: glam::Vec2,
) -> Vec3 {
    Vec3::new(
        world_origin_xz.x + coord.x as f32 * tile_world_size,
        0.0,
        world_origin_xz.y + coord.y as f32 * tile_world_size,
    )
}

#[cfg(test)]
#[path = "tests/physics/mod.rs"]
mod tests;
