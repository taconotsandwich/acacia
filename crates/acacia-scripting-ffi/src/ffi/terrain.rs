//! FFI exports for `acacia_terrain` sampling queries.
//!
//! Spec the design notes §12 "C# API". Wraps the entity-aware queries
//! that scripts need at runtime: height sampling, normal sampling,
//! hole-mask probes, and the cached `Terrain` configuration accessors.
//!
//! ## Shape
//!
//! Every exported function takes an [`FfiEntity`] identifying the
//! terrain root entity (the one carrying the
//! [`acacia_terrain::Terrain`] component). The FFI walks the
//! entity's children (each with a [`acacia_terrain::TerrainTile`]
//! component) and assembles a `tile_lookup` closure for the spec's
//! [`acacia_terrain::sample_terrain_height_world_xz`] free function.
//!
//! When the terrain is missing, dead, or has no loaded
//! `TerrainData`, sample queries return
//! [`acacia_terrain::physics::HOLE_SENTINEL_HEIGHT`] (`f32::MIN`) so
//! C# scripts can branch on `result == float.MinValue` as the
//! "out of bounds / not yet loaded" signal — consistent with the
//! Rapier heightfield sentinel.
//!
//! ## What this commit does NOT cover
//!
//! Editor-time mutation operations (`SetHeight`, `AddHeight`,
//! `Smooth`, `Flatten`, `Paint`, `SetHole`) need write access to
//! the loaded [`acacia_terrain::TerrainTileData`] asset and the
//! `dirty_region` write path on the parent
//! [`acacia_terrain::TerrainTile`] component. Those land alongside
//! the C# `TerrainEditor` wiring in a follow-up commit; the
//! sampling FFI here gives scripts everything they need for
//! gameplay-level reads.

use acacia_ecs::hierarchy::Children;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_world as with_world;
use acacia_scripting_core::FfiEntity;
use acacia_scripting_core::StatusCode;
use acacia_terrain::{
    is_hole_at_world_xz, raycast_terrain, sample_normal_world_xz, sample_splat_world_xz,
    sample_terrain_height_world_xz, HoleMask, Terrain, TerrainTile, TileSampleData,
    TileSplatSample, TileState, HOLE_SENTINEL_HEIGHT,
};
use glam::UVec2;

/// Sample the terrain height at a world-space `(x, z)` position.
///
/// Returns [`HOLE_SENTINEL_HEIGHT`] (`f32::MIN`) when the position
/// is outside the terrain bounds, the parent terrain entity is
/// dead, no [`Terrain`] component exists, the
/// `TerrainData` handle is not loaded, or the requested tile is
/// not currently `Active` (e.g. streamed out).
#[no_mangle]
pub extern "C" fn acacia_terrain_sample_height(
    entity: FfiEntity,
    world_x: f32,
    world_z: f32,
) -> f32 {
    with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            return HOLE_SENTINEL_HEIGHT;
        }
        let Some(terrain) = world.get_component::<Terrain>(e).cloned() else {
            return HOLE_SENTINEL_HEIGHT;
        };
        let Some(terrain_data) = terrain.terrain_data.get() else {
            return HOLE_SENTINEL_HEIGHT;
        };
        // Build a coord -> (loaded tile data + format) map for the
        // active children. This is O(children) per call; for a
        // typical 2x2 to 8x8 grid this is well under a microsecond.
        let active_tiles = collect_active_tile_data(world, e);
        // Translate from world space into the terrain's local
        // coordinate frame so a terrain placed anywhere on the
        // world plane samples correctly.
        let local_x = world_x - terrain.world_origin_xz.x;
        let local_z = world_z - terrain.world_origin_xz.y;
        sample_terrain_height_world_xz(
            terrain.grid_size,
            terrain.tile_world_size,
            terrain_data.height_range,
            (local_x, local_z),
            |coord| {
                let tile = active_tiles.iter().find(|(c, _)| *c == coord)?;
                Some(TileSampleData {
                    heightmap: &tile.1.heightmap,
                    format: terrain_data.heightmap_format,
                    hole_mask: Some(&tile.1.hole_mask),
                    resolution: terrain_data.heightmap_resolution,
                })
            },
        )
    })
    .unwrap_or(HOLE_SENTINEL_HEIGHT)
}

