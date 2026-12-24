use crate::ffi_types::FfiReflectionProbe;
use crate::ffi_types::FfiReflectionProbeInfluence;
use crate::ffi_types::FfiReflectionProbeMode;
use crate::ffi_types::FfiReflectionProbeUpdate;
use acacia_ffi_abi::{ArgError, In, Out, copy_exact, query_out_slice, required};
use acacia_light3d::engine::{self, Light3DWriteError};
use acacia_light3d::{ReflectionProbe, ReflectionProbeInfluence, ReflectionProbeMode, ReflectionProbeUpdate};
use acacia_scripting_core::checked_write::{read_component, write_component};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::with_alive_entity_mut;
use acacia_scripting_core::script_commands;
use acacia_scripting_core::{FfiEntity, StatusCode, report};

const KEY: &str = "acacia.render3d.ReflectionProbe";
const MISSING: &str = "entity has no ReflectionProbe";

fn decode(data: FfiReflectionProbe) -> Result<ReflectionProbe, Light3DWriteError> {
    let mode = match data.mode {
        FfiReflectionProbeMode::BAKED => ReflectionProbeMode::Baked,
        FfiReflectionProbeMode::REALTIME => ReflectionProbeMode::Realtime,
        _ => return Err(Light3DWriteError::InvalidReflectionProbe),
    };
    let update = match data.update {
        FfiReflectionProbeUpdate::ON_LOAD => ReflectionProbeUpdate::OnLoad,
        FfiReflectionProbeUpdate::EVERY_FRAME => ReflectionProbeUpdate::EveryFrame,
        FfiReflectionProbeUpdate::ON_DEMAND => ReflectionProbeUpdate::OnDemand,
        _ => return Err(Light3DWriteError::InvalidReflectionProbe),
    };
    let influence = match data.influence {
        FfiReflectionProbeInfluence::BOX => ReflectionProbeInfluence::Box,
        FfiReflectionProbeInfluence::SPHERE => ReflectionProbeInfluence::Sphere,
        _ => return Err(Light3DWriteError::InvalidReflectionProbe),
    };
    if data.time_sliced > 1 || data.box_projection > 1 {
        return Err(Light3DWriteError::InvalidReflectionProbe);
    }
    Ok(ReflectionProbe::default()
        .with_mode(mode)
        .with_update(update)
        .with_time_sliced(data.time_sliced != 0)
        .with_influence(influence)
        .with_center(glam::Vec3::new(data.center_x, data.center_y, data.center_z))
        .with_size(glam::Vec3::new(data.size_x, data.size_y, data.size_z))
        .with_radius(data.radius)
        .with_blend_distance(data.blend_distance)
        .with_box_projection(data.box_projection != 0)
        .with_importance(data.importance)
        .with_culling_mask(data.culling_mask))
}

fn encode(probe: &ReflectionProbe) -> FfiReflectionProbe {
    let center = probe.center();
    let size = probe.size();
    FfiReflectionProbe {
        mode: match probe.mode() {
            ReflectionProbeMode::Baked => FfiReflectionProbeMode::BAKED,
            ReflectionProbeMode::Realtime => FfiReflectionProbeMode::REALTIME,
        },
        update: match probe.update() {
            ReflectionProbeUpdate::OnLoad => FfiReflectionProbeUpdate::ON_LOAD,
            ReflectionProbeUpdate::EveryFrame => FfiReflectionProbeUpdate::EVERY_FRAME,
            ReflectionProbeUpdate::OnDemand => FfiReflectionProbeUpdate::ON_DEMAND,
        },
        influence: match probe.influence() {
            ReflectionProbeInfluence::Box => FfiReflectionProbeInfluence::BOX,
            ReflectionProbeInfluence::Sphere => FfiReflectionProbeInfluence::SPHERE,
        },
        time_sliced: u8::from(probe.time_sliced()),
        box_projection: u8::from(probe.box_projection()),
        center_x: center.x,
        center_y: center.y,
        center_z: center.z,
        size_x: size.x,
        size_y: size.y,
        size_z: size.z,
        radius: probe.radius(),
        blend_distance: probe.blend_distance(),
        importance: probe.importance(),
        culling_mask: probe.culling_mask(),
    }
}

/// Read the entity's [`ReflectionProbe`] into `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_reflection_probe_get(entity: FfiEntity, out: Out<'_, FfiReflectionProbe>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        match read_component::<ReflectionProbe>(entity.into(), KEY, MISSING) {
            Ok(probe) => {
                out.write(encode(&probe));
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

/// Replace the entity's [`ReflectionProbe`] with `data`. A missing probe
/// fails with `ComponentNotFound` and nothing is added.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_reflection_probe_set(entity: FfiEntity, data: In<'_, FfiReflectionProbe>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let value = match required(data) {
            Ok(data) => *data,
            Err(err) => return report("data", err),
        };
        let probe = match decode(value) {
            Ok(probe) => probe,
            Err(err) => {
                set_last_error(&err.to_string());
                return StatusCode::InvalidArgument;
            }
        };
        write_component(
            entity.into(),
            KEY,
            MISSING,
            |current| engine::check_replace_reflection_probe(current, probe),
            engine::apply_replace_reflection_probe,
        )
    })
}

/// Queue one complete realtime probe capture through the existing reflection owner.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_reflection_probe_request_capture(entity: FfiEntity) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let entity = entity.into();
        if script_commands::is_deferred() {
            let probe = match read_component::<ReflectionProbe>(entity, KEY, MISSING) {
                Ok(probe) => probe,
                Err(status) => return status,
            };
            if probe.mode() != ReflectionProbeMode::Realtime {
                return StatusCode::InvalidArgument;
            }
            script_commands::push_world_command(move |world| {
                engine::request_reflection_probe_capture(world, entity);
            });
            return StatusCode::Ok;
        }
        with_alive_entity_mut(entity, |world, entity| {
            if world.get_component::<ReflectionProbe>(entity).is_none() {
                return Err(StatusCode::ComponentNotFound);
            }
            if engine::request_reflection_probe_capture(world, entity) {
                Ok(StatusCode::Ok)
            } else {
                Err(StatusCode::InvalidArgument)
            }
        })
        .unwrap_or_else(|status| status)
    })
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
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `out_ptr` as `out_len` writable u16 slots, or null to query the count.
        let out = match unsafe { query_out_slice(out_ptr, out_len) } {
            Ok(out) => out,
            Err(err) => {
                report("out_ptr", err);
                return -1;
            }
        };
        let Some(data) = acacia_scripting_core::assets::loaded_asset::<acacia_light3d::ReflectionProbeData>(handle)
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
    })
}

#[cfg(test)]
#[path = "../tests/light/reflection.rs"]
mod tests;
