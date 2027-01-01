use super::common::find_tile_child;
use crate::errors::{tile_call, tile_status};
use acacia_ffi_abi::{ArgError, slice};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::{FfiEntity, StatusCode, report};
use acacia_terrain::engine::terrain3d::{
    check_tile_cell_unlisted, check_tile_content, fill_script_tile, replace_tile_content,
};
use acacia_terrain::{Terrain3D, TerrainTile, TerrainTileContent, TerrainTileError};
use glam::UVec2;

/// Create a script-owned tile at grid cell `(x, y)`, filling it with the
/// caller-supplied content. The cell must be empty and not listed in
/// `TerrainData`; the new tile becomes immediately resident (`Active`) and
/// rendering/physics-eligible regardless of camera distance. Streaming and
/// `TerrainData` reloads never evict or remove script-created tiles; if a
/// reloaded `TerrainData` later lists this cell, the script's tile stays until
/// released with one warning.
///
/// `heights_ptr` is `resolution * resolution` world-space `f32` heights
/// in row-major order (required). `splats_ptr` is optional RGBA8 layer
/// weights at the splatmap resolution (`splats_len == 0` for the default
/// single full-weight base layer). `holes_ptr` is an optional
/// `resolution * resolution` array of hole flags in row-major order, one
/// byte a texel: 0 for ground, any other value for a hole (`holes_len == 0`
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
/// readable `u8`s (or be null when `holes_len == 0`).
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
    tile_call(|| {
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
/// `Active`). On a cell listed by `TerrainData`, this changes only the
/// running copy without modifying the asset on disk or the shared asset cache.
/// Parameters mirror [`acacia_terrain3d_create_tile`].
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
    tile_call(|| {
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

/// The exports borrow the three buffers up front and report a bad one before
/// touching the world; the content checks and the tile write are the
/// `engine::terrain3d` tile functions the Rust script calls run too.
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
    let heights = match heights {
        Ok(heights) => heights,
        Err(err) => return report("heights_ptr", err),
    };
    let splats = match splats {
        Ok(splats) => splats,
        Err(err) => return report("splats_ptr", err),
    };
    let holes: Vec<bool> = match holes {
        Ok(holes) => holes.iter().map(|flag| *flag != 0).collect(),
        Err(err) => return report("holes_ptr", err),
    };
    let content = TerrainTileContent::default()
        .with_heights(heights)
        .with_splats(splats)
        .with_holes(&holes);
    with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("terrain entity is dead");
            return StatusCode::EntityDead;
        }
        let coord = UVec2::new(x, y);
        let checked = {
            let Some(terrain) = world.get_component::<Terrain3D>(e) else {
                set_last_error("entity has no Terrain3D component");
                return StatusCode::ComponentNotFound;
            };
            let checked = check_tile_content(&terrain, coord, &content);
            match mode {
                WriteMode::Create => checked.and_then(|c| {
                    check_tile_cell_unlisted(&terrain, coord)?;
                    Ok(c)
                }),
                WriteMode::Update => checked,
            }
        };
        let written = checked.and_then(|checked| {
            let child = find_tile_child(world, e, coord);
            match mode {
                WriteMode::Create => {
                    let child = child.unwrap_or_else(|| {
                        let child = world.spawn();
                        world.add_component(child, TerrainTile::unloaded(coord));
                        world.set_parent(child, e);
                        child
                    });
                    let mut tile = world
                        .get_component_mut::<TerrainTile>(child)
                        .ok_or(TerrainTileError::NotSpawned)?;
                    fill_script_tile(&mut tile, checked)
                }
                WriteMode::Update => {
                    let mut tile = child
                        .and_then(|child| world.get_component_mut::<TerrainTile>(child))
                        .ok_or(TerrainTileError::NotResident)?;
                    replace_tile_content(&mut tile, checked)
                }
            }
        });
        match written {
            Ok(()) => StatusCode::Ok,
            Err(error) => tile_status(error),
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
