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
//!   the actual `Collider` is the existing
//!   [`acacia_physics::Collider`] component on the same entity, so
//!   the standard `acacia-physics` insert/remove plumbing handles
//!   collider lifecycle.
//! - [`create_terrain_collider`]: pure function turning a
//!   [`TerrainTileData`] + parent terrain geometry into a
//!   [`Collider::Heightfield`]. Decodes the tile's heightmap blob
//!   (R16Unorm or R32Float), reshapes into Rapier's row-major
//!   `Vec<Vec<f32>>`, and substitutes [`HOLE_SENTINEL_HEIGHT`] for
//!   any vertex flagged in the hole mask.
//! - [`sync_terrain_colliders_system`]: ECS system. For every
//!   `TerrainTile` whose state is `Active`, ensures it carries a
//!   [`acacia_physics::Collider::Heightfield`] + [`TerrainCollider`]
//!   marker, plus a [`acacia_physics::ColliderProps`] (carrying the
//!   per-terrain friction + restitution) and a
//!   [`acacia_physics::Layers`] (carrying the per-terrain
//!   collision-group membership). For tiles whose state transitions
//!   away from `Active`, removes all four. When an authoring stroke
//!   ends (the upload system clears a non-empty `dirty_region` and
//!   latches [`TerrainTile::pending_collider_rebuild`]), the system
//!   re-decodes the heightmap and atomically replaces the existing
//!   `Collider` so the physics surface tracks the visible mesh —
//!   per spec §7 line ~717 ("rebuilt from the modified heightmap on
//!   mouse-up").
//!
//! Phase Gate failure-mode "Rapier collider for hole-only tile"
//! (spec §15 line 1909) is exercised by the
//! `all_holes_produces_all_sentinel_heights_without_panic` test.

use acacia_core::Entity;
use acacia_ecs::world::World;
use acacia_ecs::Component;
use acacia_ecs::LocalTransform3D;
use acacia_physics::{Collider, ColliderProps, Layers, PhysicsMaterial};
use glam::{Quat, UVec2, Vec3};
use serde::{Deserialize, Serialize};

use crate::components::{Terrain, TerrainTile, TileState};
use crate::data::{HeightmapFormat, TerrainData, TerrainTileData};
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
        // Defensive: every legal `TerrainTileData` carries a `HoleMask`
        // bounded to `1..=MAX_RESOLUTION`, so this branch is unreachable
        // in practice. Returning `0` here would propagate into the
        // `Collider::heightfield` allocation; returning `1` keeps the
        // shape non-degenerate.
        return 1;
    }
    if requested == 0 {
        // Spec default: half the heightmap resolution.
        return (source_resolution / 2).max(1);
    }
    requested.min(source_resolution)
}

/// Sentinel height value substituted for hole vertices. Rapier treats
/// any vertex at this value as non-collidable, matching the spec's
/// §7 "Collision Resolution" guidance ("hole vertices are set to a
/// sentinel height in the Rapier `HeightField`").
pub(crate) const HOLE_SENTINEL_HEIGHT: f32 = f32::MIN;

/// Marker placed on a tile entity once its physics collider is live.
///
/// The spec models this as carrying a `rapier3d::ColliderHandle`
/// directly; we delegate handle storage to the existing
/// [`acacia_physics::Collider`] component on the same entity, so this
/// type is a zero-sized marker. Presence of the marker means "this
/// tile's collider has been registered in the physics world"; the
/// streaming/physics sync system uses it to detect first-time
/// collider insertion vs. dirty re-uploads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Component, Serialize, Deserialize)]
pub struct TerrainCollider;

/// Build a [`Collider::Heightfield`] from a tile's heightmap + hole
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
) -> Collider {
    let heights = decode_height_grid(tile, format, height_range, collision_resolution);
    // Rapier scales the heightfield by `scale.x / (cols - 1)` on X and
    // `scale.z / (rows - 1)` on Z; supplying `tile_world_size` for
    // both axes gives the spec's "tile_world_size metres per tile
    // edge" mapping with Y in raw world units (scale.y = 1.0). The
    // scale is INDEPENDENT of `collision_resolution` — a coarser grid
    // still covers the same `tile_world_size x tile_world_size` patch
    // of world, just with fewer vertices, so Rapier's per-cell math
    // widens to match.
    Collider::heightfield(heights, Vec3::new(tile_world_size, 1.0, tile_world_size))
}

