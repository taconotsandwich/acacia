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
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::FfiEntity;
use acacia_scripting_core::StatusCode;
use acacia_terrain::authoring::write_heights_region;
use acacia_terrain::authoring::{
    BrushFalloff, BrushShape, FlattenTool, HoleAction, HoleTool, LowerTool, PaintTool, RaiseTool,
    SmoothTool, TerrainBrush, TerrainTool,
};
use acacia_terrain::{
    is_hole_at_world_xz, raycast_terrain, sample_height_nearest, try_sample_normal_world_xz,
    try_sample_splat_world_xz, try_sample_terrain_height_world_xz, HeightmapFormat, HoleMask,
    Terrain, TerrainData, TerrainGpuStorage, TerrainTile, TerrainTileData, TexelRect,
    TileSampleData, TileSplatSample, TileState, MAX_LAYERS,
};
use glam::{UVec2, Vec3};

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

// ---------------------------------------------------------------------------
// Authoring (write-side) FFI
// ---------------------------------------------------------------------------

/// Set the absolute terrain height inside the brush footprint. Wraps
/// the [`RaiseTool`] / [`LowerTool`] pair: the function computes the
/// per-vertex delta required to drive each affected sample to
/// `target_height` and dispatches a single full-strength flatten
/// stroke targeting that height. Matches the C# spec signature
/// `SetHeight(Vector2 worldPos, float brushRadius, float
/// targetHeight, float falloff)` documented in the design notes §12.
///
/// Returns [`StatusCode::Ok`] on success. Other status codes:
/// `EntityDead` (entity is dead or has no `Terrain`),
/// `InvalidArgument` (non-finite parameters or `TerrainData` not
/// loaded), `InternalError` (no world pointer set or the asset
/// reload races a concurrent loader).
#[no_mangle]
pub extern "C" fn acacia_terrain_editor_set_height(
    entity: FfiEntity,
    world_x: f32,
    world_z: f32,
    brush_radius: f32,
    target_height: f32,
    falloff: f32,
) -> StatusCode {
    if !world_x.is_finite()
        || !world_z.is_finite()
        || !brush_radius.is_finite()
        || brush_radius <= 0.0
        || !target_height.is_finite()
        || !falloff.is_finite()
        || falloff < 0.0
    {
        set_last_error("non-finite or non-positive editor parameter");
        return StatusCode::InvalidArgument;
    }
    let brush = build_brush(brush_radius, falloff, 1.0);
    apply_tool_to_overlapping_tiles(
        entity,
        world_x,
        world_z,
        brush_radius,
        |tile_data, terrain, local_x, local_z| {
            let hit = Vec3::new(local_x, target_height, local_z);
            FlattenTool.apply(&brush, hit, tile_data, terrain, 1.0)
        },
    )
}

/// Add a height delta inside the brush footprint. Positive
/// `delta_height` raises terrain; negative lowers it. Each call is
/// a single stroke step — the C# editor accumulates multiple steps
/// into a logical stroke. Matches the spec signature
/// `AddHeight(Vector2 worldPos, float brushRadius, float
/// deltaHeight, float falloff)`.
#[no_mangle]
pub extern "C" fn acacia_terrain_editor_add_height(
    entity: FfiEntity,
    world_x: f32,
    world_z: f32,
    brush_radius: f32,
    delta_height: f32,
    falloff: f32,
) -> StatusCode {
    if !world_x.is_finite()
        || !world_z.is_finite()
        || !brush_radius.is_finite()
        || brush_radius <= 0.0
        || !delta_height.is_finite()
        || !falloff.is_finite()
        || falloff < 0.0
    {
        set_last_error("non-finite or non-positive editor parameter");
        return StatusCode::InvalidArgument;
    }
    // Compose the per-tick height delta into Raise/Lower's
    // `strength * dt * (max - min)` formula. Use `dt = 1.0` and
    // `strength = |delta_height / (max - min)|` so the resulting
    // peak per-vertex delta at the brush centre matches the C# user
    // input. The sign picks the tool.
    apply_tool_to_overlapping_tiles(
        entity,
        world_x,
        world_z,
        brush_radius,
        |tile_data, terrain, local_x, local_z| {
            let span = (terrain.height_range.1 - terrain.height_range.0).max(f32::EPSILON);
            let strength = (delta_height.abs() / span).clamp(0.0, 1.0);
            let brush = build_brush(brush_radius, falloff, strength);
            let hit = Vec3::new(local_x, 0.0, local_z);
            if delta_height >= 0.0 {
                RaiseTool.apply(&brush, hit, tile_data, terrain, 1.0)
            } else {
                LowerTool.apply(&brush, hit, tile_data, terrain, 1.0)
            }
        },
    )
}

/// Smooth terrain heights inside the brush footprint. Pulls each
/// vertex toward the average of its 8 immediate neighbours.
/// `strength` is the per-step blend factor in `[0, 1]`. Matches
/// `Smooth(Vector2 worldPos, float brushRadius, float strength,
/// float falloff)`.
#[no_mangle]
pub extern "C" fn acacia_terrain_editor_smooth(
    entity: FfiEntity,
    world_x: f32,
    world_z: f32,
    brush_radius: f32,
    strength: f32,
    falloff: f32,
) -> StatusCode {
    if !world_x.is_finite()
        || !world_z.is_finite()
        || !brush_radius.is_finite()
        || brush_radius <= 0.0
        || !strength.is_finite()
        || strength < 0.0
        || strength > 1.0
        || !falloff.is_finite()
        || falloff < 0.0
    {
        set_last_error("non-finite or out-of-range editor parameter");
        return StatusCode::InvalidArgument;
    }
    let brush = build_brush(brush_radius, falloff, strength);
    apply_tool_to_overlapping_tiles(
        entity,
        world_x,
        world_z,
        brush_radius,
        |tile_data, terrain, local_x, local_z| {
            let hit = Vec3::new(local_x, 0.0, local_z);
            SmoothTool.apply(&brush, hit, tile_data, terrain, 1.0)
        },
    )
}

/// Flatten terrain to `target_height` inside the brush footprint.
/// `strength` is the per-step blend in `[0, 1]`. Matches
/// `Flatten(Vector2 worldPos, float brushRadius, float targetHeight,
/// float falloff)`. The spec C# API has no separate strength
/// parameter — `falloff` doubles as the blend curve and the call
/// runs at full strength.
#[no_mangle]
pub extern "C" fn acacia_terrain_editor_flatten(
    entity: FfiEntity,
    world_x: f32,
    world_z: f32,
    brush_radius: f32,
    target_height: f32,
    falloff: f32,
) -> StatusCode {
    if !world_x.is_finite()
        || !world_z.is_finite()
        || !brush_radius.is_finite()
        || brush_radius <= 0.0
        || !target_height.is_finite()
        || !falloff.is_finite()
        || falloff < 0.0
    {
        set_last_error("non-finite or non-positive editor parameter");
        return StatusCode::InvalidArgument;
    }
    let brush = build_brush(brush_radius, falloff, 1.0);
    apply_tool_to_overlapping_tiles(
        entity,
        world_x,
        world_z,
        brush_radius,
        |tile_data, terrain, local_x, local_z| {
            let hit = Vec3::new(local_x, target_height, local_z);
            FlattenTool.apply(&brush, hit, tile_data, terrain, 1.0)
        },
    )
}

/// Paint a single material layer's splatmap weight inside the brush
/// footprint. `layer_index` is the 0-based index into the parent
/// terrain's layer list and must be in `[0, MAX_LAYERS)` — the
/// terrain backing store is 4 splatmap chunks x 4 RGBA channels, so
/// indices `>= 16` can never resolve to a real splat channel.
/// `strength` is the per-step gain in `[0, 1]`. Matches
/// `Paint(Vector2 worldPos, float brushRadius, int layerIndex, float
/// strength, float falloff)`.
///
/// Returns `InvalidArgument` when `layer_index` is negative or
/// `>= MAX_LAYERS`. Previously this path accepted any `u8` value and
/// the underlying tool silently no-op'd when the requested splatmap
/// chunk didn't exist, leaving C# callers unable to distinguish a
/// successful paint from a wasted call against a non-existent layer.
#[no_mangle]
pub extern "C" fn acacia_terrain_editor_paint(
    entity: FfiEntity,
    world_x: f32,
    world_z: f32,
    brush_radius: f32,
    layer_index: i32,
    strength: f32,
    falloff: f32,
) -> StatusCode {
    if !world_x.is_finite()
        || !world_z.is_finite()
        || !brush_radius.is_finite()
        || brush_radius <= 0.0
        || !strength.is_finite()
        || strength < 0.0
        || strength > 1.0
        || !falloff.is_finite()
        || falloff < 0.0
    {
        set_last_error("non-finite or out-of-range editor parameter");
        return StatusCode::InvalidArgument;
    }
    if layer_index < 0 || (layer_index as usize) >= MAX_LAYERS {
        set_last_error(&format!(
            "layer_index out of range [0, {MAX_LAYERS}); got {layer_index}"
        ));
        return StatusCode::InvalidArgument;
    }
    let layer = layer_index as u8;
    let brush = build_brush(brush_radius, falloff, strength);
    apply_tool_to_overlapping_tiles(
        entity,
        world_x,
        world_z,
        brush_radius,
        |tile_data, terrain, local_x, local_z| {
            let hit = Vec3::new(local_x, 0.0, local_z);
            PaintTool::new(layer).apply(&brush, hit, tile_data, terrain, 1.0)
        },
    )
}

/// Toggle the hole bit at every vertex inside the brush footprint.
/// `punch != 0` marks vertices as holes (vertex shader discards,
/// physics returns sentinel); `punch == 0` clears the hole flag.
/// Matches `SetHole(Vector2 worldPos, float brushRadius, bool punch)`
/// through an explicit byte-sized FFI flag. The hole brush always runs
/// at constant falloff because the underlying mask is binary — soft
/// falloff produces noisy rasterised circle edges instead of a clean
/// circular hole.
#[no_mangle]
pub extern "C" fn acacia_terrain_editor_set_hole(
    entity: FfiEntity,
    world_x: f32,
    world_z: f32,
    brush_radius: f32,
    punch: u8,
) -> StatusCode {
    if !world_x.is_finite()
        || !world_z.is_finite()
        || !brush_radius.is_finite()
        || brush_radius <= 0.0
    {
        set_last_error("non-finite or non-positive editor parameter");
        return StatusCode::InvalidArgument;
    }
    // Use constant falloff: hole bits are binary, so a falloff
    // curve only changes the rasterised footprint edge stochastically.
    let brush = TerrainBrush {
        radius: brush_radius,
        falloff: BrushFalloff::Constant,
        strength: 1.0,
        shape: BrushShape::Circle,
    };
    apply_tool_to_overlapping_tiles(
        entity,
        world_x,
        world_z,
        brush_radius,
        |tile_data, terrain, local_x, local_z| {
            let hit = Vec3::new(local_x, 0.0, local_z);
            let tool = HoleTool {
                action: if punch != 0 {
                    HoleAction::Set
                } else {
                    HoleAction::Clear
                },
                threshold: 0.0,
            };
            tool.apply(&brush, hit, tile_data, terrain, 1.0)
        },
    )
}

