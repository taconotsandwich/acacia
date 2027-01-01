//! Why the last settings or tile call failed, which C# reads to throw a
//! `Terrain3DException` or a `TerrainTileException`.

use core::cell::Cell;

use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_terrain::engine::terrain3d::terrain_3d_error_code;
use acacia_terrain::{Terrain3DError, TerrainTileError};

/// The code that stands for no error.
const NO_ERROR: u8 = u8::MAX;

thread_local! {
    static SETTINGS: Cell<u8> = const { Cell::new(NO_ERROR) };
    static TILE: Cell<u8> = const { Cell::new(NO_ERROR) };
}

/// Run a settings export, forgetting the error an earlier one failed with.
pub(crate) fn settings_call(call: impl FnOnce() -> StatusCode) -> StatusCode {
    SETTINGS.set(NO_ERROR);
    acacia_ffi_abi::guard(call)
}

/// Run a tile export, forgetting the error an earlier one failed with.
pub(crate) fn tile_call(call: impl FnOnce() -> StatusCode) -> StatusCode {
    TILE.set(NO_ERROR);
    acacia_ffi_abi::guard(call)
}

/// Keep `error` for [`acacia_terrain3d_last_error`] and give the status to return.
pub(crate) fn settings_status(error: &Terrain3DError) -> StatusCode {
    SETTINGS.set(terrain_3d_error_code(error));
    StatusCode::InvalidArgument
}

/// Keep why a tile call was refused for [`acacia_terrain3d_tile_last_error`] and
/// give the status to return.
pub(crate) fn tile_status(error: TerrainTileError) -> StatusCode {
    TILE.set(error as u8);
    set_last_error(&error.to_string());
    match error {
        TerrainTileError::NotTerrain => StatusCode::ComponentNotFound,
        TerrainTileError::OutsideGrid
        | TerrainTileError::DataNotLoaded
        | TerrainTileError::ResolutionOverflow
        | TerrainTileError::HeightsLength
        | TerrainTileError::NonFiniteHeight
        | TerrainTileError::SplatsLength
        | TerrainTileError::HolesLength => StatusCode::InvalidArgument,
        TerrainTileError::Occupied => StatusCode::AlreadyExists,
        TerrainTileError::NotResident | TerrainTileError::NoTile | TerrainTileError::NotScripted => {
            StatusCode::InvalidHandle
        }
        _ => StatusCode::InternalError,
    }
}

/// The `Terrain3DError` the last settings write on this thread failed with, or
/// 255 when it succeeded or failed for another reason. Reading it does not
/// clear it.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain3d_last_error() -> u8 {
    acacia_ffi_abi::guard_or(|| NO_ERROR, || SETTINGS.get())
}

/// The `TerrainTileError` the last tile call on this thread failed with, or 255
/// when it succeeded or failed for another reason. Reading it does not clear
/// it.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain3d_tile_last_error() -> u8 {
    acacia_ffi_abi::guard_or(|| NO_ERROR, || TILE.get())
}
