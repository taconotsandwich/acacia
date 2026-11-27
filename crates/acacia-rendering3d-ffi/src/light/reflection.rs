use crate::ffi_types::FfiReflectionProbe;
use crate::ffi_types::FfiReflectionProbeInfluence;
use crate::ffi_types::FfiReflectionProbeMode;
use crate::ffi_types::FfiReflectionProbeUpdate;
use acacia_light3d::{
    ReflectionProbe, ReflectionProbeInfluence, ReflectionProbeMode, ReflectionProbeUpdate,
};
use acacia_scripting_core::abi::{ArgError, In, Out, copy_exact, query_out_slice, required};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world, write_world};
use acacia_scripting_core::script_commands;
use acacia_scripting_core::{FfiEntity, StatusCode, report};

const KEY: &str = "acacia.render3d.ReflectionProbe";

fn decode(data: FfiReflectionProbe) -> Option<ReflectionProbe> {
    let mode = match data.mode {
        FfiReflectionProbeMode::BAKED => ReflectionProbeMode::Baked,
        FfiReflectionProbeMode::REALTIME => ReflectionProbeMode::Realtime,
        _ => return None,
    };
    let update = match data.update {
        FfiReflectionProbeUpdate::ON_LOAD => ReflectionProbeUpdate::OnLoad,
        FfiReflectionProbeUpdate::EVERY_FRAME => ReflectionProbeUpdate::EveryFrame,
        FfiReflectionProbeUpdate::ON_DEMAND => ReflectionProbeUpdate::OnDemand,
        _ => return None,
    };
    let influence = match data.influence {
        FfiReflectionProbeInfluence::BOX => ReflectionProbeInfluence::Box,
        FfiReflectionProbeInfluence::SPHERE => ReflectionProbeInfluence::Sphere,
        _ => return None,
    };
    let center = glam::Vec3::new(data.center_x, data.center_y, data.center_z);
    let size = glam::Vec3::new(data.size_x, data.size_y, data.size_z);
    if !center.is_finite()
        || !size.is_finite()
        || size.min_element() <= 0.0
        || !data.radius.is_finite()
        || data.radius <= 0.0
        || !data.blend_distance.is_finite()
        || data.blend_distance < 0.0
        || data.time_sliced > 1
        || data.box_projection > 1
    {
        return None;
    }
    Some(ReflectionProbe {
        mode,
        update,
        influence,
        center,
        size,
        radius: data.radius,
        blend_distance: data.blend_distance,
        time_sliced: data.time_sliced != 0,
        box_projection: data.box_projection != 0,
        importance: data.importance,
        culling_mask: data.culling_mask,
    })
}

fn encode(probe: &ReflectionProbe) -> FfiReflectionProbe {
    FfiReflectionProbe {
        mode: match probe.mode {
            ReflectionProbeMode::Baked => FfiReflectionProbeMode::BAKED,
            ReflectionProbeMode::Realtime => FfiReflectionProbeMode::REALTIME,
        },
        update: match probe.update {
            ReflectionProbeUpdate::OnLoad => FfiReflectionProbeUpdate::ON_LOAD,
            ReflectionProbeUpdate::EveryFrame => FfiReflectionProbeUpdate::EVERY_FRAME,
            ReflectionProbeUpdate::OnDemand => FfiReflectionProbeUpdate::ON_DEMAND,
        },
        influence: match probe.influence {
            ReflectionProbeInfluence::Box => FfiReflectionProbeInfluence::BOX,
            ReflectionProbeInfluence::Sphere => FfiReflectionProbeInfluence::SPHERE,
        },
        time_sliced: u8::from(probe.time_sliced),
        box_projection: u8::from(probe.box_projection),
        center_x: probe.center.x,
        center_y: probe.center.y,
        center_z: probe.center.z,
        size_x: probe.size.x,
        size_y: probe.size.y,
        size_z: probe.size.z,
        radius: probe.radius,
        blend_distance: probe.blend_distance,
        importance: probe.importance,
        culling_mask: probe.culling_mask,
    }
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_reflection_probe_get(
    entity: FfiEntity,
    out: Out<'_, FfiReflectionProbe>,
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
                .get_component::<ReflectionProbe>(entity)
                .map(|probe| encode(&probe))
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
pub extern "C" fn acacia_reflection_probe_set(
    entity: FfiEntity,
    data: In<'_, FfiReflectionProbe>,
) -> StatusCode {
    let value = match required(data) {
        Ok(data) => *data,
        Err(err) => return report("data", err),
    };
    let Some(probe) = decode(value) else {
        set_last_error("invalid reflection probe mode, influence or dimensions");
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
                    world.add_component(entity, probe);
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
        world.add_component(entity, probe);
        StatusCode::Ok
    })
    .unwrap_or(StatusCode::InternalError)
}

/// Queue one complete realtime probe capture through the existing reflection owner.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_reflection_probe_request_capture(entity: FfiEntity) -> StatusCode {
    let entity = entity.into();
    if script_commands::is_deferred() {
        return read_world(|world| {
            if !world.is_alive(entity) {
                return StatusCode::EntityDead;
            }
            let pending: Option<FfiReflectionProbe> =
                script_commands::overlay_get_value(entity, KEY);
            let mode = pending.map(|probe| probe.mode).or_else(|| {
                world
                    .get_component::<ReflectionProbe>(entity)
                    .map(|probe| encode(&probe).mode)
            });
            let Some(mode) = mode else {
                return StatusCode::ComponentNotFound;
            };
            if mode != FfiReflectionProbeMode::REALTIME {
                return StatusCode::InvalidArgument;
            }
            script_commands::push_world_command(move |world| {
                ReflectionProbe::request_capture(world, entity);
            });
            StatusCode::Ok
        })
        .unwrap_or(StatusCode::InternalError);
    }
    write_world(|world| {
        if !world.is_alive(entity) {
            return StatusCode::EntityDead;
        }
        if world.get_component::<ReflectionProbe>(entity).is_none() {
            return StatusCode::ComponentNotFound;
        }
        if ReflectionProbe::request_capture(world, entity) {
            StatusCode::Ok
        } else {
            StatusCode::InvalidArgument
        }
    })
    .unwrap_or(StatusCode::InternalError)
}

/// # Safety
/// `out_ptr` is null for a size query, or points to `out_len` writable u16 slots.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_reflection_probe_data_values(
    handle: u64,
    out_dimensions: Out<'_, [u32; 2]>,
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
        acacia_scripting_core::assets::loaded_asset::<acacia_light3d::ReflectionProbeData>(handle)
    else {
        set_last_error("handle is not loaded reflection data");
        return -1;
    };
    let channels = data.rgba16_float();
    if !out.is_empty() && out.len() < channels.len() {
        set_last_error("lighting data output is too small");
        return -1;
    }
    out_dimensions.write([data.face_size(), data.mip_count()]);
    copy_exact(out, channels).required as i32
}

#[cfg(test)]
#[path = "../tests/light/reflection.rs"]
mod tests;
