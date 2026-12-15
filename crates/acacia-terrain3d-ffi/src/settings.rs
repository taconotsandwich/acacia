//! Script access to `Terrain3D`'s clipmap, collision and streaming settings.
//!
//! The settings travel as one [`FfiTerrainSettings`] value. A write is
//! validated here, so a direct FFI caller gets the same limits as the C#
//! setters, and it leaves the editor-only `StreamingConfig::auto_save` flag
//! alone. Inside a deferred script callback the write is queued and recorded
//! in the read-through overlay, so a read later in the same callback sees it.

use crate::ffi_types::FfiTerrainSettings;
use acacia_scripting_core::abi::{ArgError, In, Out, required};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::script_commands;
use acacia_scripting_core::{FfiEntity, StatusCode, report};
use acacia_terrain::{
    MAX_BASE_RESOLUTION, MAX_CLIPMAP_LEVELS, MAX_RESOLUTION, MIN_BASE_RESOLUTION, StreamingConfig, Terrain3D,
};

const SETTINGS_KEY: &str = "acacia.terrain3d.settings";

/// Smallest explicit collider resolution; `0` still selects the default.
const MIN_COLLISION_RESOLUTION: u32 = 8;

fn settings_of(terrain: &Terrain3D) -> FfiTerrainSettings {
    let streaming = terrain.streaming_config;
    FfiTerrainSettings {
        clipmap_levels: terrain.clipmap_levels,
        clipmap_base_resolution: terrain.clipmap_base_resolution,
        collision_resolution: terrain.collision_resolution,
        load_distance: streaming.load_distance,
        hysteresis_margin: streaming.hysteresis_margin,
        memory_budget_mb: streaming.memory_budget_mb,
        max_concurrent_loads: streaming.max_concurrent_loads,
        mip_streaming: u8::from(streaming.mip_streaming),
    }
}

fn apply(terrain: &mut Terrain3D, settings: FfiTerrainSettings) {
    terrain.clipmap_levels = settings.clipmap_levels;
    terrain.clipmap_base_resolution = settings.clipmap_base_resolution;
    terrain.collision_resolution = settings.collision_resolution;
    terrain.streaming_config = StreamingConfig {
        load_distance: settings.load_distance,
        hysteresis_margin: settings.hysteresis_margin,
        memory_budget_mb: settings.memory_budget_mb,
        max_concurrent_loads: settings.max_concurrent_loads,
        mip_streaming: settings.mip_streaming != 0,
        auto_save: terrain.streaming_config.auto_save,
    };
}

fn validate(terrain: &Terrain3D, settings: &FfiTerrainSettings) -> Result<(), String> {
    if !(1..=MAX_CLIPMAP_LEVELS).contains(&settings.clipmap_levels) {
        return Err(format!("clipmap_levels must be in [1, {MAX_CLIPMAP_LEVELS}]"));
    }
    if !(MIN_BASE_RESOLUTION..=MAX_BASE_RESOLUTION).contains(&settings.clipmap_base_resolution) {
        return Err(format!(
            "clipmap_base_resolution must be in [{MIN_BASE_RESOLUTION}, {MAX_BASE_RESOLUTION}]"
        ));
    }
    let collision = settings.collision_resolution;
    if collision != 0 {
        if collision < MIN_COLLISION_RESOLUTION || !collision.is_power_of_two() {
            return Err(format!(
                "collision_resolution must be 0 or a power of two of at least {MIN_COLLISION_RESOLUTION}"
            ));
        }
        let limit = terrain
            .terrain_data
            .get()
            .map_or(MAX_RESOLUTION, |data| data.heightmap_resolution);
        if collision > limit {
            return Err(format!(
                "collision_resolution must not exceed the heightmap resolution {limit}"
            ));
        }
    }
    let (load, margin) = (settings.load_distance, settings.hysteresis_margin);
    if !load.is_finite() || load < 0.0 || !margin.is_finite() || margin < 0.0 {
        return Err("load_distance and hysteresis_margin must be finite and non-negative".into());
    }
    if !(load + margin).is_finite() {
        return Err("load_distance + hysteresis_margin must be finite".into());
    }
    if settings.max_concurrent_loads == 0 {
        return Err("max_concurrent_loads must be at least 1".into());
    }
    Ok(())
}

/// Reads the entity's `Terrain3D` settings into `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain3d_get_settings(entity: FfiEntity, out: Out<'_, FfiTerrainSettings>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("terrain entity is dead");
                return StatusCode::EntityDead;
            }
            let settings = match script_commands::overlay_get_value(e, SETTINGS_KEY) {
                Some(pending) => pending,
                None => match world.get_component::<Terrain3D>(e) {
                    Some(terrain) => settings_of(&terrain),
                    None => {
                        set_last_error("entity has no Terrain3D component");
                        return StatusCode::ComponentNotFound;
                    }
                },
            };
            out.write(settings);
            StatusCode::Ok
        })
        .unwrap_or_else(|| {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        })
    })
}

/// Writes `settings` onto the entity's `Terrain3D`. Out-of-range values
/// return [`StatusCode::InvalidArgument`] and change nothing.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain3d_set_settings(entity: FfiEntity, settings: In<'_, FfiTerrainSettings>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let settings = match required(settings) {
            Ok(settings) => *settings,
            Err(err) => return report("settings", err),
        };
        let e = acacia_core::Entity::from(entity);
        let check = |world: &acacia_ecs::world::World| {
            if !world.is_alive(e) {
                set_last_error("terrain entity is dead");
                return StatusCode::EntityDead;
            }
            let Some(terrain) = world.get_component::<Terrain3D>(e) else {
                set_last_error("entity has no Terrain3D component");
                return StatusCode::ComponentNotFound;
            };
            match validate(&terrain, &settings) {
                Ok(()) => StatusCode::Ok,
                Err(message) => {
                    set_last_error(&message);
                    StatusCode::InvalidArgument
                }
            }
        };
        let status = if script_commands::is_deferred() {
            with_world(|world| {
                let status = check(world);
                if status == StatusCode::Ok {
                    script_commands::overlay_record_value(e, SETTINGS_KEY, settings);
                    script_commands::push_world_command(move |world| {
                        if let Some(terrain) = world.get_component_mut::<Terrain3D>(e) {
                            apply(terrain, settings);
                        }
                    });
                }
                status
            })
        } else {
            with_world_mut(|world| {
                let status = check(world);
                if status == StatusCode::Ok
                    && let Some(terrain) = world.get_component_mut::<Terrain3D>(e)
                {
                    apply(terrain, settings);
                }
                status
            })
        };
        status.unwrap_or_else(|| {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        })
    })
}
