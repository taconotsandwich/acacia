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
use acacia_terrain::authoring::{
    BrushFalloff, BrushShape, FlattenTool, HoleAction, HoleTool, LowerTool, PaintTool, RaiseTool,
    SmoothTool, TerrainBrush, TerrainTool,
};
use acacia_terrain::{
    is_hole_at_world_xz, raycast_terrain, try_sample_normal_world_xz, try_sample_splat_world_xz,
    try_sample_terrain_height_world_xz, HoleMask, Terrain, TerrainTile, TexelRect, TileSampleData,
    TileSplatSample, TileState, MAX_LAYERS,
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

mod tile_content;

pub use tile_content::{
    acacia_terrain_create_tile, acacia_terrain_get_tile_state, acacia_terrain_read_heights,
    acacia_terrain_release_tile, acacia_terrain_update_tile, acacia_terrain_write_heights,
};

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
mod tests;
