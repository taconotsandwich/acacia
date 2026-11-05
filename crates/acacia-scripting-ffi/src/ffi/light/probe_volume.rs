use acacia_light3d::{ProbeVolume, ProbeVolumeMode};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world, write_world};
use acacia_scripting_core::script_commands;
use acacia_scripting_core::{FfiEntity, FfiProbeVolume, FfiProbeVolumeMode, StatusCode};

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

/// # Safety
/// `out` must be writable for one `FfiProbeVolume`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_probe_volume_get(
    entity: FfiEntity,
    out: *mut FfiProbeVolume,
) -> StatusCode {
    if out.is_null() {
        return StatusCode::InvalidArgument;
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
            unsafe {
                *out = value;
            }
            StatusCode::Ok
        } else {
            StatusCode::ComponentNotFound
        }
    })
    .unwrap_or(StatusCode::InternalError)
}

/// # Safety
/// `data` must be readable for one `FfiProbeVolume`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_probe_volume_set(
    entity: FfiEntity,
    data: *const FfiProbeVolume,
) -> StatusCode {
    if data.is_null() {
        return StatusCode::InvalidArgument;
    }
    let value = unsafe { *data };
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
/// `out_dimensions`, when non-null, holds 3 u32 values. `out_ptr`, when
/// non-null with positive `out_len`, holds that many non-overlapping u16 values.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_probe_volume_data_values(
    handle: u64,
    out_dimensions: *mut u32,
    out_ptr: *mut u16,
    out_len: i32,
) -> i32 {
    if out_len < 0 {
        set_last_error("invalid lighting data output length");
        return -1;
    }
    let Some(data) =
        acacia_scripting_core::assets::loaded_asset::<acacia_light3d::ProbeVolumeData>(handle)
    else {
        set_last_error("handle is not loaded probes data");
        return -1;
    };
    let channels = data.rgba16_float();
    if !out_ptr.is_null() && out_len > 0 && (out_len as usize) < channels.len() {
        set_last_error("lighting data output is too small");
        return -1;
    }
    let dimensions = data.counts();
    if !out_dimensions.is_null() {
        unsafe {
            std::ptr::copy_nonoverlapping(dimensions.as_ptr(), out_dimensions, dimensions.len());
        }
    }
    if !out_ptr.is_null() && out_len > 0 {
        unsafe {
            std::ptr::copy_nonoverlapping(channels.as_ptr(), out_ptr, channels.len());
        }
    }
    channels.len() as i32
}

#[cfg(test)]
#[path = "../../tests/ffi/light/probe_volume.rs"]
mod tests;
