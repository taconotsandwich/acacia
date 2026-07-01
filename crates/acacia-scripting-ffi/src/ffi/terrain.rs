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
//! component) and assembles `tile_lookup` closures for status-returning
//! terrain queries. Height sampling never exposes the terrain collider's
//! internal hole sentinel over the C# API.
//!
//! ## Authoring (write-side) FFI
//!
//! The `acacia_terrain_editor_*` exports at the bottom of this file
//! wrap [`acacia_terrain::authoring`]'s
//! [`RaiseTool`](acacia_terrain::authoring::RaiseTool),
//! [`LowerTool`](acacia_terrain::authoring::LowerTool),
//! [`SmoothTool`](acacia_terrain::authoring::SmoothTool),
//! [`FlattenTool`](acacia_terrain::authoring::FlattenTool),
//! [`PaintTool`](acacia_terrain::authoring::PaintTool), and
//! [`HoleTool`](acacia_terrain::authoring::HoleTool). They mutate
//! the per-tile [`acacia_terrain::TerrainTileData`] asset and mark
//! the parent [`acacia_terrain::TerrainTile`] component's
//! `dirty_region` so the upload system streams the affected
//! sub-rectangle to the GPU on the next tick. C# editor code in
//! `dotnet/Acacia/Engine/Terrain/TerrainEditor.cs` calls these via
//! `NativeMethodsTerrain.cs`.
//!
//! ### Mutation model: clone-and-replace
//!
//! `Handle<TerrainTileData>` stores its asset behind an
//! `arc_swap::ArcSwapOption<TerrainTileData>` so reads are
//! lock-free. There is no in-place mutation API — callers clone the
//! current `Arc<TerrainTileData>`, mutate the clone, and atomically
//! swap it back in via `Handle::reload_with`. The authoring tools
//! take `&mut TerrainTileData`, so each editor stroke step clones
//! the tile's data, runs the tool, and reloads. The upload system
//! reads the swapped-in value via the same handle on the next tick.

use acacia_ecs::hierarchy::Children;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_world as with_world;
use acacia_scripting_core::FfiEntity;
use acacia_scripting_core::StatusCode;
#[cfg(test)]
use acacia_terrain::MAX_LAYERS;
use acacia_terrain::{
    is_hole_at_world_xz, raycast_terrain, try_sample_normal_world_xz, try_sample_splat_world_xz,
    try_sample_terrain_height_world_xz, HoleMask, Terrain, TerrainTile, TileSampleData,
    TileSplatSample, TileState,
};
use glam::UVec2;