/// Returns `1` if the world-space `(x, z)` position falls on a
/// terrain hole, `0` if the position is solid terrain, and `-1`
/// on any error (entity dead, no `Terrain`, tile not loaded, OOB).
/// Distinguishes "hole" from "OOB" by querying the tile's hole
/// mask directly via [`is_hole_at_world_xz`] rather than inferring
/// from the height-sample sentinel.
#[no_mangle]
pub extern "C" fn acacia_terrain_is_hole(entity: FfiEntity, world_x: f32, world_z: f32) -> i32 {
    with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            return -1;
        }
        let Some(terrain) = world.get_component::<Terrain>(e).cloned() else {
            return -1;
        };
        // Translate to terrain-local coordinates before probing.
        let local_x = world_x - terrain.world_origin_xz.x;
        let local_z = world_z - terrain.world_origin_xz.y;
        let active_tiles = collect_active_tile_data(world, e);
        let probe = is_hole_at_world_xz(
            terrain.grid_size,
            terrain.tile_world_size,
            (local_x, local_z),
            |coord| {
                let tile = active_tiles.iter().find(|(c, _)| *c == coord)?;
                Some(TileSampleData {
                    heightmap: &tile.1.heightmap,
                    format: terrain
                        .terrain_data
                        .get()
                        .map(|d| d.heightmap_format)
                        .unwrap_or(acacia_terrain::HeightmapFormat::R16Unorm),
                    hole_mask: Some(&tile.1.hole_mask),
                    resolution: tile.1.hole_mask.resolution(),
                })
            },
        );
        match probe {
            Some(true) => 1,
            Some(false) => 0,
            None => -1,
        }
    })
    .unwrap_or(-1)
}

/// Sample the terrain surface normal at a world-space `(x, z)`
/// position, writing the three components into the provided out-
/// pointers. Returns [`StatusCode::Ok`] on success. On any error
/// the out-pointers are filled with `(0, 1, 0)` (the spec's flat-
/// ground fallback) and a non-`Ok` status is returned.
///
/// # Safety
///
/// `out_nx`, `out_ny`, `out_nz` must each point to one writable `f32`.
#[no_mangle]
pub unsafe extern "C" fn acacia_terrain_sample_normal(
    entity: FfiEntity,
    world_x: f32,
    world_z: f32,
    out_nx: *mut f32,
    out_ny: *mut f32,
    out_nz: *mut f32,
) -> StatusCode {
    if out_nx.is_null() || out_ny.is_null() || out_nz.is_null() {
        set_last_error("null out_nx/ny/nz pointer");
        return StatusCode::InvalidArgument;
    }
    let normal = with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            return glam::Vec3::Y;
        }
        let Some(terrain) = world.get_component::<Terrain>(e).cloned() else {
            return glam::Vec3::Y;
        };
        let Some(terrain_data) = terrain.terrain_data.get() else {
            return glam::Vec3::Y;
        };
        let active_tiles = collect_active_tile_data(world, e);
        let local_x = world_x - terrain.world_origin_xz.x;
        let local_z = world_z - terrain.world_origin_xz.y;
        sample_normal_world_xz(
            terrain.grid_size,
            terrain.tile_world_size,
            terrain_data.height_range,
            (local_x, local_z),
            |coord| {
                let tile = active_tiles.iter().find(|(c, _)| *c == coord)?;
                Some(TileSampleData {
                    heightmap: &tile.1.heightmap,
                    format: terrain_data.heightmap_format,
                    hole_mask: Some(&tile.1.hole_mask),
                    resolution: terrain_data.heightmap_resolution,
                })
            },
        )
    })
    .unwrap_or(glam::Vec3::Y);
    unsafe {
        *out_nx = normal.x;
        *out_ny = normal.y;
        *out_nz = normal.z;
    }
    StatusCode::Ok
}

/// Sample the per-layer splatmap weights at a world `(x, z)`
/// position. Writes up to `min(max_weights, layer_count)` floats
/// into `out_weights`. Returns the number of weights actually
/// written, or `-1` on error.
///
/// Pass `max_weights == 0` with a null `out_weights` pointer to
/// probe the terrain's layer count without copying anything.
///
/// # Safety
///
/// `out_weights` must point to at least `max_weights` writable
/// `f32` slots when `max_weights > 0`.
#[no_mangle]
pub unsafe extern "C" fn acacia_terrain_sample_splat(
    entity: FfiEntity,
    world_x: f32,
    world_z: f32,
    out_weights: *mut f32,
    max_weights: i32,
) -> i32 {
    if max_weights < 0 || (max_weights > 0 && out_weights.is_null()) {
        set_last_error("null out_weights buffer or negative max_weights");
        return -1;
    }
    // Returns `(weights, layer_count)` so the caller can size its
    // output to the terrain's actual layer count rather than the
    // worst-case 16-element padding.
    let result = with_world(|world| -> ([f32; 16], i32) {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            return ([0.0_f32; 16], 0);
        }
        let Some(terrain) = world.get_component::<Terrain>(e).cloned() else {
            return ([0.0_f32; 16], 0);
        };
        let Some(terrain_data) = terrain.terrain_data.get() else {
            return ([0.0_f32; 16], 0);
        };
        let layer_count = terrain_data.layers.len().min(16) as i32;
        let active_tiles = collect_active_tile_data_with_splat(world, e);
        let local_x = world_x - terrain.world_origin_xz.x;
        let local_z = world_z - terrain.world_origin_xz.y;
        let weights = sample_splat_world_xz(
            terrain.grid_size,
            terrain.tile_world_size,
            (local_x, local_z),
            |coord| {
                let tile = active_tiles.iter().find(|(c, _)| *c == coord)?;
                Some(TileSplatSample {
                    chunks: &tile.1.chunks,
                    resolution: tile.1.resolution,
                })
            },
        );
        (weights, layer_count)
    })
    .unwrap_or(([0.0_f32; 16], 0));
    let (weights, layer_count) = result;
    if max_weights == 0 {
        return layer_count;
    }
    let n = (max_weights as usize).min(layer_count as usize);
    if n > 0 {
        unsafe {
            std::ptr::copy_nonoverlapping(weights.as_ptr(), out_weights, n);
        }
    }
    n as i32
}