/// Build the [`ColliderProps`] + [`Layers`] components the
/// physics-sync system reads when it inserts a tile collider into
/// Rapier. Spec §7 `[physics]` block: the per-terrain `friction`,
/// `restitution`, and `collision_groups_membership` values land on
/// these components so the existing
/// [`acacia_physics::systems::physics_sync`] path picks them up via
/// the same `build_rapier_collider` pipeline used by every other
/// collider in the engine.
///
/// `TerrainData::collision_groups_filter` is intentionally NOT
/// forwarded to a per-collider override here — the existing
/// physics filter pipeline is project-wide
/// [`acacia_physics::CollisionMatrix`]; the per-terrain `filter`
/// field is preserved on [`TerrainData`] for asset round-tripping
/// (and for the C# mirror) but the project-wide matrix is what
/// actually filters at runtime. Wiring a per-collider filter
/// override would require extending `Layers`, which is out of scope
/// for this slice.
pub fn create_terrain_physics_props(data: &TerrainData) -> (ColliderProps, Layers) {
    let props = ColliderProps {
        material: PhysicsMaterial {
            friction: data.friction,
            restitution: data.restitution,
            ..PhysicsMaterial::default()
        },
        ..ColliderProps::default()
    };
    let layers = Layers::from_bits(data.collision_groups_membership);
    (props, layers)
}

/// Decode the tile's heightmap blob into a row-major `Vec<Vec<f32>>`
/// the `Collider::Heightfield` shape expects. Hole vertices become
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