/// Try to sample the terrain height at a world-space `(x, z)`
/// position, writing the result to `out_height` on success.
///
/// Returns:
/// - `Ok` when a finite height was written.
/// - `InvalidArgument` when the query has no terrain height
///   (out-of-bounds, hole vertex, unloaded tile/data, invalid
///   coordinates, or null out pointer).
/// - `EntityDead` when the entity is dead.
/// - `ComponentNotFound` when the entity has no `Terrain` component.
/// - `InternalError` when no world pointer is installed.
///
/// # Safety
///
/// `out_height` must point to one writable `f32`.
#[no_mangle]
pub unsafe extern "C" fn acacia_terrain_try_sample_height(
    entity: FfiEntity,
    world_x: f32,
    world_z: f32,
    out_height: *mut f32,
) -> StatusCode {
    if out_height.is_null() {
        set_last_error("null out_height pointer");
        return StatusCode::InvalidArgument;
    }
    if !world_x.is_finite() || !world_z.is_finite() {
        set_last_error("terrain sample position must be finite");
        return StatusCode::InvalidArgument;
    }

    with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("terrain entity is dead");
            return StatusCode::EntityDead;
        }
        let Some(terrain) = world.get_component::<Terrain>(e).cloned() else {
            set_last_error("entity has no Terrain component");
            return StatusCode::ComponentNotFound;
        };
        let Some(terrain_data) = terrain.terrain_data.get() else {
            set_last_error("Terrain.terrain_data handle is not loaded");
            return StatusCode::InvalidArgument;
        };
        let active_tiles = collect_active_tile_data(world, e);
        let local_x = world_x - terrain.world_origin_xz.x;
        let local_z = world_z - terrain.world_origin_xz.y;
        let Some(height) = try_sample_terrain_height_world_xz(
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
        ) else {
            set_last_error("terrain height is unavailable at the requested position");
            return StatusCode::InvalidArgument;
        };
        unsafe {
            *out_height = height;
        }
        StatusCode::Ok
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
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
/// pointers. Returns [`StatusCode::Ok`] on success and a non-`Ok`
/// status when there is no terrain height at the requested position.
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
    if !world_x.is_finite() || !world_z.is_finite() {
        set_last_error("terrain normal position must be finite");
        return StatusCode::InvalidArgument;
    }
    with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("terrain entity is dead");
            return StatusCode::EntityDead;
        }
        let Some(terrain) = world.get_component::<Terrain>(e).cloned() else {
            set_last_error("entity has no Terrain component");
            return StatusCode::ComponentNotFound;
        };
        let Some(terrain_data) = terrain.terrain_data.get() else {
            set_last_error("Terrain.terrain_data handle is not loaded");
            return StatusCode::InvalidArgument;
        };
        let active_tiles = collect_active_tile_data(world, e);
        let local_x = world_x - terrain.world_origin_xz.x;
        let local_z = world_z - terrain.world_origin_xz.y;
        if try_sample_terrain_height_world_xz(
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
        .is_none()
        {
            set_last_error("terrain normal is unavailable at the requested position");
            return StatusCode::InvalidArgument;
        }
        let Some(normal) = try_sample_normal_world_xz(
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
        ) else {
            set_last_error("terrain normal is unavailable at the requested position");
            return StatusCode::InvalidArgument;
        };
        unsafe {
            *out_nx = normal.x;
            *out_ny = normal.y;
            *out_nz = normal.z;
        }
        StatusCode::Ok
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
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
    if !world_x.is_finite() || !world_z.is_finite() {
        set_last_error("terrain splat position must be finite");
        return -1;
    }
    // Returns `(weights, layer_count)` so the caller can size its
    // output to the terrain's actual layer count rather than the
    // worst-case 16-element padding.
    let result = with_world(|world| -> Result<([f32; 16], i32), i32> {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("terrain entity is dead");
            return Err(-1);
        }
        let Some(terrain) = world.get_component::<Terrain>(e).cloned() else {
            set_last_error("entity has no Terrain component");
            return Err(-1);
        };
        let Some(terrain_data) = terrain.terrain_data.get() else {
            set_last_error("Terrain.terrain_data handle is not loaded");
            return Err(-1);
        };
        let layer_count = terrain_data.layers.len().min(16) as i32;
        let height_tiles = collect_active_tile_data(world, e);
        let active_tiles = collect_active_tile_data_with_splat(world, e);
        let local_x = world_x - terrain.world_origin_xz.x;
        let local_z = world_z - terrain.world_origin_xz.y;
        if try_sample_terrain_height_world_xz(
            terrain.grid_size,
            terrain.tile_world_size,
            terrain_data.height_range,
            (local_x, local_z),
            |coord| {
                let tile = height_tiles.iter().find(|(c, _)| *c == coord)?;
                Some(TileSampleData {
                    heightmap: &tile.1.heightmap,
                    format: terrain_data.heightmap_format,
                    hole_mask: Some(&tile.1.hole_mask),
                    resolution: terrain_data.heightmap_resolution,
                })
            },
        )
        .is_none()
        {
            set_last_error("terrain splat is unavailable at the requested position");
            return Err(-1);
        }
        let Some(weights) = try_sample_splat_world_xz(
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
        ) else {
            set_last_error("terrain splat is unavailable at the requested position");
            return Err(-1);
        };
        Ok((weights, layer_count))
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        Err(-1)
    });
    let Ok((weights, layer_count)) = result else {
        return -1;
    };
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

mod editor;
pub use editor::{
    acacia_terrain_editor_add_height, acacia_terrain_editor_flatten, acacia_terrain_editor_paint,
    acacia_terrain_editor_set_height, acacia_terrain_editor_set_hole, acacia_terrain_editor_smooth,
};

mod tile_content;

pub use tile_content::{
    acacia_terrain_create_tile, acacia_terrain_get_tile_state, acacia_terrain_read_heights,
    acacia_terrain_release_tile, acacia_terrain_update_tile, acacia_terrain_write_heights,
};

/// Walk the terrain's children, collecting every `Active` tile's
/// loaded `(coord, TerrainTileData)`. Used internally by the sample
/// queries; the closure they pass to
/// [`try_sample_terrain_height_world_xz`] looks the requested coord up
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
        // closure pattern `try_sample_terrain_height_world_xz` expects.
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
mod tests;