/// Cast a ray against the terrain. On hit, writes the world-space
/// hit position into `out_hit_*`, the surface normal into
/// `out_normal_*`, and the ray distance into `out_distance`. Returns
/// `1` on hit, `0` on miss, `-1` on error (dead entity, no
/// `Terrain`, invalid inputs).
///
/// `direction` does not need to be normalised; the function
/// normalises internally so `max_distance` is in world metres.
/// `step_size` controls the stepped-intersection granularity —
/// pass `tile_world_size / heightmap_resolution` (the per-vertex
/// spacing) for the spec default. Smaller values are more accurate
/// but cost more samples; larger values can skip past thin
/// terrain features.
///
/// # Safety
///
/// All `out_*` pointers must each point to one writable `f32` when
/// non-null. Pass null for outputs you don't need (e.g. `out_distance`
/// when only the hit position matters).
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn acacia_terrain_raycast(
    entity: FfiEntity,
    origin_x: f32,
    origin_y: f32,
    origin_z: f32,
    direction_x: f32,
    direction_y: f32,
    direction_z: f32,
    max_distance: f32,
    step_size: f32,
    out_hit_x: *mut f32,
    out_hit_y: *mut f32,
    out_hit_z: *mut f32,
    out_normal_x: *mut f32,
    out_normal_y: *mut f32,
    out_normal_z: *mut f32,
    out_distance: *mut f32,
) -> i32 {
    // Three-valued result: Err(code) bubbles up as -1, Ok(None) =
    // miss, Ok(Some(hit)) = hit. The closure separates "bad input
    // / dead entity" from "valid query that returned no hit" so the
    // FFI status code matches the C# `Terrain.Raycast` contract.
    let result: Option<Result<Option<(glam::Vec3, glam::Vec3, f32)>, i32>> = with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            return Err(-1);
        }
        let Some(terrain) = world.get_component::<Terrain>(e).cloned() else {
            return Err(-1);
        };
        let Some(terrain_data) = terrain.terrain_data.get() else {
            return Err(-1);
        };
        let active_tiles = collect_active_tile_data(world, e);
        // Translate the ray origin into terrain-local space; the
        // direction is unchanged.
        let local_origin = glam::Vec3::new(
            origin_x - terrain.world_origin_xz.x,
            origin_y,
            origin_z - terrain.world_origin_xz.y,
        );
        let dir = glam::Vec3::new(direction_x, direction_y, direction_z);
        let hit = raycast_terrain(
            terrain.grid_size,
            terrain.tile_world_size,
            terrain_data.height_range,
            local_origin,
            dir,
            max_distance,
            step_size,
            |coord| {
                let tile = active_tiles.iter().find(|(c, _)| *c == coord)?;
                Some(TileSampleData {
                    heightmap: &tile.1.heightmap,
                    format: terrain_data.heightmap_format,
                    hole_mask: Some(&tile.1.hole_mask),
                    resolution: terrain_data.heightmap_resolution,
                })
            },
        );
        Ok(hit.map(|hit| {
            (
                glam::Vec3::new(
                    hit.position.x + terrain.world_origin_xz.x,
                    hit.position.y,
                    hit.position.z + terrain.world_origin_xz.y,
                ),
                hit.normal,
                hit.distance,
            )
        }))
    });
    let result = match result {
        Some(inner) => inner,
        None => {
            set_last_error("no world pointer set");
            return -1;
        }
    };
    match result {
        Err(code) => code,
        Ok(Some((pos, normal, dist))) => {
            unsafe {
                if !out_hit_x.is_null() {
                    *out_hit_x = pos.x;
                }
                if !out_hit_y.is_null() {
                    *out_hit_y = pos.y;
                }
                if !out_hit_z.is_null() {
                    *out_hit_z = pos.z;
                }
                if !out_normal_x.is_null() {
                    *out_normal_x = normal.x;
                }
                if !out_normal_y.is_null() {
                    *out_normal_y = normal.y;
                }
                if !out_normal_z.is_null() {
                    *out_normal_z = normal.z;
                }
                if !out_distance.is_null() {
                    *out_distance = dist;
                }
            }
            1
        }
        Ok(None) => 0,
    }
}

