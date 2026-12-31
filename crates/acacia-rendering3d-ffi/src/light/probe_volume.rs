use crate::ffi_types::FfiProbeVolume;
use crate::ffi_types::FfiProbeVolumeMode;
use acacia_ffi_abi::{ArgError, Out};
use acacia_light3d::{Light3DError, ProbeVolume, ProbeVolumeMode, engine};
use acacia_scripting_core::checked_write::{read_component_with, write_component_overlay};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world;
use acacia_scripting_core::script_commands;
use acacia_scripting_core::{FfiEntity, StatusCode, report};

use super::record::{clear_refused, set_refused};

const KEY: &str = "acacia.render3d.ProbeVolume";
const MISSING: &str = "entity has no ProbeVolume";

fn encode(volume: &ProbeVolume) -> FfiProbeVolume {
    let size = volume.size();
    let counts = volume.probe_counts();
    FfiProbeVolume {
        mode: match volume.mode() {
            ProbeVolumeMode::Baked => FfiProbeVolumeMode::BAKED,
            _ => unreachable!("unsupported probe volume mode"),
        },
        size_x: size.x,
        size_y: size.y,
        size_z: size.z,
        spacing: volume.spacing(),
        blend_distance: volume.blend_distance(),
        priority: volume.priority(),
        count_x: counts[0],
        count_y: counts[1],
        count_z: counts[2],
    }
}

fn write_field<V: Clone + Send + Sync + 'static>(
    entity: FfiEntity,
    check: impl FnOnce(&ProbeVolume) -> Result<V, Light3DError>,
    unchanged: impl Fn(&ProbeVolume, &V) -> bool + Send + Sync + 'static,
    apply: impl Fn(&mut ProbeVolume, V) + Send + Sync + 'static,
) -> StatusCode {
    clear_refused();
    let entity = entity.into();
    if script_commands::is_deferred() {
        let checked = read_component_with(entity, KEY, MISSING, |volume: &ProbeVolume| {
            check(volume).map(|validated| (!unchanged(volume, &validated)).then_some(validated))
        });
        let validated = match checked {
            Ok(Ok(Some(validated))) => validated,
            Ok(Ok(None)) => return StatusCode::Ok,
            Err(status) => return status,
            Ok(Err(error)) => {
                set_refused(Some(error));
                set_last_error(&error.to_string());
                return StatusCode::InvalidArgument;
            }
        };
        let shown = validated.clone();
        if let Err(status) = write_component_overlay(entity, KEY, MISSING, |volume| apply(volume, shown)) {
            return status;
        }
        script_commands::push_world_command(move |world| {
            if !world.is_alive(entity) {
                return;
            }
            let skip = world
                .get_component::<ProbeVolume>(entity)
                .is_none_or(|volume| unchanged(&volume, &validated));
            if skip {
                return;
            }
            if let Some(mut volume) = world.get_component_mut::<ProbeVolume>(entity) {
                apply(&mut volume, validated);
            }
        });
        return StatusCode::Ok;
    }

    write_world(|world| {
        if !world.is_alive(entity) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let validated = {
            let Some(volume) = world.get_component::<ProbeVolume>(entity) else {
                set_last_error(MISSING);
                return StatusCode::ComponentNotFound;
            };
            match check(&volume) {
                Ok(validated) => {
                    if unchanged(&volume, &validated) {
                        return StatusCode::Ok;
                    }
                    validated
                }
                Err(error) => {
                    set_refused(Some(error));
                    set_last_error(&error.to_string());
                    return StatusCode::InvalidArgument;
                }
            }
        };
        if let Some(mut volume) = world.get_component_mut::<ProbeVolume>(entity) {
            apply(&mut volume, validated);
        }
        StatusCode::Ok
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}

/// Read the entity's [`ProbeVolume`] into `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_probe_volume_get(entity: FfiEntity, out: Out<'_, FfiProbeVolume>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        read_component_with(entity.into(), KEY, MISSING, |volume: &ProbeVolume| {
            out.write(encode(volume));
            StatusCode::Ok
        })
        .unwrap_or_else(|status| status)
    })
}

/// Set the blend distance of the entity's [`ProbeVolume`]. A missing volume
/// fails with `ComponentNotFound` and nothing is added.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_probe_volume_set_blend_distance(entity: FfiEntity, blend_distance: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        write_field(
            entity,
            |volume| engine::check_set_probe_volume_blend_distance(volume, blend_distance),
            |volume, value| volume.blend_distance().to_bits() == value.to_bits(),
            engine::apply_set_probe_volume_blend_distance,
        )
    })
}

/// Set the priority of the entity's [`ProbeVolume`]. A missing volume fails
/// with `ComponentNotFound` and nothing is added.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_probe_volume_set_priority(entity: FfiEntity, priority: i32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        write_field(
            entity,
            |_| Ok(priority),
            |volume, value| volume.priority() == *value,
            |volume, value| volume.set_priority(value),
        )
    })
}

#[cfg(test)]
#[path = "../tests/light/probe_volume.rs"]
mod tests;
