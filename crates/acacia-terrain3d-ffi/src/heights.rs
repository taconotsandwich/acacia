use super::common::{find_resident_tile, resolve_resident_tile_terrain};
use acacia_ffi_abi::{out_slice, slice};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::{FfiEntity, StatusCode, report};
use acacia_terrain::{TerrainTile, TerrainTileData, TexelRect, sample_height_nearest, write_heights_region};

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
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn acacia_terrain3d_write_heights(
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
    acacia_ffi_abi::guard(|| {
        let region = TexelRect::new(region_x, region_y, region_w, region_h);
        let Some(expected) = (region_w as usize).checked_mul(region_h as usize) else {
            set_last_error("terrain write_heights region area overflows");
            return StatusCode::InvalidArgument;
        };
        if region.is_empty() {
            set_last_error("terrain write_heights region must be non-empty");
            return StatusCode::InvalidArgument;
        }
        // SAFETY: C# passes `heights_ptr` readable for `heights_len` floats.
        let heights = match unsafe { slice(heights_ptr, heights_len) } {
            Ok(heights) => heights,
            Err(err) => return report("heights_ptr", err),
        };
        if heights.len() != expected {
            set_last_error("terrain write_heights expects region_w * region_h heights");
            return StatusCode::InvalidArgument;
        }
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
                acacia_terrain::engine::terrain3d::terrain_tile_data_heightmap_mut(&mut working),
                parts.format,
                parts.resolution,
                parts.height_range,
                region,
                heights,
            );
            if !acacia_loader::engine::handle_reload_with(&handle, working) {
                set_last_error("terrain write_heights reload raced a concurrent loader");
                return StatusCode::InternalError;
            }
            if let Some(mut tile_mut) = world.get_component_mut::<TerrainTile>(child) {
                tile_mut.mark_dirty(region);
            }
            StatusCode::Ok
        })
        .unwrap_or_else(|| {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        })
    })
}

/// Read a sub-rectangle of a resident tile's heightmap into
/// `out_heights_ptr` as world-space `f32`s, row-major. The tile at
/// `(x, y)` must be resident; the region must lie fully inside the
/// tile; `out_heights_len` must equal `region_w * region_h`.
///
/// Returns [`StatusCode::Ok`] on success. Status codes mirror
/// [`acacia_terrain3d_write_heights`].
///
/// # Safety
///
/// `out_heights_ptr` must point to `region_w * region_h` writable
/// `f32`s.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn acacia_terrain3d_read_heights(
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
    acacia_ffi_abi::guard(|| {
        let region = TexelRect::new(region_x, region_y, region_w, region_h);
        let Some(expected) = (region_w as usize).checked_mul(region_h as usize) else {
            set_last_error("terrain read_heights region area overflows");
            return StatusCode::InvalidArgument;
        };
        if region.is_empty() {
            set_last_error("terrain read_heights region must be non-empty");
            return StatusCode::InvalidArgument;
        }
        // SAFETY: C# passes `out_heights_ptr` writable for `out_heights_len`
        // floats.
        let out = match unsafe { out_slice(out_heights_ptr, out_heights_len) } {
            Ok(out) => out,
            Err(err) => return report("out_heights_ptr", err),
        };
        if out.len() != expected {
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
            for row in 0..region.height {
                for col in 0..region.width {
                    let idx = (row as usize) * (region.width as usize) + (col as usize);
                    out[idx].write(sample_height_nearest(
                        acacia_terrain::engine::terrain3d::terrain_tile_data_heightmap(&tile_data),
                        parts.format,
                        parts.resolution,
                        parts.height_range,
                        region.x + col,
                        region.y + row,
                    ));
                }
            }
            StatusCode::Ok
        })
        .unwrap_or_else(|| {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        })
    })
}