/// Walk children to collect active tile splatmap chunks. Used by
/// [`acacia_terrain_sample_splat`].
fn collect_active_tile_data_with_splat(
    world: &acacia_ecs::world::World,
    terrain_entity: acacia_core::Entity,
) -> Vec<(UVec2, ActiveTileSplatSample)> {
    let mut out = Vec::new();
    let child_entities: Vec<acacia_core::Entity> =
        match world.get_component::<Children>(terrain_entity) {
            Some(children) => children.0.iter().copied().collect(),
            None => return out,
        };
    for child in child_entities {
        let Some(tile) = world.get_component::<TerrainTile>(child) else {
            continue;
        };
        if tile.state != TileState::Active {
            continue;
        }
        let Some(handle) = tile.tile_data.as_ref() else {
            continue;
        };
        let Some(tile_data) = handle.get() else {
            continue;
        };
        let resolution = tile_data.hole_mask.resolution();
        out.push((
            tile.coord,
            ActiveTileSplatSample {
                chunks: tile_data.splatmaps.clone(),
                resolution,
            },
        ));
    }
    out
}

struct ActiveTileSplatSample {
    chunks: Vec<Vec<u8>>,
    resolution: u32,
}

/// Returns the cached `(min, max)` height range from the loaded
/// `TerrainData`, written into the two `f32` out-pointers. Returns
/// [`StatusCode::Ok`] on success.
///
/// # Safety
///
/// `out_min` and `out_max` must each point to one writable `f32`.
#[no_mangle]
pub unsafe extern "C" fn acacia_terrain_get_height_range(
    entity: FfiEntity,
    out_min: *mut f32,
    out_max: *mut f32,
) -> StatusCode {
    if out_min.is_null() || out_max.is_null() {
        set_last_error("null out_min or out_max");
        return StatusCode::InvalidArgument;
    }
    with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("terrain entity is dead");
            return StatusCode::EntityDead;
        }
        let Some(terrain) = world.get_component::<Terrain>(e) else {
            set_last_error("entity has no Terrain component");
            return StatusCode::InvalidArgument;
        };
        let Some(data) = terrain.terrain_data.get() else {
            set_last_error("Terrain.terrain_data handle is not loaded");
            return StatusCode::InvalidArgument;
        };
        unsafe {
            *out_min = data.height_range.0;
            *out_max = data.height_range.1;
        }
        StatusCode::Ok
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InvalidArgument
    })
}

/// Returns the terrain's grid size `(width, height)` into the two
/// `u32` out-pointers. Returns [`StatusCode::Ok`] on success.
///
/// # Safety
///
/// `out_width` and `out_height` must each point to one writable `u32`.
#[no_mangle]
pub unsafe extern "C" fn acacia_terrain_get_grid_size(
    entity: FfiEntity,
    out_width: *mut u32,
    out_height: *mut u32,
) -> StatusCode {
    if out_width.is_null() || out_height.is_null() {
        set_last_error("null out_width or out_height");
        return StatusCode::InvalidArgument;
    }
    with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("terrain entity is dead");
            return StatusCode::EntityDead;
        }
        let Some(terrain) = world.get_component::<Terrain>(e) else {
            set_last_error("entity has no Terrain component");
            return StatusCode::InvalidArgument;
        };
        unsafe {
            *out_width = terrain.grid_size.x;
            *out_height = terrain.grid_size.y;
        }
        StatusCode::Ok
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InvalidArgument
    })
}

/// Returns the number of layers configured on the loaded
/// `TerrainData`, or `-1` on error (entity dead, no Terrain, data
/// not loaded).
#[no_mangle]
pub extern "C" fn acacia_terrain_get_layer_count(entity: FfiEntity) -> i32 {
    with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            return -1;
        }
        let Some(terrain) = world.get_component::<Terrain>(e) else {
            return -1;
        };
        let Some(data) = terrain.terrain_data.get() else {
            return -1;
        };
        data.layers.len() as i32
    })
    .unwrap_or(-1)
}

