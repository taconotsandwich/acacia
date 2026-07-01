use acacia_ecs::hierarchy::Children;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::FfiEntity;
use acacia_scripting_core::StatusCode;
use acacia_terrain::authoring::write_heights_region;
use acacia_terrain::{
    sample_height_nearest, HeightmapFormat, HoleMask, Terrain, TerrainData, TerrainGpuStorage,
    TerrainTile, TerrainTileData, TexelRect, TileState,
};
use glam::UVec2;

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