/// ECS sync system: for each `TerrainTile` whose state is `Active`,
/// ensure a `Collider::Heightfield` + `TerrainCollider` marker are
/// present. For tiles whose state is anything else, remove both.
///
/// The system needs the parent [`Terrain`] component to pick up the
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
    /// The [`ColliderProps`] + [`Layers`] are populated from the
    /// parent terrain's [`TerrainData::friction`],
    /// [`TerrainData::restitution`], and
    /// [`TerrainData::collision_groups_membership`] — the
    /// `physics_sync` system reads them when it inserts the Rapier
    /// collider so the per-terrain physics material lands on the
    /// actual collision shape.
    Insert(Collider, Vec3, ColliderProps, Layers),
    /// Re-decode the heightmap and overwrite the existing
    /// [`Collider`] in place. Emitted when the upload system has
    /// just cleared a `dirty_region` on an `Active` tile (i.e. an
    /// authoring stroke ended). The `LocalTransform3D`,
    /// [`ColliderProps`], [`Layers`], and [`TerrainCollider`]
    /// marker are left untouched so other systems observing the
    /// tile do not see a transient teardown.
    Rebuild(Collider),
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
    for table in world.archetypes().tables_iter() {
        if !table.has_component(tile_tid) {
            continue;
        }
        for entity in table.entities() {
            let Some(tile) = world.get_component::<TerrainTile>(*entity) else {
                continue;
            };
            let has_marker = world.get_component::<TerrainCollider>(*entity).is_some();
            let should_have_collider = tile.state == TileState::Active;
            if should_have_collider && !has_marker {
                if let Some((collider, origin, props, layers)) =
                    build_collider_for_tile(world, *entity, tile)
                {
                    work.push(ColliderAction {
                        entity: *entity,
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
                    build_collider_for_tile(world, *entity, tile)
                {
                    work.push(ColliderAction {
                        entity: *entity,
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
                        entity: *entity,
                        kind: ColliderActionKind::ClearStaleRebuildLatch,
                    });
                }
            } else if !should_have_collider && has_marker {
                work.push(ColliderAction {
                    entity: *entity,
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
) -> Option<(Collider, Vec3, ColliderProps, Layers)> {
    // Walk up to the parent Terrain to get tile_world_size + format.
    let parent_entity = world
        .get_component::<acacia_ecs::hierarchy::Parent>(tile_entity)
        .map(|p| p.0)?;
    let terrain = world.get_component::<Terrain>(parent_entity)?;
    let terrain_data = terrain.terrain_data.get()?;
    let tile_data = tile.tile_data.as_ref().and_then(|h| h.get())?;
    let world_origin = terrain.world_origin_xz;
    let tile_world_size = terrain.tile_world_size;
    // Per-terrain `collision_resolution` takes precedence over the
    // asset's value: the Rust-side `Terrain` field is what C# scripts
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
    tile_data: &TerrainTileData,
    terrain_data: &TerrainData,
    collision_resolution: u32,
) -> Collider {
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
            if let Some(mut tile) = world.get_component::<TerrainTile>(action.entity).cloned() {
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
            // shape. ColliderProps / Layers / LocalTransform3D /
            // TerrainCollider marker are reused as-is (none of
            // them change on an edit).
            world.add_component(action.entity, collider);
            // Clear the latch so subsequent ticks don't keep
            // rebuilding the collider until another stroke flips
            // it back on.
            if let Some(mut tile) = world.get_component::<TerrainTile>(action.entity).cloned() {
                tile.pending_collider_rebuild = false;
                world.add_component(action.entity, tile);
            }
        }
        ColliderActionKind::ClearStaleRebuildLatch => {
            // Just clear the latch — no collider work. See the
            // `ClearStaleRebuildLatch` doc-comment for the rationale.
            if let Some(mut tile) = world.get_component::<TerrainTile>(action.entity).cloned() {
                tile.pending_collider_rebuild = false;
                world.add_component(action.entity, tile);
            }
        }
        ColliderActionKind::Remove => {
            let _ = world.remove_component::<Collider>(action.entity);
            let _ = world.remove_component::<ColliderProps>(action.entity);
            let _ = world.remove_component::<Layers>(action.entity);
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
/// [`Terrain::world_origin_xz`] field — added so a terrain placed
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
mod tests {
    use super::*;
    use crate::hole_mask::HoleMask;

    fn build_tile(resolution: u32, format: HeightmapFormat) -> TerrainTileData {
        let bpt = format.bytes_per_texel();
        let bytes = vec![0u8; (resolution * resolution) as usize * bpt];
        TerrainTileData {
            coord: UVec2::ZERO,
            heightmap: bytes,
            heightmap_mips: Vec::new(),
            splatmaps: Vec::new(),
            hole_mask: HoleMask::new(resolution),
            detail_density: Vec::new(),
            normal_map: Vec::new(),
        }
    }

    fn ramp_tile_r16(resolution: u32) -> TerrainTileData {
        let mut bytes = Vec::with_capacity((resolution * resolution) as usize * 2);
        for _ in 0..resolution {
            for x in 0..resolution {
                let v = ((x * u16::MAX as u32) / (resolution.max(2) - 1)) as u16;
                bytes.extend_from_slice(&v.to_le_bytes());
            }
        }
        TerrainTileData {
            coord: UVec2::ZERO,
            heightmap: bytes,
            heightmap_mips: Vec::new(),
            splatmaps: Vec::new(),
            hole_mask: HoleMask::new(resolution),
            detail_density: Vec::new(),
            normal_map: Vec::new(),
        }
    }

    #[test]
    fn flat_tile_produces_flat_heightfield() {
        let tile = build_tile(5, HeightmapFormat::R16Unorm);
        // Pass `5` (== source resolution) so the existing assertions
        // about `heights.len() == 5` still hold; the
        // collision-resolution downsample is covered by its own
        // dedicated tests below.
        let collider =
            create_terrain_collider(&tile, 100.0, (-50.0, 500.0), HeightmapFormat::R16Unorm, 5);
        match collider {
            Collider::Heightfield { heights, scale } => {
                assert_eq!(heights.len(), 5);
                for row in &heights {
                    assert_eq!(row.len(), 5);
                    for &h in row {
                        assert!((h - -50.0).abs() < 1e-3, "expected min height, got {h}");
                    }
                }
                assert_eq!(scale, Vec3::new(100.0, 1.0, 100.0));
            }
            other => panic!("expected Heightfield, got {other:?}"),
        }
    }

    #[test]
    fn ramp_tile_produces_increasing_x_heights() {
        let tile = ramp_tile_r16(5);
        let collider =
            create_terrain_collider(&tile, 100.0, (0.0, 100.0), HeightmapFormat::R16Unorm, 5);
        let Collider::Heightfield { heights, .. } = collider else {
            panic!("expected Heightfield");
        };
        // Each row should be strictly increasing in X.
        for row in &heights {
            for window in row.windows(2) {
                assert!(
                    window[1] > window[0],
                    "non-increasing ramp: {} -> {}",
                    window[0],
                    window[1],
                );
            }
        }
    }

    #[test]
    fn hole_vertex_becomes_sentinel() {
        let mut tile = build_tile(4, HeightmapFormat::R16Unorm);
        tile.hole_mask.set_hole(2, 1, true).unwrap();
        let collider =
            create_terrain_collider(&tile, 100.0, (-50.0, 500.0), HeightmapFormat::R16Unorm, 4);
        let Collider::Heightfield { heights, .. } = collider else {
            panic!("expected Heightfield");
        };
        assert_eq!(heights[1][2], HOLE_SENTINEL_HEIGHT);
        // Adjacent vertex is still solid.
        assert!(heights[1][1] != HOLE_SENTINEL_HEIGHT);
        assert!(heights[1][3] != HOLE_SENTINEL_HEIGHT);
    }

    /// Phase Gate failure-mode test (spec §15 line 1909): a tile with
    /// every vertex a hole produces an all-sentinel HeightField and
    /// Collider::heightfield does not panic.
    #[test]
    fn all_holes_produces_all_sentinel_heights_without_panic() {
        let mut tile = build_tile(8, HeightmapFormat::R16Unorm);
        for y in 0..8 {
            for x in 0..8 {
                tile.hole_mask.set_hole(x, y, true).unwrap();
            }
        }
        let collider =
            create_terrain_collider(&tile, 256.0, (-50.0, 500.0), HeightmapFormat::R16Unorm, 8);
        let Collider::Heightfield { heights, scale } = collider else {
            panic!("expected Heightfield");
        };
        assert_eq!(heights.len(), 8);
        for row in &heights {
            for &h in row {
                assert_eq!(h, HOLE_SENTINEL_HEIGHT);
            }
        }
        assert_eq!(scale, Vec3::new(256.0, 1.0, 256.0));
    }

    #[test]
    fn r32_float_heightmap_decodes_raw_values() {
        let resolution: u32 = 3;
        let mut bytes = Vec::with_capacity((resolution * resolution) as usize * 4);
        for i in 0..(resolution * resolution) {
            bytes.extend_from_slice(&(i as f32 * 10.0).to_le_bytes());
        }
        let tile = TerrainTileData {
            coord: UVec2::ZERO,
            heightmap: bytes,
            heightmap_mips: Vec::new(),
            splatmaps: Vec::new(),
            hole_mask: HoleMask::new(resolution),
            detail_density: Vec::new(),
            normal_map: Vec::new(),
        };
        let collider = create_terrain_collider(
            &tile,
            100.0,
            (0.0, 100.0), // ignored for R32F
            HeightmapFormat::R32Float,
            resolution,
        );
        let Collider::Heightfield { heights, .. } = collider else {
            panic!("expected Heightfield");
        };
        // R32Float values pass through sample_height_nearest unmodified
        // (after the height_range clamp). Our test heights 0, 10, 20...
        // all clamp to [0, 100]. Verify first and last cells.
        assert!((heights[0][0] - 0.0).abs() < 1e-3);
        assert!((heights[2][2] - 80.0).abs() < 1e-3);
    }

    #[test]
    fn minimum_one_by_one_tile_produces_single_height() {
        // Edge case: smallest legal tile (1x1) — verifies the inner
        // loops handle the single-vertex case without underflow on
        // any of the (resolution - 1) divisions Rapier does internally.
        let tile = TerrainTileData {
            coord: UVec2::ZERO,
            heightmap: vec![0xff, 0xff],
            heightmap_mips: Vec::new(),
            splatmaps: Vec::new(),
            hole_mask: HoleMask::from_packed(1, vec![0]).unwrap(),
            detail_density: Vec::new(),
            normal_map: Vec::new(),
        };
        let collider =
            create_terrain_collider(&tile, 64.0, (-10.0, 10.0), HeightmapFormat::R16Unorm, 1);
        let Collider::Heightfield { heights, .. } = collider else {
            panic!("expected Heightfield");
        };
        assert_eq!(heights.len(), 1);
        assert_eq!(heights[0].len(), 1);
        // u16::MAX in R16Unorm with range (-10, 10) decodes to ~10.0.
        assert!((heights[0][0] - 10.0).abs() < 1e-3);
    }

    #[test]
    fn tile_collider_origin_translates_by_grid_coord() {
        let origin = tile_collider_origin(UVec2::new(3, 2), 128.0, glam::Vec2::ZERO);
        assert_eq!(origin, Vec3::new(384.0, 0.0, 256.0));
    }

    #[test]
    fn tile_collider_origin_includes_terrain_world_origin() {
        // World-origin offset must add to the tile's per-coord
        // position; otherwise a terrain placed at (100, 50) would
        // have colliders at (0..n*tile_size, 0..n*tile_size).
        let origin = tile_collider_origin(UVec2::new(3, 2), 128.0, glam::Vec2::new(100.0, 50.0));
        assert_eq!(origin, Vec3::new(100.0 + 384.0, 0.0, 50.0 + 256.0));
    }

    #[test]
    fn terrain_collider_marker_is_zero_sized_and_eq() {
        assert_eq!(std::mem::size_of::<TerrainCollider>(), 0);
        assert_eq!(TerrainCollider, TerrainCollider);
    }

    // ---------------------------------------------------------------
    // collision_resolution downsample (spec §7 "Physics Integration")
    // ---------------------------------------------------------------
    //
    // The four tests below pin the four behaviours the spec calls out
    // for the per-terrain `collision_resolution` field: `0` -> auto
    // half-res, explicit value passes through, oversized clamps down
    // to the source, and the world extent is independent of the grid
    // resolution. `Collider::Heightfield::heights` in this codebase
    // stores VERTICES (not cells); a source resolution of 64 with
    // stride 2 produces a 32-vertex coarse grid. See the
    // `flat_tile_produces_flat_heightfield` test above for the same
    // convention.
    //
    // The `tile_world_size` argument to `create_terrain_collider` is
    // a per-tile world extent in metres; it is independent of the
    // collider grid resolution by design (Rapier's per-cell math
    // adapts to whatever row/col count we hand it).

    /// `collision_resolution = 0` resolves to `source / 2` per the
    /// spec default.
    #[test]
    fn collision_resolution_zero_uses_half_heightmap_res() {
        let tile = build_tile(64, HeightmapFormat::R16Unorm);
        let collider =
            create_terrain_collider(&tile, 256.0, (-50.0, 500.0), HeightmapFormat::R16Unorm, 0);
        let Collider::Heightfield { heights, .. } = collider else {
            panic!("expected Heightfield");
        };
        // 64 / 2 = 32 vertices per side.
        assert_eq!(heights.len(), 32);
        assert_eq!(heights[0].len(), 32);
    }

    /// An explicit `collision_resolution` value passes through (no
    /// auto, no rounding) provided it is `<= source_resolution`.
    #[test]
    fn collision_resolution_uses_explicit_value() {
        let tile = build_tile(64, HeightmapFormat::R16Unorm);
        let collider =
            create_terrain_collider(&tile, 256.0, (-50.0, 500.0), HeightmapFormat::R16Unorm, 16);
        let Collider::Heightfield { heights, .. } = collider else {
            panic!("expected Heightfield");
        };
        assert_eq!(heights.len(), 16);
        assert_eq!(heights[0].len(), 16);
    }

    /// A `collision_resolution` value greater than the source
    /// heightmap resolution is clamped DOWN to the source — we never
    /// oversample data that the tile does not actually carry.
    #[test]
    fn collision_resolution_clamped_to_heightmap_res() {
        let tile = build_tile(64, HeightmapFormat::R16Unorm);
        let collider = create_terrain_collider(
            &tile,
            256.0,
            (-50.0, 500.0),
            HeightmapFormat::R16Unorm,
            1024,
        );
        let Collider::Heightfield { heights, .. } = collider else {
            panic!("expected Heightfield");
        };
        // Falls back to the source resolution (64), not the requested
        // 1024. Otherwise the collider would index off the end of the
        // heightmap blob and either underflow or panic.
        assert_eq!(heights.len(), 64);
        assert_eq!(heights[0].len(), 64);
    }

    /// Downsampling the grid does NOT change the world extent of the
    /// collider — the scale stays at `tile_world_size` regardless of
    /// `collision_resolution`. Rapier's per-cell math compensates.
    #[test]
    fn collision_resolution_preserves_world_extent() {
        let tile = build_tile(64, HeightmapFormat::R16Unorm);
        let collider =
            create_terrain_collider(&tile, 64.0, (-50.0, 500.0), HeightmapFormat::R16Unorm, 16);
        let Collider::Heightfield { heights, scale } = collider else {
            panic!("expected Heightfield");
        };
        // Grid is coarser…
        assert_eq!(heights.len(), 16);
        // …but the tile still covers 64m on each side.
        assert_eq!(scale, Vec3::new(64.0, 1.0, 64.0));
    }

    /// `resolve_collision_resolution` is the single source of truth
    /// for the auto/clamp logic. Verify each branch directly so a
    /// refactor of `decode_height_grid` cannot drift away from it.
    #[test]
    fn resolve_collision_resolution_covers_every_branch() {
        // Auto (zero) — half the source, floored at 1.
        assert_eq!(resolve_collision_resolution(0, 64), 32);
        assert_eq!(resolve_collision_resolution(0, 1), 1); // floor
        assert_eq!(resolve_collision_resolution(0, 2), 1);
        // Explicit, in-range — passes through.
        assert_eq!(resolve_collision_resolution(16, 64), 16);
        assert_eq!(resolve_collision_resolution(33, 64), 33);
        assert_eq!(resolve_collision_resolution(64, 64), 64);
        // Explicit, oversized — clamped down to source.
        assert_eq!(resolve_collision_resolution(1024, 64), 64);
        assert_eq!(resolve_collision_resolution(65, 64), 64);
        // Defensive: zero source resolution returns the non-degenerate
        // floor instead of producing an empty heightfield.
        assert_eq!(resolve_collision_resolution(0, 0), 1);
        assert_eq!(resolve_collision_resolution(8, 0), 1);
    }

    /// Strided sampling preserves the (0, 0) corner so adjacent tiles
    /// still meet at their shared edge. A ramp in X has its lowest
    /// value at column 0 — that vertex must survive the downsample.
    #[test]
    fn collision_resolution_downsample_keeps_origin_vertex() {
        let tile = ramp_tile_r16(64);
        let collider =
            create_terrain_collider(&tile, 256.0, (0.0, 100.0), HeightmapFormat::R16Unorm, 16);
        let Collider::Heightfield { heights, .. } = collider else {
            panic!("expected Heightfield");
        };
        // ramp_tile_r16 sets v[(x, _)] = x / (resolution - 1) * u16::MAX
        // so the (0, _) column is 0 -> height ~ 0.0.
        for row in &heights {
            assert!(row[0].abs() < 1e-3, "origin column should still be ~0");
        }
    }

    // -----------------------------------------------------------------
    // Physics material wiring (spec §7 `[physics]` block)
    // -----------------------------------------------------------------
    //
    // `create_terrain_physics_props` is the bridge between the
    // `TerrainData` asset and the [`ColliderProps`] + [`Layers`]
    // components the `physics_sync` system reads. The tests below
    // pin: (1) the default values match the spec defaults
    // (`friction = 1.0`, `restitution = 0.0`, groups = `0xFFFFFFFF`),
    // and (2) custom values on the asset propagate through to the
    // components untouched.

    fn terrain_data_fixture() -> TerrainData {
        TerrainData {
            grid_size: UVec2::new(4, 4),
            tile_world_size: 256.0,
            height_range: (-50.0, 500.0),
            heightmap_resolution: 513,
            splatmap_resolution: 513,
            layers: Vec::new(),
            heightmap_format: HeightmapFormat::R16Unorm,
            collision_resolution: 0,
            friction: 1.0,
            restitution: 0.0,
            collision_groups_membership: u32::MAX,
            collision_groups_filter: u32::MAX,
            tile_path_prefix: String::new(),
        }
    }

    #[test]
    fn friction_default_is_one() {
        let data = terrain_data_fixture();
        let (props, _) = create_terrain_physics_props(&data);
        assert!(
            (props.material.friction - 1.0).abs() < f32::EPSILON,
            "default friction should be 1.0, got {}",
            props.material.friction,
        );
    }

    #[test]
    fn friction_propagates_from_asset() {
        let mut data = terrain_data_fixture();
        data.friction = 0.3;
        let (props, _) = create_terrain_physics_props(&data);
        assert!(
            (props.material.friction - 0.3).abs() < f32::EPSILON,
            "expected friction 0.3, got {}",
            props.material.friction,
        );
    }

    #[test]
    fn restitution_default_is_zero() {
        let data = terrain_data_fixture();
        let (props, _) = create_terrain_physics_props(&data);
        assert!(
            props.material.restitution.abs() < f32::EPSILON,
            "default restitution should be 0.0, got {}",
            props.material.restitution,
        );
    }

    #[test]
    fn restitution_propagates_from_asset() {
        let mut data = terrain_data_fixture();
        data.restitution = 0.7;
        let (props, _) = create_terrain_physics_props(&data);
        assert!(
            (props.material.restitution - 0.7).abs() < f32::EPSILON,
            "expected restitution 0.7, got {}",
            props.material.restitution,
        );
    }

    #[test]
    fn collision_groups_default_is_all() {
        let data = terrain_data_fixture();
        let (_, layers) = create_terrain_physics_props(&data);
        assert_eq!(layers.bits, u32::MAX);
        // Filter is preserved on the asset for round-tripping even
        // though the runtime currently routes filtering through the
        // project-wide CollisionMatrix.
        assert_eq!(data.collision_groups_filter, u32::MAX);
    }

    #[test]
    fn collision_groups_membership_propagates() {
        let mut data = terrain_data_fixture();
        data.collision_groups_membership = 0b1010;
        let (_, layers) = create_terrain_physics_props(&data);
        assert_eq!(layers.bits, 0b1010);
    }

    /// The per-terrain `filter` value is stored on `TerrainData`
    /// (so the spec's `[physics] collision_groups_filter = ...` value
    /// round-trips) but is not wired through to a per-collider
    /// `InteractionGroups` override in this slice — the project-wide
    /// `CollisionMatrix` is the spec-mandated mechanism for the
    /// filter side. This test asserts the value is preserved on the
    /// asset, not on the components.
    #[test]
    fn collision_groups_filter_round_trips_on_asset() {
        let mut data = terrain_data_fixture();
        data.collision_groups_filter = 0b0101;
        let (_, layers) = create_terrain_physics_props(&data);
        // Membership component carries only the membership bitmask.
        assert_eq!(layers.bits, u32::MAX);
        // Filter is preserved on the data side for tooling /
        // round-trip purposes.
        assert_eq!(data.collision_groups_filter, 0b0101);
    }

    // ---------------------------------------------------------------
    // pending_collider_rebuild stale-latch clearing (Bug #1)
    // ---------------------------------------------------------------
    //
    // Regression for the latch retention bug: if an `Active` tile has
    // `pending_collider_rebuild == true` but `build_collider_for_tile`
    // returns `None` (e.g. the tile data handle was evicted between
    // the persistence and physics phases), the physics sync used to
    // silently skip the tile, leaving the latch set forever. The
    // persistence system would then re-encode and spawn a fresh
    // write thread every tick — a thread spawn storm against a tile
    // we cannot actually rebuild.
    //
    // The fix is `ColliderActionKind::ClearStaleRebuildLatch`: when
    // the rebuild inputs are unresolvable we still consume the latch.

    use acacia_core::AssetId;
    use acacia_ecs::hierarchy::Parent;
    use acacia_loader::Handle;

    use crate::components::StreamingConfig;

    fn register_terrain_components(world: &mut World) {
        world.register_component::<Terrain>("Terrain");
        world.register_component::<TerrainTile>("TerrainTile");
        world.register_component::<TerrainCollider>("TerrainCollider");
        world.register_component::<Collider>("Collider");
        world.register_component::<ColliderProps>("ColliderProps");
        world.register_component::<Layers>("Layers");
        world.register_component::<LocalTransform3D>("LocalTransform3D");
        world.register_component::<Parent>("Parent");
    }

    fn spawn_terrain_with_loaded_data(world: &mut World) -> Entity {
        let data = TerrainData {
            grid_size: UVec2::new(1, 1),
            tile_world_size: 64.0,
            height_range: (0.0, 10.0),
            heightmap_resolution: 4,
            heightmap_format: HeightmapFormat::R16Unorm,
            splatmap_resolution: 4,
            layers: Vec::new(),
            collision_resolution: 0,
            friction: 1.0,
            restitution: 0.0,
            collision_groups_membership: u32::MAX,
            collision_groups_filter: u32::MAX,
            tile_path_prefix: String::new(),
        };
        let handle = Handle::<TerrainData>::new(AssetId::new());
        handle.set_loading();
        handle.set_loaded(data);
        let entity = world.spawn();
        world.add_component(
            entity,
            Terrain {
                terrain_data: handle,
                grid_size: UVec2::new(1, 1),
                tile_world_size: 64.0,
                world_origin_xz: glam::Vec2::ZERO,
                streaming_config: StreamingConfig::default(),
                clipmap_levels: 6,
                clipmap_base_resolution: 64,
                collision_resolution: 0,
            },
        );
        entity
    }

    /// Bug #1 regression: a tile whose `tile_data` handle no longer
    /// resolves (e.g. evicted to `Missing` between the persistence
    /// and physics phases) clears the `pending_collider_rebuild`
    /// latch on the *first* sync tick. Without this guarantee the
    /// persistence side would re-encode and spawn a write thread
    /// every tick forever.
    #[test]
    fn stale_rebuild_latch_is_cleared_when_tile_data_unresolvable() {
        let mut world = World::new();
        register_terrain_components(&mut world);
        let parent = spawn_terrain_with_loaded_data(&mut world);
        let tile_entity = world.spawn();

        // Build a handle that resolves to `None` (mirrors the
        // eviction race: the tile data was loaded, then dropped
        // between systems). `set_missing` clears the inner data.
        let handle = Handle::<TerrainTileData>::new(AssetId::new());
        handle.set_loading();
        handle.set_loaded(build_tile(4, HeightmapFormat::R16Unorm));
        handle.set_missing();
        assert!(
            handle.get().is_none(),
            "fixture invariant: handle.get() must be None",
        );

        // The tile carries the marker (a prior tick installed the
        // collider) AND the latch (the upload system flushed a
        // dirty region this stroke).
        world.add_component(
            tile_entity,
            TerrainTile {
                coord: UVec2::ZERO,
                state: TileState::Active,
                tile_data: Some(handle),
                dirty_region: None,
                pending_collider_rebuild: true,
                target_mip: 0,
                scripted: false,
            },
        );
        world.add_component(tile_entity, Parent(parent));
        world.add_component(tile_entity, TerrainCollider);

        // One sync tick is enough — the stale latch must be cleared.
        sync_terrain_colliders_system(&mut world);

        let tile = world.get_component::<TerrainTile>(tile_entity).unwrap();
        assert!(
            !tile.pending_collider_rebuild,
            "stale pending_collider_rebuild latch should be cleared even when \
             build_collider_for_tile returns None — otherwise the persistence \
             side spawns a write thread every tick forever",
        );
    }

    /// A second redundant sync tick is a no-op once the latch has
    /// been cleared by the prior tick — guards against a regression
    /// where a stray latch reappears.
    #[test]
    fn cleared_stale_latch_stays_cleared_across_subsequent_ticks() {
        let mut world = World::new();
        register_terrain_components(&mut world);
        let parent = spawn_terrain_with_loaded_data(&mut world);
        let tile_entity = world.spawn();

        let handle = Handle::<TerrainTileData>::new(AssetId::new());
        handle.set_loading();
        handle.set_loaded(build_tile(4, HeightmapFormat::R16Unorm));
        handle.set_missing();

        world.add_component(
            tile_entity,
            TerrainTile {
                coord: UVec2::ZERO,
                state: TileState::Active,
                tile_data: Some(handle),
                dirty_region: None,
                pending_collider_rebuild: true,
                target_mip: 0,
                scripted: false,
            },
        );
        world.add_component(tile_entity, Parent(parent));
        world.add_component(tile_entity, TerrainCollider);

        sync_terrain_colliders_system(&mut world);
        sync_terrain_colliders_system(&mut world);
        sync_terrain_colliders_system(&mut world);

        let tile = world.get_component::<TerrainTile>(tile_entity).unwrap();
        assert!(!tile.pending_collider_rebuild);
    }
}