// ---------------------------------------------------------------------------
// Terrain tile content FFI
// ---------------------------------------------------------------------------
//
// Spec the design notes §6/§8: terrain STRUCTURE (grid size, tile size,
// height range, formats) stays authored in the `TerrainData` asset.
// These six exports let a C# script supply tile CONTENT into that
// authored frame at run time — filling an empty grid cell, replacing a
// tile, writing/reading a height sub-rectangle, evicting a tile, and
// probing tile state. Script-created tiles are caller-owned: the
// camera-distance streaming system and the GPU memory-budget evictor
// both skip them (see `TerrainTile::scripted`), so they stay resident
// regardless of camera position until the script releases them.
//
// The content path reuses the existing invalidation chain: encode
// heights via the shared `write_heights_region` (the same clamp +
// R16Unorm range-map / R32Float passthrough the sculpt brushes use),
// swap the tile asset in via `Handle::reload_with`, mark the tile's
// `dirty_region` so the upload system streams the affected texels, and
// (because the dirty region clears) latch `pending_collider_rebuild` so
// `sync_terrain_colliders_system` rebuilds the Rapier heightfield.

/// Create a script-owned tile at grid cell `(x, y)`, filling it with the
/// caller-supplied content. The cell must currently be empty (no
/// resident or in-flight tile); the new tile becomes immediately
/// resident (`Active`) and rendering/physics-eligible regardless of
/// camera distance.
///
/// `heights_ptr` is `resolution * resolution` world-space `f32` heights
/// in row-major order (required). `splats_ptr` is optional RGBA8 layer
/// weights at the splatmap resolution (`splats_len == 0` for the default
/// single full-weight base layer). `holes_ptr` is an optional
/// `resolution * resolution` array of `bool` hole flags (`holes_len == 0`
/// for no holes).
///
/// Returns [`StatusCode::Ok`] on success. Status codes:
/// `EntityDead` (entity dead), `ComponentNotFound` (no `Terrain`),
/// `InvalidArgument` (coord out of grid, null/short heights, mismatched
/// optional channel, or `TerrainData` not loaded), `AlreadyExists` (the
/// cell is already occupied — no silent overwrite), `InternalError` (no
/// world pointer).
///
/// # Safety
///
/// `heights_ptr` must point to `heights_len` readable `f32`s.
/// `splats_ptr` must point to `splats_len` readable `u8`s (or be null
/// when `splats_len == 0`). `holes_ptr` must point to `holes_len`
/// readable `bool`s (or be null when `holes_len == 0`).
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn acacia_terrain_create_tile(
    entity: FfiEntity,
    x: u32,
    y: u32,
    heights_ptr: *const f32,
    heights_len: u32,
    splats_ptr: *const u8,
    splats_len: u32,
    holes_ptr: *const u8,
    holes_len: u32,
) -> StatusCode {
    write_tile_content(
        entity,
        x,
        y,
        heights_ptr,
        heights_len,
        splats_ptr,
        splats_len,
        holes_ptr,
        holes_len,
        WriteMode::Create,
    )
}

/// Replace the entire content of an already-resident script-created or
/// streamed tile at `(x, y)`. The tile must be resident (`Loaded` or
/// `Active`). Parameters mirror [`acacia_terrain_create_tile`].
///
/// Returns [`StatusCode::Ok`] on success. Status codes:
/// `EntityDead`, `ComponentNotFound`, `InvalidArgument` (coord out of
/// grid, null/short heights, mismatched optional channel, or
/// `TerrainData` not loaded), `InvalidHandle` (the tile is not
/// resident), `InternalError` (no world pointer).
///
/// # Safety
///
/// See [`acacia_terrain_create_tile`].
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn acacia_terrain_update_tile(
    entity: FfiEntity,
    x: u32,
    y: u32,
    heights_ptr: *const f32,
    heights_len: u32,
    splats_ptr: *const u8,
    splats_len: u32,
    holes_ptr: *const u8,
    holes_len: u32,
) -> StatusCode {
    write_tile_content(
        entity,
        x,
        y,
        heights_ptr,
        heights_len,
        splats_ptr,
        splats_len,
        holes_ptr,
        holes_len,
        WriteMode::Update,
    )
}

