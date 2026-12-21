use super::common::{ResidentTileTerrain, find_resident_tile, find_tile_child, resolve_resident_tile_terrain};
use acacia_ffi_abi::{ArgError, slice};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::{FfiEntity, StatusCode, report};
use acacia_terrain::{HoleMask, TerrainTile, TerrainTileData, TexelRect, TileState, write_heights_region};
use glam::UVec2;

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
/// `EntityDead` (entity dead), `ComponentNotFound` (no `Terrain3D`),
/// `InvalidArgument` (coord out of grid, null/short heights, mismatched
/// optional channel, or `TerrainData` not loaded), `AlreadyExists` (the
/// cell is already occupied -- no silent overwrite), `InternalError` (no
/// world pointer).
///
/// # Safety
///
/// `heights_ptr` must point to `heights_len` readable `f32`s.
/// `splats_ptr` must point to `splats_len` readable `u8`s (or be null
/// when `splats_len == 0`). `holes_ptr` must point to `holes_len`
/// readable `bool`s (or be null when `holes_len == 0`).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn acacia_terrain3d_create_tile(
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
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes each pointer readable for its length in elements;
        // an empty channel may be null.
        let (heights, splats, holes) = unsafe {
            (
                slice(heights_ptr, heights_len),
                slice(splats_ptr, splats_len),
                slice(holes_ptr, holes_len),
            )
        };
        write_tile_content(entity, x, y, heights, splats, holes, WriteMode::Create)
    })
}

/// Replace the entire content of an already-resident script-created or
/// streamed tile at `(x, y)`. The tile must be resident (`Loaded` or
/// `Active`). Parameters mirror [`acacia_terrain3d_create_tile`].
///
/// Returns [`StatusCode::Ok`] on success. Status codes:
/// `EntityDead`, `ComponentNotFound`, `InvalidArgument` (coord out of
/// grid, null/short heights, mismatched optional channel, or
/// `TerrainData` not loaded), `InvalidHandle` (the tile is not
/// resident), `InternalError` (no world pointer).
///
/// # Safety
///
/// See [`acacia_terrain3d_create_tile`].
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn acacia_terrain3d_update_tile(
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
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes each pointer readable for its length in elements;
        // an empty channel may be null.
        let (heights, splats, holes) = unsafe {
            (
                slice(heights_ptr, heights_len),
                slice(splats_ptr, splats_len),
                slice(holes_ptr, holes_len),
            )
        };
        write_tile_content(entity, x, y, heights, splats, holes, WriteMode::Update)
    })
}

/// The exports borrow the three buffers up front; a bad buffer is reported
/// only after the terrain checks, in the order the exports always used.
#[allow(clippy::too_many_arguments)]
fn write_tile_content(
    entity: FfiEntity,
    x: u32,
    y: u32,
    heights: Result<&[f32], ArgError>,
    splats: Result<&[u8], ArgError>,
    holes: Result<&[u8], ArgError>,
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
        let heights = match heights {
            Ok(heights) => heights,
            Err(err) => return report("heights_ptr", err),
        };
        if heights.len() != texels {
            set_last_error("terrain tile heights must be resolution * resolution values");
            return StatusCode::InvalidArgument;
        }
        if heights.iter().any(|h| !h.is_finite()) {
            set_last_error("terrain tile heights must be finite");
            return StatusCode::InvalidArgument;
        }

        let splats = match splats {
            Ok(splats) => splats,
            Err(err) => return report("splats_ptr", err),
        };
        let splatmaps: Vec<Vec<u8>> = if splats.is_empty() {
            Vec::new()
        } else {
            if splats.len() != acacia_terrain::engine::terrain3d::terrain_data_splatmap_blob_len(&data) {
                set_last_error("terrain tile splats must be empty or one RGBA8 splatmap at the splat resolution");
                return StatusCode::InvalidArgument;
            }
            vec![splats.to_vec()]
        };

        let holes = match holes {
            Ok(holes) => holes,
            Err(err) => return report("holes_ptr", err),
        };
        let mut hole_mask = HoleMask::new(resolution);
        if !holes.is_empty() {
            if holes.len() != texels {
                set_last_error("terrain tile holes must be empty or resolution * resolution flags");
                return StatusCode::InvalidArgument;
            }
            for (i, flag) in holes.iter().enumerate() {
                if *flag != 0 {
                    let hx = (i % resolution as usize) as u32;
                    let hy = (i / resolution as usize) as u32;
                    let _ = hole_mask.set_hole(hx, hy, true);
                }
            }
        }

        let mut heightmap = vec![0u8; acacia_terrain::engine::terrain3d::terrain_data_heightmap_blob_len(&data)];
        write_heights_region(
            &mut heightmap,
            format,
            resolution,
            height_range,
            TexelRect::full(resolution),
            heights,
        );

        let tile_data = acacia_terrain::engine::terrain3d::new_terrain_tile_data(
            acacia_terrain::engine::terrain3d::TerrainTileDataFields {
                coord,
                heightmap,
                heightmap_mips: Vec::new(),
                splatmaps,
                hole_mask,
                detail_density: Vec::new(),
                normal_map: Vec::new(),
            },
        );

        match mode {
            WriteMode::Create => {
                let existing = find_tile_child(world, e, coord);
                if let Some(child) = existing
                    && let Some(tile) = world.get_component::<TerrainTile>(child)
                    && tile.state != TileState::Unloaded
                {
                    set_last_error("terrain cell is already occupied");
                    return StatusCode::AlreadyExists;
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
                let handle = acacia_loader::Handle::<TerrainTileData>::new(acacia_core::AssetId::new());
                acacia_loader::engine::handle_set_loading(&handle);
                acacia_loader::engine::handle_set_loaded(&handle, tile_data);
                let Some(mut tile) = world.get_component::<TerrainTile>(child).map(|tile| tile.clone()) else {
                    set_last_error("terrain tile vanished during create");
                    return StatusCode::InternalError;
                };
                tile.state = TileState::Active;
                tile.tile_data = Some(handle);
                tile.dirty_region = Some(TexelRect::full(resolution));
                tile.pending_collider_rebuild = false;
                tile.pending_save = false;
                tile.scripted = true;
                tile.target_mip = 0;
                world.add_component(child, tile);
                StatusCode::Ok
            }
            WriteMode::Update => {
                let Some((child, handle)) = find_resident_tile(world, &terrain, entity, x, y) else {
                    set_last_error("terrain update_tile target tile is not resident");
                    return StatusCode::InvalidHandle;
                };
                if !acacia_loader::engine::handle_reload_with(&handle, tile_data) {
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

#[derive(Clone, Copy)]
enum WriteMode {
    Create,
    Update,
}