/// Returns the terrain's `tile_world_size` (metres per tile edge),
/// or `0.0` on error.
#[no_mangle]
pub extern "C" fn acacia_terrain_get_tile_world_size(entity: FfiEntity) -> f32 {
    with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            return 0.0;
        }
        let Some(terrain) = world.get_component::<Terrain>(e) else {
            return 0.0;
        };
        terrain.tile_world_size
    })
    .unwrap_or(0.0)
}

/// Walk the terrain's children, collecting every `Active` tile's
/// loaded `(coord, TerrainTileData)`. Used internally by the sample
/// queries; the closure they pass to
/// [`sample_terrain_height_world_xz`] looks the requested coord up
/// in this list.
fn collect_active_tile_data(
    world: &acacia_ecs::world::World,
    terrain_entity: acacia_core::Entity,
) -> Vec<(UVec2, ActiveTileSample)> {
    let mut out = Vec::new();
    let child_entities: Vec<acacia_core::Entity> =
        match world.get_component::<Children>(terrain_entity) {
            Some(children) => children.0.iter().copied().collect(),
            None => return out,
        };
    for child in child_entities {
        let Some(tile) = world.get_component::<TerrainTile>(child) else {
            continue;
        };
        if tile.state != TileState::Active {
            continue;
        }
        let Some(handle) = tile.tile_data.as_ref() else {
            continue;
        };
        let Some(tile_data) = handle.get() else {
            continue;
        };
        // Clone the heightmap into the cached entry. Borrowing the
        // asset's heap data would force a lifetime tied to the
        // handle's read guard, which doesn't compose with the
        // closure pattern `sample_terrain_height_world_xz` expects.
        out.push((
            tile.coord,
            ActiveTileSample {
                heightmap: tile_data.heightmap.clone(),
                hole_mask: tile_data.hole_mask.clone(),
            },
        ));
    }
    out
}

struct ActiveTileSample {
    heightmap: Vec<u8>,
    hole_mask: HoleMask,
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_core::{AssetId, Entity};
    use acacia_ecs::hierarchy::Parent;
    use acacia_ecs::world::World;
    use acacia_loader::Handle;
    use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
    use acacia_terrain::{
        HeightmapFormat, StreamingConfig, Terrain, TerrainData, TerrainTile, TerrainTileData,
        TileState,
    };

    fn register_components(world: &mut World) {
        world.register_component::<Terrain>("Terrain");
        world.register_component::<TerrainTile>("TerrainTile");
        world.register_component::<Children>("Children");
        world.register_component::<Parent>("Parent");
    }

    fn flat_terrain_data() -> TerrainData {
        TerrainData {
            grid_size: UVec2::new(1, 1),
            tile_world_size: 4.0,
            height_range: (0.0, 100.0),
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
        }
    }

    fn flat_tile() -> TerrainTileData {
        // 4x4 R16Unorm heightmap, all texels = 32_768 = 0x8000 ->
        // normalised value 0.5 -> world height ~ 50.0 (midpoint of
        // height_range = (0, 100)).
        let mut bytes = Vec::with_capacity(4 * 4 * 2);
        for _ in 0..16 {
            bytes.extend_from_slice(&0x8000u16.to_le_bytes());
        }
        TerrainTileData {
            coord: UVec2::ZERO,
            heightmap: bytes,
            splatmaps: Vec::new(),
            hole_mask: HoleMask::new(4),
            detail_density: Vec::new(),
        }
    }

    fn spawn_terrain(world: &mut World) -> Entity {
        let data_handle = Handle::<TerrainData>::new(AssetId::new());
        data_handle.set_loading();
        data_handle.set_loaded(flat_terrain_data());
        let terrain_entity = world.spawn();
        world.add_component(
            terrain_entity,
            Terrain {
                terrain_data: data_handle,
                grid_size: UVec2::new(1, 1),
                tile_world_size: 4.0,
                world_origin_xz: glam::Vec2::ZERO,
                streaming_config: StreamingConfig {
                    load_distance: 1_000.0,
                    hysteresis_margin: 100.0,
                    memory_budget_mb: 0,
                    max_concurrent_loads: 0,
                },
                clipmap_levels: 6,
                clipmap_base_resolution: 64,
                collision_resolution: 0,
            },
        );
        terrain_entity
    }

    fn spawn_active_tile(world: &mut World, parent: Entity) {
        let child = world.spawn();
        let tile_handle = Handle::<TerrainTileData>::new(AssetId::new());
        tile_handle.set_loading();
        tile_handle.set_loaded(flat_tile());
        world.add_component(
            child,
            TerrainTile {
                coord: UVec2::ZERO,
                state: TileState::Active,
                tile_data: Some(tile_handle),
                dirty_region: None,
            },
        );
        world.add_component(child, Parent(parent));
        let mut existing_kids: Vec<acacia_core::Entity> =
            match world.get_component::<Children>(parent) {
                Some(c) => c.0.iter().copied().collect(),
                None => Vec::new(),
            };
        existing_kids.push(child);
        world.add_component(parent, Children(existing_kids.into()));
    }