/// Write a sub-rectangle of world-space heights into a resident tile's
/// heightmap. The tile at `(x, y)` must be resident (`Loaded` or
/// `Active`); the `[region_x, region_x + region_w) × [region_y,
/// region_y + region_h)` rectangle must lie fully inside the tile's
/// `resolution × resolution` grid; `heights_ptr` is
/// `region_w * region_h` `f32`s row-major.
///
/// Marks only the written sub-rectangle dirty, so the upload system
/// issues a partial `write_texture` and the collider rebuilds on the
/// next physics tick.
///
/// Returns [`StatusCode::Ok`] on success. Status codes: `EntityDead`,
/// `ComponentNotFound`, `InvalidArgument` (coord/region out of bounds,
/// null/short heights, or `TerrainData` not loaded), `InvalidHandle`
/// (tile not resident), `InternalError`.
///
/// # Safety
///
/// `heights_ptr` must point to `region_w * region_h` readable `f32`s.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn acacia_terrain_write_heights(
    entity: FfiEntity,
    x: u32,
    y: u32,
    region_x: u32,
    region_y: u32,
    region_w: u32,
    region_h: u32,
    heights_ptr: *const f32,
    heights_len: u32,
) -> StatusCode {
    let region = TexelRect::new(region_x, region_y, region_w, region_h);
    let Some(expected) = (region_w as usize).checked_mul(region_h as usize) else {
        set_last_error("terrain write_heights region area overflows");
        return StatusCode::InvalidArgument;
    };
    if region.is_empty() {
        set_last_error("terrain write_heights region must be non-empty");
        return StatusCode::InvalidArgument;
    }
    if heights_ptr.is_null() || heights_len as usize != expected {
        set_last_error("terrain write_heights expects region_w * region_h heights");
        return StatusCode::InvalidArgument;
    }
    let heights = unsafe { std::slice::from_raw_parts(heights_ptr, heights_len as usize) };
    if heights.iter().any(|h| !h.is_finite()) {
        set_last_error("terrain write_heights values must be finite");
        return StatusCode::InvalidArgument;
    }

    with_world_mut(|world| {
        let parts = match resolve_resident_tile_terrain(world, entity, x, y) {
            Ok(parts) => parts,
            Err(status) => return status,
        };
        if region.x_end() > parts.resolution || region.y_end() > parts.resolution {
            set_last_error("terrain write_heights region exceeds tile resolution");
            return StatusCode::InvalidArgument;
        }
        let Some((child, handle)) = find_resident_tile(world, &parts.terrain, entity, x, y) else {
            set_last_error("terrain write_heights target tile is not resident");
            return StatusCode::InvalidHandle;
        };
        let Some(current) = handle.get() else {
            set_last_error("terrain write_heights target tile data was evicted");
            return StatusCode::InvalidHandle;
        };
        let mut working: TerrainTileData = (*current).clone();
        write_heights_region(
            &mut working.heightmap,
            parts.format,
            parts.resolution,
            parts.height_range,
            region,
            heights,
        );
        if !handle.reload_with(working) {
            set_last_error("terrain write_heights reload raced a concurrent loader");
            return StatusCode::InternalError;
        }
        if let Some(tile_mut) = world.get_component_mut::<TerrainTile>(child) {
            tile_mut.mark_dirty(region);
        }
        StatusCode::Ok
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}

/// Read a sub-rectangle of a resident tile's heightmap into
/// `out_heights_ptr` as world-space `f32`s, row-major. The tile at
/// `(x, y)` must be resident; the region must lie fully inside the
/// tile; `out_heights_len` must equal `region_w * region_h`.
///
/// Returns [`StatusCode::Ok`] on success. Status codes mirror
/// [`acacia_terrain_write_heights`].
///
/// # Safety
///
/// `out_heights_ptr` must point to `region_w * region_h` writable
/// `f32`s.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn acacia_terrain_read_heights(
    entity: FfiEntity,
    x: u32,
    y: u32,
    region_x: u32,
    region_y: u32,
    region_w: u32,
    region_h: u32,
    out_heights_ptr: *mut f32,
    out_heights_len: u32,
) -> StatusCode {
    let region = TexelRect::new(region_x, region_y, region_w, region_h);
    let Some(expected) = (region_w as usize).checked_mul(region_h as usize) else {
        set_last_error("terrain read_heights region area overflows");
        return StatusCode::InvalidArgument;
    };
    if region.is_empty() {
        set_last_error("terrain read_heights region must be non-empty");
        return StatusCode::InvalidArgument;
    }
    if out_heights_ptr.is_null() || out_heights_len as usize != expected {
        set_last_error("terrain read_heights expects region_w * region_h out slots");
        return StatusCode::InvalidArgument;
    }

    with_world(|world| {
        let parts = match resolve_resident_tile_terrain(world, entity, x, y) {
            Ok(parts) => parts,
            Err(status) => return status,
        };
        if region.x_end() > parts.resolution || region.y_end() > parts.resolution {
            set_last_error("terrain read_heights region exceeds tile resolution");
            return StatusCode::InvalidArgument;
        }
        let Some((_child, handle)) = find_resident_tile(world, &parts.terrain, entity, x, y) else {
            set_last_error("terrain read_heights target tile is not resident");
            return StatusCode::InvalidHandle;
        };
        let Some(tile_data) = handle.get() else {
            set_last_error("terrain read_heights target tile data was evicted");
            return StatusCode::InvalidHandle;
        };
        let out = unsafe { std::slice::from_raw_parts_mut(out_heights_ptr, expected) };
        for row in 0..region.height {
            for col in 0..region.width {
                let idx = (row as usize) * (region.width as usize) + (col as usize);
                out[idx] = sample_height_nearest(
                    &tile_data.heightmap,
                    parts.format,
                    parts.resolution,
                    parts.height_range,
                    region.x + col,
                    region.y + row,
                );
            }
        }
        StatusCode::Ok
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}

/// Evict a script-created tile at `(x, y)`: drop its CPU data, release
/// its GPU texture-array slot, and remove its physics collider. This is
/// the only exit for script-created tiles (streamed tiles are managed by
/// the camera-distance system). The tile transitions to `Unloaded`;
/// subsequent writes against it fail until it is re-created.
///
/// Returns [`StatusCode::Ok`] on success. Status codes: `EntityDead`,
/// `ComponentNotFound`, `InvalidArgument` (coord out of grid),
/// `InvalidHandle` (no script-created tile at the cell), `InternalError`.
#[no_mangle]
pub extern "C" fn acacia_terrain_release_tile(entity: FfiEntity, x: u32, y: u32) -> StatusCode {
    with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("terrain entity is dead");
            return StatusCode::EntityDead;
        }
        let Some(terrain) = world.get_component::<Terrain>(e).cloned() else {
            set_last_error("entity has no Terrain component");
            return StatusCode::ComponentNotFound;
        };
        let coord = UVec2::new(x, y);
        if !coord_in_grid(coord, terrain.grid_size) {
            set_last_error("terrain tile coordinate is outside the grid");
            return StatusCode::InvalidArgument;
        }
        let Some(child) = find_tile_child(world, e, coord) else {
            set_last_error("no tile at the requested coordinate");
            return StatusCode::InvalidHandle;
        };
        let Some(tile) = world.get_component::<TerrainTile>(child).cloned() else {
            set_last_error("no tile at the requested coordinate");
            return StatusCode::InvalidHandle;
        };
        if !tile.scripted {
            set_last_error("acacia_terrain_release_tile only evicts script-created tiles");
            return StatusCode::InvalidHandle;
        }
        // Release the GPU slot up front (no-op when the upload system
        // never assigned one). The collider + marker drop out when the
        // physics sync next observes the tile leave `Active`.
        if let Some(storage) = world.get_component_mut::<TerrainGpuStorage>(e) {
            storage.release_slot(coord);
        }
        let mut next = tile;
        next.state = TileState::Unloaded;
        next.tile_data = None;
        next.dirty_region = None;
        next.pending_collider_rebuild = false;
        next.scripted = false;
        next.target_mip = 0;
        world.add_component(child, next);
        StatusCode::Ok
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}

/// Write the [`TileState`] of the tile at grid cell `(x, y)` into
/// `out_state` as a `u32`: `0 = Unloaded`, `1 = Loading`, `2 = Loaded`,
/// `3 = Active`. A cell with no spawned tile entity reports `Unloaded`.
///
/// Returns [`StatusCode::Ok`] on success. Status codes: `EntityDead`,
/// `ComponentNotFound`, `InvalidArgument` (coord out of grid or null
/// out pointer), `InternalError`.
///
/// # Safety
///
/// `out_state` must point to one writable `u32`.
#[no_mangle]
pub unsafe extern "C" fn acacia_terrain_get_tile_state(
    entity: FfiEntity,
    x: u32,
    y: u32,
    out_state: *mut u32,
) -> StatusCode {
    if out_state.is_null() {
        set_last_error("null out_state pointer");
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
        let coord = UVec2::new(x, y);
        if !coord_in_grid(coord, terrain.grid_size) {
            set_last_error("terrain tile coordinate is outside the grid");
            return StatusCode::InvalidArgument;
        }
        let state = find_tile_child(world, e, coord)
            .and_then(|child| world.get_component::<TerrainTile>(child).map(|t| t.state))
            .unwrap_or(TileState::Unloaded);
        unsafe {
            *out_state = tile_state_to_u32(state);
        }
        StatusCode::Ok
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}

/// Whether `coord` lies inside the `grid_size` tile grid.
fn coord_in_grid(coord: UVec2, grid_size: UVec2) -> bool {
    coord.x < grid_size.x && coord.y < grid_size.y
}

/// Stable wire encoding of [`TileState`] for the C# `TerrainTileState`
/// mirror. Must match the enum order on the C# side.
fn tile_state_to_u32(state: TileState) -> u32 {
    match state {
        TileState::Unloaded => 0,
        TileState::Loading => 1,
        TileState::Loaded => 2,
        TileState::Active => 3,
    }
}

/// Find the `TerrainTile` child entity of `terrain_entity` at `coord`.
fn find_tile_child(
    world: &acacia_ecs::world::World,
    terrain_entity: acacia_core::Entity,
    coord: UVec2,
) -> Option<acacia_core::Entity> {
    let children = world.get_component::<Children>(terrain_entity)?;
    children
        .0
        .iter()
        .copied()
        .find(|child| world.get_component::<TerrainTile>(*child).map(|t| t.coord) == Some(coord))
}

/// Resolve the parent terrain config for a resident-tile operation:
/// validates entity/component/grid/loaded-data and returns the cloned
/// `Terrain` plus the unpacked `TerrainData` fields the encode/decode
/// paths need. On any failure sets the last error and returns the
/// matching status.
struct ResidentTileTerrain {
    terrain: Terrain,
    /// The loaded parent `TerrainData` asset (blob-length helpers).
    data: std::sync::Arc<TerrainData>,
    /// Heightmap texels per tile edge.
    resolution: u32,
    /// World-space `(min, max)` height range used for R16Unorm mapping.
    height_range: (f32, f32),
    format: HeightmapFormat,
}

fn resolve_resident_tile_terrain(
    world: &acacia_ecs::world::World,
    entity: FfiEntity,
    x: u32,
    y: u32,
) -> Result<ResidentTileTerrain, StatusCode> {
    let e = acacia_core::Entity::from(entity);
    if !world.is_alive(e) {
        set_last_error("terrain entity is dead");
        return Err(StatusCode::EntityDead);
    }
    let Some(terrain) = world.get_component::<Terrain>(e).cloned() else {
        set_last_error("entity has no Terrain component");
        return Err(StatusCode::ComponentNotFound);
    };
    let coord = UVec2::new(x, y);
    if !coord_in_grid(coord, terrain.grid_size) {
        set_last_error("terrain tile coordinate is outside the grid");
        return Err(StatusCode::InvalidArgument);
    }
    let Some(data) = terrain.terrain_data.get() else {
        set_last_error("Terrain.terrain_data handle is not loaded");
        return Err(StatusCode::InvalidArgument);
    };
    Ok(ResidentTileTerrain {
        resolution: data.heightmap_resolution,
        height_range: data.height_range,
        format: data.heightmap_format,
        data,
        terrain,
    })
}

/// Find a resident (`Loaded` or `Active`) tile at `coord` and return its
/// child entity plus a clone of its data handle. `None` when the cell
/// has no tile or the tile is not resident.
fn find_resident_tile(
    world: &acacia_ecs::world::World,
    terrain: &Terrain,
    entity: FfiEntity,
    x: u32,
    y: u32,
) -> Option<(acacia_core::Entity, acacia_loader::Handle<TerrainTileData>)> {
    let _ = terrain;
    let e = acacia_core::Entity::from(entity);
    let coord = UVec2::new(x, y);
    let child = find_tile_child(world, e, coord)?;
    let tile = world.get_component::<TerrainTile>(child)?;
    if !matches!(tile.state, TileState::Loaded | TileState::Active) {
        return None;
    }
    let handle = tile.tile_data.clone()?;
    Some((child, handle))
}

/// Shared implementation of [`acacia_terrain_create_tile`] /
/// [`acacia_terrain_update_tile`]. `mode` selects the occupancy
/// precondition (create requires an empty cell; update requires a
/// resident tile) and the resulting residency.
#[allow(clippy::too_many_arguments)]
unsafe fn write_tile_content(
    entity: FfiEntity,
    x: u32,
    y: u32,
    heights_ptr: *const f32,
    heights_len: u32,
    splats_ptr: *const u8,
    splats_len: u32,
    holes_ptr: *const u8,
    holes_len: u32,
    mode: WriteMode,
) -> StatusCode {
    with_world_mut(|world| {
        let ResidentTileTerrain {
            terrain,
            data,
            resolution,
            height_range,
            format,
        } = match resolve_resident_tile_terrain(world, entity, x, y) {
            Ok(parts) => parts,
            Err(status) => return status,
        };
        let e = acacia_core::Entity::from(entity);
        let coord = UVec2::new(x, y);

        let Some(texels) = (resolution as usize).checked_mul(resolution as usize) else {
            set_last_error("terrain tile resolution overflows");
            return StatusCode::InvalidArgument;
        };
        if heights_ptr.is_null() || heights_len as usize != texels {
            set_last_error("terrain tile heights must be resolution * resolution values");
            return StatusCode::InvalidArgument;
        }
        let heights = unsafe { std::slice::from_raw_parts(heights_ptr, texels) };
        if heights.iter().any(|h| !h.is_finite()) {
            set_last_error("terrain tile heights must be finite");
            return StatusCode::InvalidArgument;
        }

        // Optional splat channel: empty, or exactly one RGBA8 splatmap
        // at the splat resolution.
        let splat_blob_len = data.splatmap_blob_len();
        let splatmaps: Vec<Vec<u8>> = if splats_len == 0 {
            Vec::new()
        } else {
            if splats_ptr.is_null() || splats_len as usize != splat_blob_len {
                set_last_error(
                    "terrain tile splats must be empty or one RGBA8 splatmap at the splat resolution",
                );
                return StatusCode::InvalidArgument;
            }
            let bytes = unsafe { std::slice::from_raw_parts(splats_ptr, splats_len as usize) };
            vec![bytes.to_vec()]
        };

        // Optional hole channel: empty, or resolution^2 bools.
        let mut hole_mask = HoleMask::new(resolution);
        if holes_len != 0 {
            if holes_ptr.is_null() || holes_len as usize != texels {
                set_last_error("terrain tile holes must be empty or resolution * resolution flags");
                return StatusCode::InvalidArgument;
            }
            let flags = unsafe { std::slice::from_raw_parts(holes_ptr, texels) };
            for (i, flag) in flags.iter().enumerate() {
                if *flag != 0 {
                    let hx = (i % resolution as usize) as u32;
                    let hy = (i / resolution as usize) as u32;
                    // Bounded by construction; ignore the unreachable
                    // out-of-bounds error.
                    let _ = hole_mask.set_hole(hx, hy, true);
                }
            }
        }

        // Encode the heightmap through the shared sculpt-path encoder so
        // script-authored tiles are byte-identical to brush-authored
        // ones for the same input + format.
        let mut heightmap = vec![0u8; data.heightmap_blob_len()];
        write_heights_region(
            &mut heightmap,
            format,
            resolution,
            height_range,
            TexelRect::full(resolution),
            heights,
        );

        let tile_data = TerrainTileData {
            coord,
            heightmap,
            heightmap_mips: Vec::new(),
            splatmaps,
            hole_mask,
            detail_density: Vec::new(),
            normal_map: Vec::new(),
        };

        match mode {
            WriteMode::Create => {
                // The cell must be empty: either no tile entity, or a
                // spawned-but-`Unloaded` placeholder. A resident or
                // in-flight tile (`Loading`/`Loaded`/`Active`, whether
                // streamed or scripted) is an occupied cell — no silent
                // overwrite.
                let existing = find_tile_child(world, e, coord);
                if let Some(child) = existing {
                    if let Some(tile) = world.get_component::<TerrainTile>(child) {
                        if tile.state != TileState::Unloaded {
                            set_last_error("terrain cell is already occupied");
                            return StatusCode::AlreadyExists;
                        }
                    }
                }
                let child = match existing {
                    Some(child) => child,
                    None => {
                        let child = world.spawn();
                        world.add_component(child, TerrainTile::unloaded(coord));
                        world.set_parent(child, e);
                        child
                    }
                };
                // Issue a synthetic in-memory handle and drive the tile
                // through the legal state chain
                // Unloaded -> Loading -> Loaded -> Active so the upload
                // and collider-sync systems pick it up next tick.
                let handle = acacia_loader::Handle::<TerrainTileData>::new(acacia_core::AssetId::new());
                handle.set_loading();
                handle.set_loaded(tile_data);
                let Some(mut tile) = world.get_component::<TerrainTile>(child).cloned() else {
                    set_last_error("terrain tile vanished during create");
                    return StatusCode::InternalError;
                };
                tile.state = TileState::Active;
                tile.tile_data = Some(handle);
                tile.dirty_region = Some(TexelRect::full(resolution));
                tile.pending_collider_rebuild = false;
                tile.scripted = true;
                tile.target_mip = 0;
                world.add_component(child, tile);
                StatusCode::Ok
            }
            WriteMode::Update => {
                let Some((child, handle)) = find_resident_tile(world, &terrain, entity, x, y)
                else {
                    set_last_error("terrain update_tile target tile is not resident");
                    return StatusCode::InvalidHandle;
                };
                if !handle.reload_with(tile_data) {
                    set_last_error("terrain update_tile reload raced a concurrent loader");
                    return StatusCode::InternalError;
                }
                if let Some(tile_mut) = world.get_component_mut::<TerrainTile>(child) {
                    tile_mut.mark_dirty(TexelRect::full(resolution));
                }
                StatusCode::Ok
            }
        }
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}

/// Occupancy mode for [`write_tile_content`].
#[derive(Clone, Copy)]
enum WriteMode {
    /// Fill an empty cell; the cell must not already be occupied.
    Create,
    /// Replace a resident tile; the tile must be `Loaded` or `Active`.
    Update,
}

/// Construct a [`TerrainBrush`] from the C# `(radius, falloff,
/// strength)` triple. `falloff` is a scalar selector: `0` ->
/// constant (sharp), `1` -> linear, anything else -> smooth
/// (smoothstep, the spec default). Authoring callers that need
/// custom falloff curves can extend this mapping when the C# enum
/// is added — for now the surface mirrors what `TerrainEditor.cs`
/// passes today.
fn build_brush(radius: f32, falloff: f32, strength: f32) -> TerrainBrush {
    let curve = if falloff == 0.0 {
        BrushFalloff::Constant
    } else if (falloff - 1.0).abs() < f32::EPSILON {
        BrushFalloff::Linear
    } else {
        BrushFalloff::Smooth
    };
    TerrainBrush {
        radius,
        falloff: curve,
        strength: strength.clamp(0.0, 1.0),
        shape: BrushShape::Circle,
    }
}

/// Shared dispatch: walk the terrain entity's children, find every
/// tile whose world-space rectangle overlaps the brush footprint,
/// clone the tile asset, run `apply` against the clone, and reload
/// the handle with the mutated copy. Each affected tile also gets
/// its `dirty_region` extended so the upload system picks up the
/// change.
///
/// `apply` returns the modified [`TexelRect`] (passed straight
/// through to `TerrainTile::mark_dirty`) or `None` if the tool
/// no-op'd that tile (e.g. brush radius rounded to zero texels, or
/// the splatmap chunk wasn't allocated). Tiles that no-op are
/// silently skipped — they are not an error.
fn apply_tool_to_overlapping_tiles(
    entity: FfiEntity,
    world_x: f32,
    world_z: f32,
    brush_radius: f32,
    mut apply: impl FnMut(
        &mut acacia_terrain::TerrainTileData,
        &acacia_terrain::TerrainData,
        f32,
        f32,
    ) -> Option<TexelRect>,
) -> StatusCode {
    let Some(status) = with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("terrain entity is dead");
            return StatusCode::EntityDead;
        }
        let Some(terrain) = world.get_component::<Terrain>(e).cloned() else {
            set_last_error("entity has no Terrain component");
            return StatusCode::EntityDead;
        };
        let Some(terrain_data_arc) = terrain.terrain_data.get() else {
            set_last_error("Terrain.terrain_data is not loaded");
            return StatusCode::InvalidArgument;
        };
        let terrain_data = (*terrain_data_arc).clone();
        // Translate the cursor into terrain-local space so the
        // tile-overlap math runs against the asset's coordinate
        // frame (matches the read-side FFI's offset handling).
        let local_x = world_x - terrain.world_origin_xz.x;
        let local_z = world_z - terrain.world_origin_xz.y;
        // Collect the candidate tiles up front. We borrow the
        // children list, clone the per-tile (coord, entity, handle)
        // triples, then drop the immutable borrow before we start
        // mutating components / asset handles.
        let mut candidates: Vec<TileEditCandidate> = Vec::new();
        if let Some(children) = world.get_component::<Children>(e) {
            for child in children.0.iter().copied() {
                let Some(tile) = world.get_component::<TerrainTile>(child) else {
                    continue;
                };
                // Active OR Loaded — both have asset bytes in
                // memory. The streaming system promotes Loaded to
                // Active once the GPU upload completes, but the
                // edits should land in the asset either way; the
                // upload system picks the dirty region up on the
                // next tick.
                if !matches!(tile.state, TileState::Active | TileState::Loaded) {
                    continue;
                }
                let Some(handle) = tile.tile_data.clone() else {
                    continue;
                };
                if !tile_overlaps_brush(
                    tile.coord,
                    terrain.tile_world_size,
                    local_x,
                    local_z,
                    brush_radius,
                ) {
                    continue;
                }
                candidates.push(TileEditCandidate {
                    child,
                    coord: tile.coord,
                    handle,
                });
            }
        }
        // Apply the tool to each affected tile. The candidate
        // walked-once iterator decouples the asset mutation from
        // the component mutation; the latter needs a separate
        // `get_component_mut` per child after the asset swap
        // completes.
        for candidate in candidates {
            let Some(current) = candidate.handle.get() else {
                // Race: tile unloaded between collection and apply.
                continue;
            };
            let mut working_copy: acacia_terrain::TerrainTileData = (*current).clone();
            // The tool reads `tile_data.coord`, but the asset's
            // coord field may have been authored at (0, 0) when the
            // tile is loaded from a generic blob. Override with the
            // ECS-side coord so the world-to-texel math lines up.
            working_copy.coord = candidate.coord;
            // Tools expect positions in the terrain's local frame
            // because tile coords are already local.
            let dirty = apply(&mut working_copy, &terrain_data, local_x, local_z);
            // Swap the modified copy back in. `reload_with` only
            // succeeds when the handle is in the `Loaded` state; if
            // another thread reloaded the asset between our `get`
            // and `reload_with`, our edit is silently dropped — log
            // and continue rather than aborting the stroke.
            if !candidate.handle.reload_with(working_copy) {
                tracing::warn!(
                    "terrain editor: tile_data reload_with failed for tile {coord:?}",
                    coord = candidate.coord,
                );
                continue;
            }
            if let Some(rect) = dirty {
                if let Some(tile_mut) = world.get_component_mut::<TerrainTile>(candidate.child) {
                    tile_mut.mark_dirty(rect);
                }
            }
        }
        StatusCode::Ok
    }) else {
        set_last_error("no world pointer set");
        return StatusCode::InternalError;
    };
    status
}

/// Conservative AABB overlap check between a tile's world-space
/// rectangle and a circular brush footprint. Used to skip tiles the
/// brush couldn't possibly touch before we go to the cost of
/// cloning the asset bytes and running the tool. Coordinates are
/// already in the terrain's local frame.
fn tile_overlaps_brush(
    coord: UVec2,
    tile_world_size: f32,
    local_x: f32,
    local_z: f32,
    brush_radius: f32,
) -> bool {
    if tile_world_size <= 0.0 || !tile_world_size.is_finite() {
        return false;
    }
    let x0 = coord.x as f32 * tile_world_size;
    let y0 = coord.y as f32 * tile_world_size;
    let x1 = x0 + tile_world_size;
    let y1 = y0 + tile_world_size;
    // Closest point on the tile rect to the brush centre.
    let cx = local_x.clamp(x0, x1);
    let cz = local_z.clamp(y0, y1);
    let dx = local_x - cx;
    let dz = local_z - cz;
    dx * dx + dz * dz <= brush_radius * brush_radius
}

struct TileEditCandidate {
    child: acacia_core::Entity,
    coord: UVec2,
    handle: acacia_loader::Handle<acacia_terrain::TerrainTileData>,
}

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
            heightmap_mips: Vec::new(),
            splatmaps: Vec::new(),
            hole_mask: HoleMask::new(4),
            detail_density: Vec::new(),
            // `normal_map` is the precomputed-normals chunk added in
            // commit 48bc0a3d; left empty here so the test exercises
            // the fragment-shader fallback path.
            normal_map: Vec::new(),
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
                    mip_streaming: true,
                    auto_save: false,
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
                pending_collider_rebuild: false,
                target_mip: 0,
                scripted: false,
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

    fn sample_height_value(
        entity: FfiEntity,
        world_x: f32,
        world_z: f32,
    ) -> Result<f32, StatusCode> {
        let mut height = f32::NAN;
        let status =
            unsafe { acacia_terrain_try_sample_height(entity, world_x, world_z, &mut height) };
        match status {
            StatusCode::Ok => Ok(height),
            other => Err(other),
        }
    }

    #[test]
    fn sample_height_returns_error_for_dead_entity() {
        let mut world = World::new();
        register_components(&mut world);
        // Use an obviously-invalid entity (raw bits = 0).
        let _guard = ScopedWorld::new(&mut world);
        let entity = FfiEntity::from(Entity::new(99_999, 1));
        assert_eq!(
            sample_height_value(entity, 0.0, 0.0),
            Err(StatusCode::EntityDead),
        );
    }

    #[test]
    fn sample_height_returns_error_without_terrain_component() {
        let mut world = World::new();
        register_components(&mut world);
        let bare_entity = world.spawn();
        let _guard = ScopedWorld::new(&mut world);
        let entity = FfiEntity::from(bare_entity);
        assert_eq!(
            sample_height_value(entity, 0.0, 0.0),
            Err(StatusCode::ComponentNotFound),
        );
    }

    #[test]
    fn sample_height_returns_midpoint_for_flat_loaded_tile() {
        let mut world = World::new();
        register_components(&mut world);
        let terrain_entity = spawn_terrain(&mut world);
        spawn_active_tile(&mut world, terrain_entity);
        let _guard = ScopedWorld::new(&mut world);
        let entity = FfiEntity::from(terrain_entity);
        let result = sample_height_value(entity, 2.0, 2.0).unwrap();
        // The flat-tile fixture has every texel at value 32_768 /
        // 65_535 ~= 0.5. With height_range (0, 100) the world
        // height is ~50. Allow a few centimetres of bilinear
        // floating-point slop.
        assert!((result - 50.0).abs() < 0.1, "expected ~50, got {result}");
    }

    #[test]
    fn sample_height_out_of_bounds_returns_error() {
        let mut world = World::new();
        register_components(&mut world);
        let terrain_entity = spawn_terrain(&mut world);
        spawn_active_tile(&mut world, terrain_entity);
        let _guard = ScopedWorld::new(&mut world);
        let entity = FfiEntity::from(terrain_entity);
        // X past the grid's 4-metre extent.
        assert_eq!(
            sample_height_value(entity, 999.0, 0.0),
            Err(StatusCode::InvalidArgument),
        );
    }

    #[test]
    fn try_sample_height_returns_status_without_sentinel() {
        let mut world = World::new();
        register_components(&mut world);
        let terrain_entity = spawn_terrain(&mut world);
        spawn_active_tile(&mut world, terrain_entity);
        let _guard = ScopedWorld::new(&mut world);
        let entity = FfiEntity::from(terrain_entity);
        let mut height = -1.0_f32;

        let status = unsafe { acacia_terrain_try_sample_height(entity, 2.0, 2.0, &mut height) };
        assert_eq!(status, StatusCode::Ok);
        assert!(
            (height - 50.0).abs() < 0.1,
            "expected explicit height ~50, got {height}",
        );

        let status = unsafe { acacia_terrain_try_sample_height(entity, 999.0, 0.0, &mut height) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert!(
            (height - 50.0).abs() < 0.1,
            "failed probe must not overwrite the previous explicit height: {height}",
        );
    }

    #[test]
    fn try_sample_height_rejects_invalid_native_shape() {
        let mut world = World::new();
        register_components(&mut world);
        let bare_entity = world.spawn();
        let _guard = ScopedWorld::new(&mut world);
        let entity = FfiEntity::from(bare_entity);
        let mut height = 0.0_f32;

        let status = unsafe { acacia_terrain_try_sample_height(entity, 0.0, 0.0, &mut height) };
        assert_eq!(status, StatusCode::ComponentNotFound);

        let status =
            unsafe { acacia_terrain_try_sample_height(entity, f32::NAN, 0.0, &mut height) };
        assert_eq!(status, StatusCode::InvalidArgument);

        let status =
            unsafe { acacia_terrain_try_sample_height(entity, 0.0, 0.0, std::ptr::null_mut()) };
        assert_eq!(status, StatusCode::InvalidArgument);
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
                    mip_streaming: true,
                    auto_save: false,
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
        let in_bounds = sample_height_value(entity, 102.0, 52.0).unwrap();
        assert!(
            (in_bounds - 50.0).abs() < 0.1,
            "expected ~50, got {in_bounds}",
        );
        // Out-of-bounds at world (2, 2) -> terrain-local (-98, -48) ->
        // invalid because the sampler rejects negative local coords.
        assert_eq!(
            sample_height_value(entity, 2.0, 2.0),
            Err(StatusCode::InvalidArgument),
        );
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
    fn sample_normal_returns_error_without_fallback_for_invalid_probe() {
        let mut world = World::new();
        register_components(&mut world);
        let bare = world.spawn();
        let _guard = ScopedWorld::new(&mut world);
        let entity = FfiEntity::from(bare);
        let mut nx = 99.0_f32;
        let mut ny = 99.0_f32;
        let mut nz = 99.0_f32;
        let status = unsafe {
            acacia_terrain_sample_normal(
                entity,
                0.0,
                0.0,
                &mut nx as *mut f32,
                &mut ny as *mut f32,
                &mut nz as *mut f32,
            )
        };
        assert_eq!(status, StatusCode::ComponentNotFound);
        assert_eq!((nx, ny, nz), (99.0, 99.0, 99.0));
    }

    #[test]
    fn sample_splat_returns_zero_count_for_layerless_terrain() {
        // The fixture has zero layers, so a probe (max_weights == 0)
        // should report 0 layers — NOT the worst-case 16 — so C# can
        // size its output buffer to the actual layer count.
        let mut world = World::new();
        register_components(&mut world);
        let terrain_entity = spawn_terrain(&mut world);
        spawn_active_tile(&mut world, terrain_entity);
        let _guard = ScopedWorld::new(&mut world);
        let entity = FfiEntity::from(terrain_entity);
        let n = unsafe { acacia_terrain_sample_splat(entity, 2.0, 2.0, std::ptr::null_mut(), 0) };
        assert_eq!(n, 0);
    }

    #[test]
    fn sample_splat_returns_error_for_invalid_probe() {
        let mut world = World::new();
        register_components(&mut world);
        let terrain_entity = spawn_terrain(&mut world);
        spawn_active_tile(&mut world, terrain_entity);
        let _guard = ScopedWorld::new(&mut world);
        let entity = FfiEntity::from(terrain_entity);
        let mut buf = [0.5_f32; 16];
        let n = unsafe { acacia_terrain_sample_splat(entity, 999.0, 0.0, buf.as_mut_ptr(), 16) };
        assert_eq!(n, -1);
        for w in buf {
            assert_eq!(w, 0.5);
        }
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

    // -----------------------------------------------------------------
    // Authoring (write-side) FFI tests
    // -----------------------------------------------------------------

    /// Larger terrain fixture for editor tests: a single 17x17 tile
    /// spanning 64 m. The 4x4 fixture used by the read-side tests is
    /// too coarse for the sculpt tools — at radius 4 m and a ~1.3 m
    /// texel pitch, the brush rect collapses to fewer than a handful
    /// of texels, hiding effects in rounding error.
    fn editor_terrain_data() -> TerrainData {
        TerrainData {
            grid_size: UVec2::new(1, 1),
            tile_world_size: 64.0,
            height_range: (0.0, 100.0),
            heightmap_resolution: 17,
            heightmap_format: HeightmapFormat::R16Unorm,
            splatmap_resolution: 17,
            layers: Vec::new(),
            collision_resolution: 0,
            friction: 1.0,
            restitution: 0.0,
            collision_groups_membership: u32::MAX,
            collision_groups_filter: u32::MAX,
            tile_path_prefix: String::new(),
        }
    }

    fn editor_flat_tile() -> TerrainTileData {
        // 17x17 R16Unorm, all texels at midpoint (raw 0x8000 ->
        // height 50.0 with the (0, 100) range).
        let count = 17 * 17;
        let mut bytes = Vec::with_capacity(count * 2);
        for _ in 0..count {
            bytes.extend_from_slice(&0x8000u16.to_le_bytes());
        }
        TerrainTileData {
            coord: UVec2::ZERO,
            heightmap: bytes,
            heightmap_mips: Vec::new(),
            // One RGBA8 splatmap (covers layers 0..3). Initial
            // weights: (255, 0, 0, 0) so paint-into-channel-1 has
            // weight to move out of channel 0.
            splatmaps: vec![{
                let mut s = Vec::with_capacity(count * 4);
                for _ in 0..count {
                    s.extend_from_slice(&[255, 0, 0, 0]);
                }
                s
            }],
            hole_mask: HoleMask::new(17),
            detail_density: Vec::new(),
            // Precomputed-normals chunk left empty so the fragment
            // shader falls back to the central-difference gradient.
            normal_map: Vec::new(),
        }
    }

    fn spawn_editor_terrain(world: &mut World) -> (Entity, Handle<TerrainTileData>) {
        spawn_editor_terrain_at(world, glam::Vec2::ZERO)
    }

    fn spawn_editor_terrain_at(
        world: &mut World,
        world_origin_xz: glam::Vec2,
    ) -> (Entity, Handle<TerrainTileData>) {
        let data_handle = Handle::<TerrainData>::new(AssetId::new());
        data_handle.set_loading();
        data_handle.set_loaded(editor_terrain_data());
        let terrain_entity = world.spawn();
        world.add_component(
            terrain_entity,
            Terrain {
                terrain_data: data_handle,
                grid_size: UVec2::new(1, 1),
                tile_world_size: 64.0,
                world_origin_xz,
                streaming_config: StreamingConfig {
                    load_distance: 1_000.0,
                    hysteresis_margin: 100.0,
                    memory_budget_mb: 0,
                    max_concurrent_loads: 0,
                    mip_streaming: true,
                    auto_save: false,
                },
                clipmap_levels: 6,
                clipmap_base_resolution: 64,
                collision_resolution: 0,
            },
        );
        let child = world.spawn();
        let tile_handle = Handle::<TerrainTileData>::new(AssetId::new());
        tile_handle.set_loading();
        tile_handle.set_loaded(editor_flat_tile());
        let tile_handle_for_test = tile_handle.clone();
        world.add_component(
            child,
            TerrainTile {
                coord: UVec2::ZERO,
                state: TileState::Active,
                tile_data: Some(tile_handle),
                dirty_region: None,
                pending_collider_rebuild: false,
                target_mip: 0,
                scripted: false,
            },
        );
        world.add_component(child, Parent(terrain_entity));
        world.add_component(terrain_entity, Children(vec![child].into()));
        (terrain_entity, tile_handle_for_test)
    }

    /// Sculpt a single absolute-height step at the tile centre,
    /// then sample the height at the same point and assert the
    /// returned value moved toward the target. The flatten path
    /// blends at full strength so one step should land on the
    /// target within bilinear rounding slop.
    #[test]
    fn set_height_modifies_terrain() {
        let mut world = World::new();
        register_components(&mut world);
        let (terrain_entity, _) = spawn_editor_terrain(&mut world);
        let _guard = ScopedWorld::new(&mut world);
        let entity = FfiEntity::from(terrain_entity);
        // Sample first — should be midpoint (~50).
        let before = sample_height_value(entity, 32.0, 32.0).unwrap();
        assert!((before - 50.0).abs() < 0.1, "baseline midpoint: {before}");
        // Drive the centre toward 10.0 with a wide brush.
        let status = acacia_terrain_editor_set_height(entity, 32.0, 32.0, 32.0, 10.0, 0.0);
        assert_eq!(status, StatusCode::Ok);
        let after = sample_height_value(entity, 32.0, 32.0).unwrap();
        assert!(
            after < before - 10.0,
            "set_height should drive centre down: before={before}, after={after}",
        );
        assert!(
            (after - 10.0).abs() < 1.5,
            "set_height should hit target within bilinear slop: {after}",
        );
    }

    #[test]
    fn set_height_respects_terrain_world_origin() {
        let mut world = World::new();
        register_components(&mut world);
        let (terrain_entity, _) = spawn_editor_terrain_at(&mut world, glam::Vec2::new(100.0, 50.0));
        let _guard = ScopedWorld::new(&mut world);
        let entity = FfiEntity::from(terrain_entity);

        let before = sample_height_value(entity, 132.0, 82.0).unwrap();
        assert!(
            (before - 50.0).abs() < 0.1,
            "baseline midpoint at world-origin offset: {before}",
        );

        let status = acacia_terrain_editor_set_height(entity, 132.0, 82.0, 32.0, 10.0, 0.0);
        assert_eq!(status, StatusCode::Ok);

        let after = sample_height_value(entity, 132.0, 82.0).unwrap();
        assert!(
            (after - 10.0).abs() < 1.5,
            "set_height should edit the world-offset terrain centre: {after}",
        );
        assert_eq!(
            sample_height_value(entity, 32.0, 32.0),
            Err(StatusCode::InvalidArgument),
        );
    }

    /// Two AddHeight strokes of equal sign should produce a strictly
    /// larger delta than one. The exact integer-byte slop is hard to
    /// pin down (R16Unorm rounds), so we just assert monotone progress.
    #[test]
    fn add_height_accumulates() {
        let mut world = World::new();
        register_components(&mut world);
        let (terrain_entity, _) = spawn_editor_terrain(&mut world);
        let _guard = ScopedWorld::new(&mut world);
        let entity = FfiEntity::from(terrain_entity);
        let baseline = sample_height_value(entity, 32.0, 32.0).unwrap();
        let status = acacia_terrain_editor_add_height(entity, 32.0, 32.0, 32.0, 5.0, 0.0);
        assert_eq!(status, StatusCode::Ok);
        let after_one = sample_height_value(entity, 32.0, 32.0).unwrap();
        assert!(
            after_one > baseline + 4.0,
            "first add should raise ~5m: baseline={baseline}, after_one={after_one}",
        );
        let status = acacia_terrain_editor_add_height(entity, 32.0, 32.0, 32.0, 5.0, 0.0);
        assert_eq!(status, StatusCode::Ok);
        let after_two = sample_height_value(entity, 32.0, 32.0).unwrap();
        assert!(
            after_two > after_one + 4.0,
            "second add should accumulate ~5m more: after_one={after_one}, after_two={after_two}",
        );
    }

    /// Paint into channel 1 (layer index 1) and verify the splatmap
    /// sampled at the brush centre reports non-zero weight for that
    /// layer. The fixture starts with weight (255, 0, 0, 0) so any
    /// gain into channel 1 is unambiguously caused by Paint.
    #[test]
    fn paint_modifies_splatmap() {
        // Splatmap sampling requires a layer count to even
        // populate the response, so add 4 dummy layers to the
        // fixture's `TerrainData` before checking.
        let mut world = World::new();
        register_components(&mut world);
        // Spawn with the editor fixture, then patch the
        // `TerrainData` asset to include 4 layers so the splat FFI
        // reports a non-zero layer count.
        let (terrain_entity, _) = spawn_editor_terrain(&mut world);
        let terrain = world
            .get_component::<Terrain>(terrain_entity)
            .cloned()
            .unwrap();
        let mut data = (*terrain.terrain_data.get().unwrap()).clone();
        // 4 dummy layers — names / albedos don't matter for the
        // splat sample, only the layer count.
        for i in 0..4 {
            data.layers.push(acacia_terrain::TerrainLayer::new(
                format!("L{i}"),
                acacia_loader::Handle::<acacia_image::Image>::new(AssetId::new()),
                glam::Vec2::ONE,
            ));
        }
        terrain.terrain_data.reload_with(data);
        let _guard = ScopedWorld::new(&mut world);
        let entity = FfiEntity::from(terrain_entity);
        // Paint layer 1 (R channel idx 1) at full strength.
        let status = acacia_terrain_editor_paint(entity, 32.0, 32.0, 32.0, 1, 1.0, 0.0);
        assert_eq!(status, StatusCode::Ok);
        // Sample weights — layer 1 should now have non-zero weight,
        // layer 0 should have less than its starting full weight.
        let mut weights = [0.0_f32; 4];
        let n = unsafe { acacia_terrain_sample_splat(entity, 32.0, 32.0, weights.as_mut_ptr(), 4) };
        assert_eq!(n, 4, "expected 4 weights");
        assert!(
            weights[1] > 0.1,
            "layer 1 should have gained weight: {weights:?}",
        );
        assert!(
            weights[0] < 0.95,
            "layer 0 should have lost weight: {weights:?}",
        );
    }

    /// Punch a hole at the brush centre and confirm `is_hole`
    /// returns 1 at the same world position.
    #[test]
    fn set_hole_punches_terrain() {
        let mut world = World::new();
        register_components(&mut world);
        let (terrain_entity, _) = spawn_editor_terrain(&mut world);
        let _guard = ScopedWorld::new(&mut world);
        let entity = FfiEntity::from(terrain_entity);
        // Pre-condition: solid terrain.
        let before = acacia_terrain_is_hole(entity, 32.0, 32.0);
        assert_eq!(before, 0, "should be solid before punch");
        let status = acacia_terrain_editor_set_hole(entity, 32.0, 32.0, 16.0, 1);
        assert_eq!(status, StatusCode::Ok);
        let after = acacia_terrain_is_hole(entity, 32.0, 32.0);
        assert_eq!(after, 1, "should report hole after punch");
        // Clearing the hole returns the vertex to "solid".
        let status = acacia_terrain_editor_set_hole(entity, 32.0, 32.0, 16.0, 0);
        assert_eq!(status, StatusCode::Ok);
        let cleared = acacia_terrain_is_hole(entity, 32.0, 32.0);
        assert_eq!(cleared, 0, "should be solid again after clear");
    }

    /// Dead entity must yield `EntityDead` without touching any tile
    /// asset (smoke test that the early-out fires before the world
    /// walk).
    #[test]
    fn editor_dead_entity_returns_entity_dead() {
        let mut world = World::new();
        register_components(&mut world);
        let _guard = ScopedWorld::new(&mut world);
        let entity = FfiEntity::from(Entity::new(99_999, 1));
        let status = acacia_terrain_editor_set_height(entity, 0.0, 0.0, 4.0, 50.0, 0.0);
        assert_eq!(status, StatusCode::EntityDead);
    }

    /// Marking dirty: after a stroke step, the parent tile component's
    /// `dirty_region` should be non-`None` so the upload system picks
    /// the change up.
    #[test]
    fn editor_marks_tile_dirty() {
        let mut world = World::new();
        register_components(&mut world);
        let (terrain_entity, _) = spawn_editor_terrain(&mut world);
        // Pre-condition: no dirty region.
        let child = world.get_component::<Children>(terrain_entity).unwrap().0[0];
        assert!(world
            .get_component::<TerrainTile>(child)
            .unwrap()
            .dirty_region
            .is_none());
        {
            let _guard = ScopedWorld::new(&mut world);
            let entity = FfiEntity::from(terrain_entity);
            let status = acacia_terrain_editor_add_height(entity, 32.0, 32.0, 16.0, 5.0, 0.0);
            assert_eq!(status, StatusCode::Ok);
        }
        // Post-condition: dirty_region populated.
        assert!(
            world
                .get_component::<TerrainTile>(child)
                .unwrap()
                .dirty_region
                .is_some(),
            "stroke should mark tile dirty",
        );
    }

    /// Non-finite or non-positive brush radius is rejected before
    /// any tile is touched.
    #[test]
    fn editor_rejects_invalid_brush_radius() {
        let mut world = World::new();
        register_components(&mut world);
        let (terrain_entity, _) = spawn_editor_terrain(&mut world);
        let _guard = ScopedWorld::new(&mut world);
        let entity = FfiEntity::from(terrain_entity);
        let status = acacia_terrain_editor_set_height(entity, 0.0, 0.0, 0.0, 50.0, 0.0);
        assert_eq!(status, StatusCode::InvalidArgument);
        let status = acacia_terrain_editor_set_height(entity, 0.0, 0.0, f32::NAN, 50.0, 0.0);
        assert_eq!(status, StatusCode::InvalidArgument);
        let status = acacia_terrain_editor_set_height(entity, 0.0, 0.0, -1.0, 50.0, 0.0);
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    /// `layer_index` past `MAX_LAYERS` must be rejected up front: the
    /// terrain backing store is 4 splatmap chunks x 4 RGBA channels,
    /// so indices 16+ can never resolve to a real splat channel. Pre-
    /// fix this returned `Ok` because the underlying `PaintTool`
    /// silently no-op'd, masking the bug from C# callers.
    #[test]
    fn paint_rejects_layer_index_past_max() {
        let mut world = World::new();
        register_components(&mut world);
        let (terrain_entity, _) = spawn_editor_terrain(&mut world);
        let _guard = ScopedWorld::new(&mut world);
        let entity = FfiEntity::from(terrain_entity);
        // MAX_LAYERS = 16; index 17 is unambiguously past the cap.
        let status = acacia_terrain_editor_paint(entity, 32.0, 32.0, 32.0, 17, 1.0, 0.0);
        assert_eq!(status, StatusCode::InvalidArgument);
        // The boundary case (index == MAX_LAYERS) is also rejected.
        let status =
            acacia_terrain_editor_paint(entity, 32.0, 32.0, 32.0, MAX_LAYERS as i32, 1.0, 0.0);
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    /// The largest valid `layer_index` (`MAX_LAYERS - 1`) must pass
    /// validation. The PaintTool itself silently no-ops here because
    /// the fixture only has one splatmap chunk (covers layers 0..3),
    /// but the FFI return value should still be `Ok` — the caller is
    /// asking for a real channel index, just not one this tile
    /// happens to back.
    #[test]
    fn paint_accepts_layer_index_15() {
        let mut world = World::new();
        register_components(&mut world);
        let (terrain_entity, _) = spawn_editor_terrain(&mut world);
        let _guard = ScopedWorld::new(&mut world);
        let entity = FfiEntity::from(terrain_entity);
        let status = acacia_terrain_editor_paint(
            entity,
            32.0,
            32.0,
            32.0,
            (MAX_LAYERS - 1) as i32,
            1.0,
            0.0,
        );
        assert_eq!(status, StatusCode::Ok);
    }

    // -----------------------------------------------------------------
    // Terrain tile content API (CreateTile / UpdateTile / WriteHeights /
    // ReadHeights / ReleaseTile / GetTileState)
    // -----------------------------------------------------------------

    /// 1x1-grid, `resolution`x`resolution` terrain in `format` with an
    /// empty cell (no tile entity yet). Returns the parent entity.
    fn spawn_empty_terrain(world: &mut World, format: HeightmapFormat, resolution: u32) -> Entity {
        let data = TerrainData {
            grid_size: UVec2::new(1, 1),
            tile_world_size: 4.0,
            height_range: (0.0, 100.0),
            heightmap_resolution: resolution,
            heightmap_format: format,
            splatmap_resolution: resolution,
            layers: Vec::new(),
            collision_resolution: 0,
            friction: 1.0,
            restitution: 0.0,
            collision_groups_membership: u32::MAX,
            collision_groups_filter: u32::MAX,
            tile_path_prefix: String::new(),
        };
        let data_handle = Handle::<TerrainData>::new(AssetId::new());
        data_handle.set_loading();
        data_handle.set_loaded(data);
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
                    mip_streaming: true,
                    auto_save: false,
                },
                clipmap_levels: 6,
                clipmap_base_resolution: 64,
                collision_resolution: 0,
            },
        );
        terrain_entity
    }

    /// A ramp of distinct world heights, `resolution^2` row-major, so
    /// round-trips that silently collapse rows/cols are caught.
    fn ramp_heights(resolution: u32, scale: f32) -> Vec<f32> {
        let n = (resolution * resolution) as usize;
        (0..n).map(|i| (i as f32) * scale).collect()
    }

    /// Look up the single child tile of `terrain_entity` (panics if
    /// absent) and return its (state, scripted, dirty_region) snapshot.
    fn tile_snapshot(
        world: &World,
        terrain_entity: Entity,
    ) -> (TileState, bool, Option<TexelRect>) {
        let child = world
            .get_component::<Children>(terrain_entity)
            .and_then(|c| c.0.first().copied())
            .expect("tile child");
        let tile = world.get_component::<TerrainTile>(child).expect("tile");
        (tile.state, tile.scripted, tile.dirty_region)
    }

    #[test]
    fn create_tile_fills_empty_cell_and_marks_active_scripted() {
        let res = 4u32;
        let mut world = World::new();
        register_components(&mut world);
        let terrain_entity = spawn_empty_terrain(&mut world, HeightmapFormat::R16Unorm, res);
        let guard = ScopedWorld::new(&mut world);
        let entity = FfiEntity::from(terrain_entity);

        let heights = ramp_heights(res, 1.0);
        let status = unsafe {
            acacia_terrain_create_tile(
                entity,
                0,
                0,
                heights.as_ptr(),
                heights.len() as u32,
                std::ptr::null(),
                0,
                std::ptr::null(),
                0,
            )
        };
        assert_eq!(status, StatusCode::Ok);

        // Release the FFI world borrow before inspecting the world.
        drop(guard);
        let (state, scripted, dirty) = tile_snapshot(&world, terrain_entity);
        assert_eq!(state, TileState::Active, "created tile must be Active");
        assert!(scripted, "created tile must be marked scripted");
        assert_eq!(
            dirty,
            Some(TexelRect::full(res)),
            "whole-tile dirty region drives the first upload",
        );
    }

    #[test]
    fn create_tile_on_occupied_cell_is_already_exists() {
        let res = 4u32;
        let mut world = World::new();
        register_components(&mut world);
        let terrain_entity = spawn_terrain(&mut world);
        spawn_active_tile(&mut world, terrain_entity); // occupy cell (0,0)
        let _guard = ScopedWorld::new(&mut world);
        let entity = FfiEntity::from(terrain_entity);

        let heights = ramp_heights(res, 1.0);
        let status = unsafe {
            acacia_terrain_create_tile(
                entity,
                0,
                0,
                heights.as_ptr(),
                heights.len() as u32,
                std::ptr::null(),
                0,
                std::ptr::null(),
                0,
            )
        };
        assert_eq!(status, StatusCode::AlreadyExists);
    }

    #[test]
    fn create_tile_rejects_out_of_grid_and_short_heights() {
        let res = 4u32;
        let mut world = World::new();
        register_components(&mut world);
        let terrain_entity = spawn_empty_terrain(&mut world, HeightmapFormat::R16Unorm, res);
        let _guard = ScopedWorld::new(&mut world);
        let entity = FfiEntity::from(terrain_entity);
        let heights = ramp_heights(res, 1.0);

        // Coordinate outside the 1x1 grid.
        let oob = unsafe {
            acacia_terrain_create_tile(
                entity,
                5,
                0,
                heights.as_ptr(),
                heights.len() as u32,
                std::ptr::null(),
                0,
                std::ptr::null(),
                0,
            )
        };
        assert_eq!(oob, StatusCode::InvalidArgument);

        // Heights too short for resolution^2.
        let short = unsafe {
            acacia_terrain_create_tile(
                entity,
                0,
                0,
                heights.as_ptr(),
                (heights.len() - 1) as u32,
                std::ptr::null(),
                0,
                std::ptr::null(),
                0,
            )
        };
        assert_eq!(short, StatusCode::InvalidArgument);
    }

    #[test]
    fn create_tile_rejects_mismatched_optional_channels() {
        let res = 4u32;
        let mut world = World::new();
        register_components(&mut world);
        let terrain_entity = spawn_empty_terrain(&mut world, HeightmapFormat::R16Unorm, res);
        let _guard = ScopedWorld::new(&mut world);
        let entity = FfiEntity::from(terrain_entity);
        let heights = ramp_heights(res, 1.0);

        // Splats present but wrong length (not the RGBA8 splat blob).
        let bad_splats = [0u8; 3];
        let status = unsafe {
            acacia_terrain_create_tile(
                entity,
                0,
                0,
                heights.as_ptr(),
                heights.len() as u32,
                bad_splats.as_ptr(),
                bad_splats.len() as u32,
                std::ptr::null(),
                0,
            )
        };
        assert_eq!(status, StatusCode::InvalidArgument);

        // Holes present but wrong length.
        let bad_holes = [0u8; 3];
        let status = unsafe {
            acacia_terrain_create_tile(
                entity,
                0,
                0,
                heights.as_ptr(),
                heights.len() as u32,
                std::ptr::null(),
                0,
                bad_holes.as_ptr(),
                bad_holes.len() as u32,
            )
        };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    /// Round-trip: create a tile from a ramp, read the whole region
    /// back, and assert every texel survives the encode/decode for both
    /// heightmap formats.
    #[test]
    fn create_then_read_heights_round_trips_both_formats() {
        for format in [HeightmapFormat::R16Unorm, HeightmapFormat::R32Float] {
            let res = 4u32;
            let mut world = World::new();
            register_components(&mut world);
            let terrain_entity = spawn_empty_terrain(&mut world, format, res);
            let _guard = ScopedWorld::new(&mut world);
            let entity = FfiEntity::from(terrain_entity);

            // Heights inside the (0, 100) range so R16Unorm quantisation
            // stays small.
            let heights: Vec<f32> = (0..(res * res)).map(|i| i as f32 * 5.0).collect();
            let status = unsafe {
                acacia_terrain_create_tile(
                    entity,
                    0,
                    0,
                    heights.as_ptr(),
                    heights.len() as u32,
                    std::ptr::null(),
                    0,
                    std::ptr::null(),
                    0,
                )
            };
            assert_eq!(status, StatusCode::Ok, "create failed for {format:?}");

            let mut out = vec![0.0f32; (res * res) as usize];
            let status = unsafe {
                acacia_terrain_read_heights(
                    entity,
                    0,
                    0,
                    0,
                    0,
                    res,
                    res,
                    out.as_mut_ptr(),
                    out.len() as u32,
                )
            };
            assert_eq!(status, StatusCode::Ok, "read failed for {format:?}");

            // R16Unorm quantises to 1/65535 of the 100-unit range
            // (~1.5e-3); R32Float is exact.
            let tol = match format {
                HeightmapFormat::R16Unorm => 0.01,
                HeightmapFormat::R32Float => 0.0,
            };
            for (i, (got, want)) in out.iter().zip(heights.iter()).enumerate() {
                assert!(
                    (got - want).abs() <= tol,
                    "texel {i} mismatch for {format:?}: got {got}, want {want}",
                );
            }
        }
    }

    #[test]
    fn write_heights_marks_only_the_written_region_dirty() {
        let res = 8u32;
        let mut world = World::new();
        register_components(&mut world);
        let terrain_entity = spawn_empty_terrain(&mut world, HeightmapFormat::R32Float, res);
        let guard = ScopedWorld::new(&mut world);
        let entity = FfiEntity::from(terrain_entity);

        let heights = ramp_heights(res, 1.0);
        unsafe {
            acacia_terrain_create_tile(
                entity,
                0,
                0,
                heights.as_ptr(),
                heights.len() as u32,
                std::ptr::null(),
                0,
                std::ptr::null(),
                0,
            );
        }

        // Overwrite a 2x2 sub-rect at (1, 1) with a constant.
        let region_heights = [42.0f32; 4];
        let status = unsafe {
            acacia_terrain_write_heights(
                entity,
                0,
                0,
                1,
                1,
                2,
                2,
                region_heights.as_ptr(),
                region_heights.len() as u32,
            )
        };
        assert_eq!(status, StatusCode::Ok);

        // Read the 2x2 rect back through the FFI (still holding the
        // world borrow): every texel is 42.
        let mut out = vec![0.0f32; 4];
        let status = unsafe {
            acacia_terrain_read_heights(
                entity,
                0,
                0,
                1,
                1,
                2,
                2,
                out.as_mut_ptr(),
                out.len() as u32,
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert!(out.iter().all(|h| (*h - 42.0).abs() < 1e-4), "got {out:?}");

        // Release the world borrow, then inspect the dirty region. It is
        // the union of the create (full tile) and the 2x2 write, so the
        // written rect must be contained.
        drop(guard);
        let (_state, _scripted, dirty) = tile_snapshot(&world, terrain_entity);
        let dirty = dirty.expect("write must leave a dirty region");
        assert!(dirty.x <= 1 && dirty.y <= 1 && dirty.x_end() >= 3 && dirty.y_end() >= 3);
    }

    #[test]
    fn write_heights_rejects_region_outside_tile() {
        let res = 4u32;
        let mut world = World::new();
        register_components(&mut world);
        let terrain_entity = spawn_empty_terrain(&mut world, HeightmapFormat::R32Float, res);
        let _guard = ScopedWorld::new(&mut world);
        let entity = FfiEntity::from(terrain_entity);
        let heights = ramp_heights(res, 1.0);
        unsafe {
            acacia_terrain_create_tile(
                entity,
                0,
                0,
                heights.as_ptr(),
                heights.len() as u32,
                std::ptr::null(),
                0,
                std::ptr::null(),
                0,
            );
        }
        // Region (3,3)+2x2 spills past the 4x4 tile.
        let region_heights = [1.0f32; 4];
        let status = unsafe {
            acacia_terrain_write_heights(
                entity,
                0,
                0,
                3,
                3,
                2,
                2,
                region_heights.as_ptr(),
                region_heights.len() as u32,
            )
        };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn write_and_read_heights_require_resident_tile() {
        let res = 4u32;
        let mut world = World::new();
        register_components(&mut world);
        // Empty cell: no resident tile.
        let terrain_entity = spawn_empty_terrain(&mut world, HeightmapFormat::R32Float, res);
        let _guard = ScopedWorld::new(&mut world);
        let entity = FfiEntity::from(terrain_entity);

        let region_heights = [1.0f32; 4];
        let write = unsafe {
            acacia_terrain_write_heights(
                entity,
                0,
                0,
                0,
                0,
                2,
                2,
                region_heights.as_ptr(),
                region_heights.len() as u32,
            )
        };
        assert_eq!(write, StatusCode::InvalidHandle);

        let mut out = vec![0.0f32; 4];
        let read = unsafe {
            acacia_terrain_read_heights(
                entity,
                0,
                0,
                0,
                0,
                2,
                2,
                out.as_mut_ptr(),
                out.len() as u32,
            )
        };
        assert_eq!(read, StatusCode::InvalidHandle);
    }

    #[test]
    fn update_tile_replaces_resident_content() {
        let res = 4u32;
        let mut world = World::new();
        register_components(&mut world);
        let terrain_entity = spawn_empty_terrain(&mut world, HeightmapFormat::R32Float, res);
        let _guard = ScopedWorld::new(&mut world);
        let entity = FfiEntity::from(terrain_entity);

        let initial = ramp_heights(res, 1.0);
        unsafe {
            acacia_terrain_create_tile(
                entity,
                0,
                0,
                initial.as_ptr(),
                initial.len() as u32,
                std::ptr::null(),
                0,
                std::ptr::null(),
                0,
            );
        }

        let replacement = vec![7.0f32; (res * res) as usize];
        let status = unsafe {
            acacia_terrain_update_tile(
                entity,
                0,
                0,
                replacement.as_ptr(),
                replacement.len() as u32,
                std::ptr::null(),
                0,
                std::ptr::null(),
                0,
            )
        };
        assert_eq!(status, StatusCode::Ok);

        let mut out = vec![0.0f32; (res * res) as usize];
        unsafe {
            acacia_terrain_read_heights(
                entity,
                0,
                0,
                0,
                0,
                res,
                res,
                out.as_mut_ptr(),
                out.len() as u32,
            );
        }
        assert!(out.iter().all(|h| (*h - 7.0).abs() < 1e-4), "got {out:?}");
    }

    #[test]
    fn update_tile_on_empty_cell_is_invalid_handle() {
        let res = 4u32;
        let mut world = World::new();
        register_components(&mut world);
        let terrain_entity = spawn_empty_terrain(&mut world, HeightmapFormat::R32Float, res);
        let _guard = ScopedWorld::new(&mut world);
        let entity = FfiEntity::from(terrain_entity);
        let heights = ramp_heights(res, 1.0);
        let status = unsafe {
            acacia_terrain_update_tile(
                entity,
                0,
                0,
                heights.as_ptr(),
                heights.len() as u32,
                std::ptr::null(),
                0,
                std::ptr::null(),
                0,
            )
        };
        assert_eq!(status, StatusCode::InvalidHandle);
    }

    #[test]
    fn get_tile_state_reports_unloaded_then_active_then_unloaded() {
        let res = 4u32;
        let mut world = World::new();
        register_components(&mut world);
        let terrain_entity = spawn_empty_terrain(&mut world, HeightmapFormat::R32Float, res);
        let _guard = ScopedWorld::new(&mut world);
        let entity = FfiEntity::from(terrain_entity);

        let mut state = u32::MAX;
        let status = unsafe { acacia_terrain_get_tile_state(entity, 0, 0, &mut state) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(state, 0, "empty cell reports Unloaded");

        let heights = ramp_heights(res, 1.0);
        unsafe {
            acacia_terrain_create_tile(
                entity,
                0,
                0,
                heights.as_ptr(),
                heights.len() as u32,
                std::ptr::null(),
                0,
                std::ptr::null(),
                0,
            );
        }
        let status = unsafe { acacia_terrain_get_tile_state(entity, 0, 0, &mut state) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(state, 3, "created tile reports Active");

        let status = acacia_terrain_release_tile(entity, 0, 0);
        assert_eq!(status, StatusCode::Ok);
        let status = unsafe { acacia_terrain_get_tile_state(entity, 0, 0, &mut state) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(state, 0, "released tile reports Unloaded");
    }

    #[test]
    fn release_tile_only_evicts_scripted_tiles() {
        let mut world = World::new();
        register_components(&mut world);
        // spawn_active_tile seeds a non-scripted Active tile at (0,0).
        let terrain_entity = spawn_terrain(&mut world);
        spawn_active_tile(&mut world, terrain_entity);
        let guard = ScopedWorld::new(&mut world);
        let entity = FfiEntity::from(terrain_entity);

        let status = acacia_terrain_release_tile(entity, 0, 0);
        assert_eq!(
            status,
            StatusCode::InvalidHandle,
            "release must refuse to evict a streamed (non-scripted) tile",
        );

        // The streamed tile is untouched.
        drop(guard);
        let (state, scripted, _) = tile_snapshot(&world, terrain_entity);
        assert_eq!(state, TileState::Active);
        assert!(!scripted);
    }

    #[test]
    fn release_tile_on_empty_cell_is_invalid_handle() {
        let res = 4u32;
        let mut world = World::new();
        register_components(&mut world);
        let terrain_entity = spawn_empty_terrain(&mut world, HeightmapFormat::R32Float, res);
        let _guard = ScopedWorld::new(&mut world);
        let entity = FfiEntity::from(terrain_entity);
        let status = acacia_terrain_release_tile(entity, 0, 0);
        assert_eq!(status, StatusCode::InvalidHandle);
    }

    /// Determinism: encoding the same heights through `CreateTile`
    /// produces a byte-identical heightmap blob across independent runs,
    /// for both formats. The content path must be a pure function of the
    /// inputs (no timestamps, no allocation-address leakage, etc).
    #[test]
    fn create_tile_blob_is_byte_identical_across_runs() {
        for format in [HeightmapFormat::R16Unorm, HeightmapFormat::R32Float] {
            let res = 8u32;
            let heights: Vec<f32> = (0..(res * res)).map(|i| (i as f32) * 0.37 + 1.0).collect();

            let encode = || -> Vec<u8> {
                let mut world = World::new();
                register_components(&mut world);
                let terrain_entity = spawn_empty_terrain(&mut world, format, res);
                let guard = ScopedWorld::new(&mut world);
                let entity = FfiEntity::from(terrain_entity);
                let status = unsafe {
                    acacia_terrain_create_tile(
                        entity,
                        0,
                        0,
                        heights.as_ptr(),
                        heights.len() as u32,
                        std::ptr::null(),
                        0,
                        std::ptr::null(),
                        0,
                    )
                };
                assert_eq!(status, StatusCode::Ok);
                // Release the FFI world borrow before reading components.
                drop(guard);
                let child = world
                    .get_component::<Children>(terrain_entity)
                    .and_then(|c| c.0.first().copied())
                    .unwrap();
                let handle = world
                    .get_component::<TerrainTile>(child)
                    .unwrap()
                    .tile_data
                    .clone()
                    .unwrap();
                handle.get().unwrap().heightmap.clone()
            };

            let first = encode();
            let second = encode();
            assert_eq!(
                first, second,
                "heightmap blob must be byte-identical for {format:?}",
            );
            // And it must match the shared sculpt-path encoder directly.
            let mut reference = vec![0u8; first.len()];
            write_heights_region(
                &mut reference,
                format,
                res,
                (0.0, 100.0),
                TexelRect::full(res),
                &heights,
            );
            assert_eq!(
                first, reference,
                "FFI blob must equal the shared encoder output for {format:?}",
            );
        }
    }
}
