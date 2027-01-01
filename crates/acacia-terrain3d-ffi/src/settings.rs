//! Script access to `Terrain3D`'s clipmap, collision and streaming settings.
//!
//! The settings travel as one [`FfiTerrainSettings`] value. Writes route
//! through [`acacia_scripting_core::checked_write::write_component`] so
//! deferred writes validate immediately against the script overlay and never
//! drop errors on flush.

use crate::errors::{settings_call, settings_status};
use crate::ffi_types::FfiTerrainSettings;
use acacia_ffi_abi::{ArgError, In, Out, required};
use acacia_scripting_core::checked_write::{read_component_with, write_component_with_status};
use acacia_scripting_core::{FfiEntity, StatusCode, report};
use acacia_terrain::Terrain3D;
use acacia_terrain::engine::terrain3d::{
    TerrainSettings, apply_set_terrain_settings, check_set_terrain_settings, terrain_settings,
};

const TERRAIN_KEY: &str = "acacia.terrain3d.Terrain3D";
const MISSING: &str = "entity has no Terrain3D component";

fn to_ffi(settings: TerrainSettings) -> FfiTerrainSettings {
    FfiTerrainSettings {
        clipmap_levels: settings.clipmap_levels,
        clipmap_base_resolution: settings.clipmap_base_resolution,
        collision_resolution: settings.collision_resolution,
        load_distance: settings.load_distance,
        hysteresis_margin: settings.hysteresis_margin,
        memory_budget_mb: settings.memory_budget_mb,
        max_concurrent_loads: settings.max_concurrent_loads,
        mip_streaming: u8::from(settings.mip_streaming),
    }
}

fn from_ffi(settings: FfiTerrainSettings) -> TerrainSettings {
    TerrainSettings {
        clipmap_levels: settings.clipmap_levels,
        clipmap_base_resolution: settings.clipmap_base_resolution,
        collision_resolution: settings.collision_resolution,
        load_distance: settings.load_distance,
        hysteresis_margin: settings.hysteresis_margin,
        memory_budget_mb: settings.memory_budget_mb,
        max_concurrent_loads: settings.max_concurrent_loads,
        mip_streaming: settings.mip_streaming != 0,
    }
}

/// Reads the entity's `Terrain3D` settings into `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain3d_get_settings(entity: FfiEntity, out: Out<'_, FfiTerrainSettings>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        read_component_with(
            acacia_core::Entity::from(entity),
            TERRAIN_KEY,
            MISSING,
            |terrain: &Terrain3D| {
                out.write(to_ffi(terrain_settings(terrain)));
                StatusCode::Ok
            },
        )
        .unwrap_or_else(|status| status)
    })
}

/// Writes `settings` onto the entity's `Terrain3D`. Out-of-range values
/// return [`StatusCode::InvalidArgument`] and change nothing.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain3d_set_settings(entity: FfiEntity, settings: In<'_, FfiTerrainSettings>) -> StatusCode {
    settings_call(|| {
        let settings = match required(settings) {
            Ok(settings) => from_ffi(*settings),
            Err(err) => return report("settings", err),
        };
        write_component_with_status(
            acacia_core::Entity::from(entity),
            TERRAIN_KEY,
            MISSING,
            |terrain| check_set_terrain_settings(terrain, settings),
            apply_set_terrain_settings,
            settings_status,
        )
    })
}