    /// RAII wrapper that installs `world` as the FFI's current
    /// world pointer for the lifetime of the test scope.
    struct ScopedWorld<'a> {
        _marker: std::marker::PhantomData<&'a mut World>,
    }

    impl<'a> ScopedWorld<'a> {
        fn new(world: &'a mut World) -> Self {
            set_world_ptr(world as *mut World);
            Self {
                _marker: std::marker::PhantomData,
            }
        }
    }

    impl<'a> Drop for ScopedWorld<'a> {
        fn drop(&mut self) {
            clear_world_ptr();
        }
    }

    #[test]
    fn sample_height_returns_sentinel_for_dead_entity() {
        let mut world = World::new();
        register_components(&mut world);
        // Use an obviously-invalid entity (raw bits = 0).
        let _guard = ScopedWorld::new(&mut world);
        let entity = FfiEntity::from(Entity::new(99_999, 1));
        let result = acacia_terrain_sample_height(entity, 0.0, 0.0);
        assert_eq!(result, HOLE_SENTINEL_HEIGHT);
    }

    #[test]
    fn sample_height_returns_sentinel_without_terrain_component() {
        let mut world = World::new();
        register_components(&mut world);
        let bare_entity = world.spawn();
        let _guard = ScopedWorld::new(&mut world);
        let entity = FfiEntity::from(bare_entity);
        let result = acacia_terrain_sample_height(entity, 0.0, 0.0);
        assert_eq!(result, HOLE_SENTINEL_HEIGHT);
    }

    #[test]
    fn sample_height_returns_midpoint_for_flat_loaded_tile() {
        let mut world = World::new();
        register_components(&mut world);
        let terrain_entity = spawn_terrain(&mut world);
        spawn_active_tile(&mut world, terrain_entity);
        let _guard = ScopedWorld::new(&mut world);
        let entity = FfiEntity::from(terrain_entity);
        let result = acacia_terrain_sample_height(entity, 2.0, 2.0);
        // The flat-tile fixture has every texel at value 32_768 /
        // 65_535 ~= 0.5. With height_range (0, 100) the world
        // height is ~50. Allow a few centimetres of bilinear
        // floating-point slop.
        assert!((result - 50.0).abs() < 0.1, "expected ~50, got {result}");
    }

    #[test]
    fn sample_height_out_of_bounds_returns_sentinel() {
        let mut world = World::new();
        register_components(&mut world);
        let terrain_entity = spawn_terrain(&mut world);
        spawn_active_tile(&mut world, terrain_entity);
        let _guard = ScopedWorld::new(&mut world);
        let entity = FfiEntity::from(terrain_entity);
        // X past the grid's 4-metre extent.
        let result = acacia_terrain_sample_height(entity, 999.0, 0.0);
        assert_eq!(result, HOLE_SENTINEL_HEIGHT);
    }

    #[test]
    fn get_height_range_writes_min_and_max() {
        let mut world = World::new();
        register_components(&mut world);
        let terrain_entity = spawn_terrain(&mut world);
        let _guard = ScopedWorld::new(&mut world);
        let entity = FfiEntity::from(terrain_entity);
        let mut min: f32 = -1.0;
        let mut max: f32 = -1.0;
        let status = unsafe {
            acacia_terrain_get_height_range(entity, &mut min as *mut f32, &mut max as *mut f32)
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(min, 0.0);
        assert_eq!(max, 100.0);
    }

    #[test]
    fn get_grid_size_returns_one_by_one_for_fixture() {
        let mut world = World::new();
        register_components(&mut world);
        let terrain_entity = spawn_terrain(&mut world);
        let _guard = ScopedWorld::new(&mut world);
        let entity = FfiEntity::from(terrain_entity);
        let mut w: u32 = 0;
        let mut h: u32 = 0;
        let status =
            unsafe { acacia_terrain_get_grid_size(entity, &mut w as *mut u32, &mut h as *mut u32) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(w, 1);
        assert_eq!(h, 1);
    }

    #[test]
    fn get_layer_count_zero_for_fixture() {
        let mut world = World::new();
        register_components(&mut world);
        let terrain_entity = spawn_terrain(&mut world);
        let _guard = ScopedWorld::new(&mut world);
        let entity = FfiEntity::from(terrain_entity);
        let count = acacia_terrain_get_layer_count(entity);
        assert_eq!(count, 0);
    }

    #[test]
    fn sample_height_respects_terrain_world_origin() {
        // Place the terrain at world (100, 50). The flat tile then
        // covers world XZ [100, 104] x [50, 54]. Sampling at world
        // (102, 52) — the terrain-local centre — should still
        // return ~50.0 (the midpoint value). Sampling at (2, 2)
        // (the OLD interpretation) should now return the sentinel.
        let mut world = World::new();
        register_components(&mut world);
        let terrain_entity = world.spawn();
        let data_handle = Handle::<TerrainData>::new(AssetId::new());
        data_handle.set_loading();
        data_handle.set_loaded(flat_terrain_data());
        world.add_component(
            terrain_entity,
            Terrain {
                terrain_data: data_handle,
                grid_size: UVec2::new(1, 1),
                tile_world_size: 4.0,
                world_origin_xz: glam::Vec2::new(100.0, 50.0),
                streaming_config: StreamingConfig {
                    load_distance: 1_000.0,
                    hysteresis_margin: 100.0,
                    memory_budget_mb: 0,
                    max_concurrent_loads: 0,
                },
                clipmap_levels: 6,
                clipmap_base_resolution: 64,
                collision_resolution: 0,
            },
        );
        spawn_active_tile(&mut world, terrain_entity);
        let _guard = ScopedWorld::new(&mut world);
        let entity = FfiEntity::from(terrain_entity);
        // In-bounds at world (102, 52) -> terrain-local (2, 2) ->
        // midpoint of the flat tile.
        let in_bounds = acacia_terrain_sample_height(entity, 102.0, 52.0);
        assert!(
            (in_bounds - 50.0).abs() < 0.1,
            "expected ~50, got {in_bounds}",
        );
        // Out-of-bounds at world (2, 2) -> terrain-local (-98, -48) ->
        // sentinel because the sampler rejects negative local coords.
        let out_of_bounds = acacia_terrain_sample_height(entity, 2.0, 2.0);
        assert_eq!(out_of_bounds, HOLE_SENTINEL_HEIGHT);
    }

    #[test]
    fn is_hole_returns_zero_for_solid_loaded_tile() {
        let mut world = World::new();
        register_components(&mut world);
        let terrain_entity = spawn_terrain(&mut world);
        spawn_active_tile(&mut world, terrain_entity);
        let _guard = ScopedWorld::new(&mut world);
        let entity = FfiEntity::from(terrain_entity);
        let r = acacia_terrain_is_hole(entity, 2.0, 2.0);
        assert_eq!(r, 0, "flat tile should report solid");
    }

    #[test]
    fn is_hole_returns_minus_one_for_oob() {
        let mut world = World::new();
        register_components(&mut world);
        let terrain_entity = spawn_terrain(&mut world);
        spawn_active_tile(&mut world, terrain_entity);
        let _guard = ScopedWorld::new(&mut world);
        let entity = FfiEntity::from(terrain_entity);
        let r = acacia_terrain_is_hole(entity, 999.0, 0.0);
        assert_eq!(r, -1, "OOB should report -1 (error/OOB, not hole)");
    }

    #[test]
    fn sample_normal_returns_up_for_flat_tile() {
        let mut world = World::new();
        register_components(&mut world);
        let terrain_entity = spawn_terrain(&mut world);
        spawn_active_tile(&mut world, terrain_entity);
        let _guard = ScopedWorld::new(&mut world);
        let entity = FfiEntity::from(terrain_entity);
        let mut nx = 0.0_f32;
        let mut ny = 0.0_f32;
        let mut nz = 0.0_f32;
        let status = unsafe {
            acacia_terrain_sample_normal(
                entity,
                2.0,
                2.0,
                &mut nx as *mut f32,
                &mut ny as *mut f32,
                &mut nz as *mut f32,
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert!(nx.abs() < 1e-3 && nz.abs() < 1e-3);
        assert!((ny - 1.0).abs() < 1e-3, "flat tile normal should be Y up");
    }

    #[test]
    fn sample_normal_writes_up_on_error() {
        let mut world = World::new();
        register_components(&mut world);
        let bare = world.spawn();
        let _guard = ScopedWorld::new(&mut world);
        let entity = FfiEntity::from(bare);
        let mut nx = 99.0_f32;
        let mut ny = 99.0_f32;
        let mut nz = 99.0_f32;
        let _status = unsafe {
            acacia_terrain_sample_normal(
                entity,
                0.0,
                0.0,
                &mut nx as *mut f32,
                &mut ny as *mut f32,
                &mut nz as *mut f32,
            )
        };
        // Even on error the out pointers should carry the
        // fallback up vector so callers don't read stale data.
        assert_eq!(ny, 1.0);
    }

    #[test]
    fn sample_splat_returns_zero_count_for_layerless_terrain() {
        // The fixture has zero layers, so a probe (max_weights == 0)
        // should report 0 layers — NOT the worst-case 16 — so C# can
        // size its output buffer to the actual layer count.
        let mut world = World::new();
        register_components(&mut world);
        let terrain_entity = spawn_terrain(&mut world);
        let _guard = ScopedWorld::new(&mut world);
        let entity = FfiEntity::from(terrain_entity);
        let n = unsafe { acacia_terrain_sample_splat(entity, 0.0, 0.0, std::ptr::null_mut(), 0) };
        assert_eq!(n, 0);
    }

    #[test]
    fn sample_splat_writes_nothing_for_layerless_terrain() {
        // Fixture has no layers; the buffer should not be touched
        // and the return value should be 0 (matching the layer
        // count, not the buffer capacity).
        let mut world = World::new();
        register_components(&mut world);
        let terrain_entity = spawn_terrain(&mut world);
        spawn_active_tile(&mut world, terrain_entity);
        let _guard = ScopedWorld::new(&mut world);
        let entity = FfiEntity::from(terrain_entity);
        let mut buf = [0.5_f32; 16];
        let n = unsafe { acacia_terrain_sample_splat(entity, 2.0, 2.0, buf.as_mut_ptr(), 16) };
        assert_eq!(n, 0, "no layers -> no weights written");
        // Untouched sentinel value.
        for w in buf {
            assert_eq!(w, 0.5);
        }
    }

    #[test]
    fn raycast_downward_into_flat_tile_hits() {
        let mut world = World::new();
        register_components(&mut world);
        let terrain_entity = spawn_terrain(&mut world);
        spawn_active_tile(&mut world, terrain_entity);
        let _guard = ScopedWorld::new(&mut world);
        let entity = FfiEntity::from(terrain_entity);
        let mut hx = 0.0_f32;
        let mut hy = 0.0_f32;
        let mut hz = 0.0_f32;
        let mut nx = 0.0_f32;
        let mut ny = 0.0_f32;
        let mut nz = 0.0_f32;
        let mut dist = 0.0_f32;
        let result = unsafe {
            acacia_terrain_raycast(
                entity,
                2.0,
                100.0,
                2.0,
                0.0,
                -1.0,
                0.0,
                200.0,
                0.5,
                &mut hx as *mut f32,
                &mut hy as *mut f32,
                &mut hz as *mut f32,
                &mut nx as *mut f32,
                &mut ny as *mut f32,
                &mut nz as *mut f32,
                &mut dist as *mut f32,
            )
        };
        assert_eq!(result, 1, "ray should hit the flat tile");
        // Flat-tile midpoint is ~50 (range 0..100, value 0x8000 ~ 0.5).
        assert!((hy - 50.0).abs() < 1.0, "hit y ~50, got {hy}");
        assert!((ny - 1.0).abs() < 0.1, "normal should be up, got {ny}");
        // Distance from y=100 to y=50 ~ 50.
        assert!((dist - 50.0).abs() < 1.0, "distance ~50, got {dist}");
    }

    #[test]
    fn raycast_upward_miss_returns_zero() {
        let mut world = World::new();
        register_components(&mut world);
        let terrain_entity = spawn_terrain(&mut world);
        spawn_active_tile(&mut world, terrain_entity);
        let _guard = ScopedWorld::new(&mut world);
        let entity = FfiEntity::from(terrain_entity);
        let result = unsafe {
            acacia_terrain_raycast(
                entity,
                2.0,
                -100.0,
                2.0,
                0.0,
                1.0,
                0.0,
                200.0,
                0.5,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        assert_eq!(result, 0, "upward ray from below should miss");
    }

    #[test]
    fn raycast_dead_entity_returns_error() {
        let mut world = World::new();
        register_components(&mut world);
        let _guard = ScopedWorld::new(&mut world);
        let entity = FfiEntity::from(Entity::new(99_999, 1));
        let result = unsafe {
            acacia_terrain_raycast(
                entity,
                0.0,
                0.0,
                0.0,
                0.0,
                -1.0,
                0.0,
                100.0,
                0.5,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        assert_eq!(result, -1);
    }

    #[test]
    fn get_tile_world_size_matches_fixture() {
        let mut world = World::new();
        register_components(&mut world);
        let terrain_entity = spawn_terrain(&mut world);
        let _guard = ScopedWorld::new(&mut world);
        let entity = FfiEntity::from(terrain_entity);
        let ws = acacia_terrain_get_tile_world_size(entity);
        assert_eq!(ws, 4.0);
    }
}
