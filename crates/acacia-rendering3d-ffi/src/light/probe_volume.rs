use crate::ffi_types::FfiProbeVolume;
use crate::ffi_types::FfiProbeVolumeMode;
use acacia_light3d::{ProbeVolume, ProbeVolumeMode};
use acacia_scripting_core::abi::{ArgError, In, Out, copy_exact, query_out_slice, required};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world, write_world};
use acacia_scripting_core::script_commands;
use acacia_scripting_core::{FfiEntity, StatusCode, report};

const KEY: &str = "acacia.render3d.ProbeVolume";

fn decode(data: FfiProbeVolume) -> Option<ProbeVolume> {
    let mode = match data.mode {
        FfiProbeVolumeMode::BAKED => ProbeVolumeMode::Baked,
        _ => return None,
    };
    let volume = ProbeVolume {
        mode,
        size: glam::Vec3::new(data.size_x, data.size_y, data.size_z),
        spacing: data.spacing,
        blend_distance: data.blend_distance,
        priority: data.priority,
    };
    volume.is_valid().then_some(volume)
}

fn encode(volume: &ProbeVolume) -> FfiProbeVolume {
    FfiProbeVolume {
        mode: match volume.mode {
            ProbeVolumeMode::Baked => FfiProbeVolumeMode::BAKED,
        },
        size_x: volume.size.x,
        size_y: volume.size.y,
        size_z: volume.size.z,
        spacing: volume.spacing,
        blend_distance: volume.blend_distance,
        priority: volume.priority,
    }
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_probe_volume_get(
    entity: FfiEntity,
    out: Out<'_, FfiProbeVolume>,
) -> StatusCode {
    if out.is_null() {
        return report("out", ArgError::Null { len: None });
    }
    read_world(|world| {
        let entity = entity.into();
        if !world.is_alive(entity) {
            return StatusCode::EntityDead;
        }
        let pending = script_commands::is_deferred()
            .then(|| script_commands::overlay_get_value(entity, KEY))
            .flatten();
        let value = pending.or_else(|| {
            world
                .get_component::<ProbeVolume>(entity)
                .map(|volume| encode(&volume))
        });
        if let Some(value) = value {
            out.write(value);
            StatusCode::Ok
        } else {
            StatusCode::ComponentNotFound
        }
    })
    .unwrap_or(StatusCode::InternalError)
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_probe_volume_set(
    entity: FfiEntity,
    data: In<'_, FfiProbeVolume>,
) -> StatusCode {
    let value = match required(data) {
        Ok(data) => *data,
        Err(err) => return report("data", err),
    };
    let Some(volume) = decode(value) else {
        set_last_error("invalid probe volume mode, size, spacing or blend distance");
        return StatusCode::InvalidArgument;
    };
    let entity = entity.into();
    if script_commands::is_deferred() {
        return read_world(|world| {
            if !world.is_alive(entity) {
                return StatusCode::EntityDead;
            }
            script_commands::overlay_record_value(entity, KEY, value);
            script_commands::push_world_command(move |world| {
                if world.is_alive(entity) {
                    world.add_component(entity, volume);
                }
            });
            StatusCode::Ok
        })
        .unwrap_or(StatusCode::InternalError);
    }
    write_world(|world| {
        if !world.is_alive(entity) {
            return StatusCode::EntityDead;
        }
        world.add_component(entity, volume);
        StatusCode::Ok
    })
    .unwrap_or(StatusCode::InternalError)
}

/// # Safety
/// `out_ptr` is null for a size query, or points to `out_len` writable u16 slots.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_probe_volume_data_values(
    handle: u64,
    out_dimensions: Out<'_, [u32; 3]>,
    out_ptr: *mut u16,
    out_len: i32,
) -> i32 {
    // SAFETY: C# passes `out_ptr` as `out_len` writable u16 slots, or null to query the count.
    let out = match unsafe { query_out_slice(out_ptr, out_len) } {
        Ok(out) => out,
        Err(err) => {
            report("out_ptr", err);
            return -1;
        }
    };
    let Some(data) =
        acacia_scripting_core::assets::loaded_asset::<acacia_light3d::ProbeVolumeData>(handle)
    else {
        set_last_error("handle is not loaded probes data");
        return -1;
    };
    let channels = data.rgba16_float();
    if !out.is_empty() && out.len() < channels.len() {
        set_last_error("lighting data output is too small");
        return -1;
    }
    out_dimensions.write(data.counts());
    copy_exact(out, channels).required as i32
}

#[cfg(test)]
#[path = "../tests/light/probe_volume.rs"]
mod tests;
