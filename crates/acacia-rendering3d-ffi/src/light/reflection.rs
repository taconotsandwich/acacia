use crate::ffi_types::FfiReflectionProbe;
use crate::ffi_types::FfiReflectionProbeInfluence;
use crate::ffi_types::FfiReflectionProbeMode;
use crate::ffi_types::FfiReflectionProbeUpdate;
use acacia_app::RenderLayerMask;
use acacia_core::Vector3;
use acacia_ffi_abi::{ArgError, In, Out};
use acacia_light3d::engine;
use acacia_light3d::{ReflectionProbe, ReflectionProbeInfluence, ReflectionProbeMode, ReflectionProbeUpdate};
use acacia_scripting_core::checked_write::read_component_with;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::with_alive_entity_mut;
use acacia_scripting_core::script_commands;
use acacia_scripting_core::{FfiEntity, StatusCode, report};

use super::record::{RecordError, clear_refused, set_record, set_refused};

const KEY: &str = "acacia.render3d.ReflectionProbe";
const MISSING: &str = "entity has no ReflectionProbe";

fn decode(data: &FfiReflectionProbe) -> Result<ReflectionProbe, RecordError> {
    let mode = match data.mode {
        FfiReflectionProbeMode::BAKED => ReflectionProbeMode::Baked,
        FfiReflectionProbeMode::REALTIME => ReflectionProbeMode::Realtime,
        _ => return Err(RecordError::Undefined("invalid reflection probe mode")),
    };
    let update = match data.update {
        FfiReflectionProbeUpdate::ON_LOAD => ReflectionProbeUpdate::OnLoad,
        FfiReflectionProbeUpdate::EVERY_FRAME => ReflectionProbeUpdate::EveryFrame,
        FfiReflectionProbeUpdate::ON_DEMAND => ReflectionProbeUpdate::OnDemand,
        _ => return Err(RecordError::Undefined("invalid reflection probe update")),
    };
    let influence = match data.influence {
        FfiReflectionProbeInfluence::BOX => ReflectionProbeInfluence::Box,
        FfiReflectionProbeInfluence::SPHERE => ReflectionProbeInfluence::Sphere,
        _ => return Err(RecordError::Undefined("invalid reflection probe influence")),
    };
    if data.time_sliced > 1 || data.box_projection > 1 {
        return Err(RecordError::Undefined("reflection probe flags must be 0 or 1"));
    }
    Ok(ReflectionProbe::default()
        .with_mode(mode)
        .with_update(update)
        .with_time_sliced(data.time_sliced != 0)
        .with_influence(influence)
        .with_center(Vector3::new(data.center_x, data.center_y, data.center_z))?
        .with_size(Vector3::new(data.size_x, data.size_y, data.size_z))?
        .with_radius(data.radius)?
        .with_blend_distance(data.blend_distance)?
        .with_box_projection(data.box_projection != 0)
        .with_importance(data.importance)
        .with_culling_mask(RenderLayerMask::new(data.culling_mask)))
}

fn encode(probe: &ReflectionProbe) -> FfiReflectionProbe {
    let center = probe.center();
    let size = probe.size();
    FfiReflectionProbe {
        mode: match probe.mode() {
            ReflectionProbeMode::Realtime => FfiReflectionProbeMode::REALTIME,
            _ => FfiReflectionProbeMode::BAKED,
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
        culling_mask: probe.culling_mask().value(),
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
        read_component_with(entity.into(), KEY, MISSING, |probe: &ReflectionProbe| {
            out.write(encode(probe));
            StatusCode::Ok
        })
        .unwrap_or_else(|status| status)
    })
}

/// Replace the entity's [`ReflectionProbe`] with `data`. A missing probe
/// fails with `ComponentNotFound` and nothing is added.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_reflection_probe_set(entity: FfiEntity, data: In<'_, FfiReflectionProbe>) -> StatusCode {
    acacia_ffi_abi::guard(|| set_record(entity, data, KEY, MISSING, |_, data| decode(data)))
}

/// Queue one complete realtime probe capture through the existing reflection owner.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_reflection_probe_request_capture(entity: FfiEntity) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_refused();
        let entity = entity.into();
        if script_commands::is_deferred() {
            let checked = match read_component_with(entity, KEY, MISSING, |probe: &ReflectionProbe| {
                engine::check_reflection_probe_capture(Some(probe))
            }) {
                Ok(checked) => checked,
                Err(status) => {
                    if status == StatusCode::ComponentNotFound {
                        set_refused(Some(acacia_light3d::Light3DError::MissingReflectionProbe));
                    }
                    return status;
                }
            };
            if let Err(error) = checked {
                set_refused(Some(error));
                set_last_error(&error.to_string());
                return StatusCode::InvalidArgument;
            }
            script_commands::push_world_command(move |world| {
                engine::request_reflection_probe_capture(world, entity);
            });
            return StatusCode::Ok;
        }
        with_alive_entity_mut(entity, |world, entity| {
            let probe = world.get_component::<ReflectionProbe>(entity);
            if let Err(error) = engine::check_reflection_probe_capture(probe.as_deref()) {
                set_refused(Some(error));
                set_last_error(&error.to_string());
                return Err(match error {
                    acacia_light3d::Light3DError::MissingReflectionProbe => StatusCode::ComponentNotFound,
                    _ => StatusCode::InvalidArgument,
                });
            }
            drop(probe);
            engine::request_reflection_probe_capture(world, entity);
            Ok(StatusCode::Ok)
        })
        .unwrap_or_else(|status| status)
    })
}

#[cfg(test)]
#[path = "../tests/light/reflection.rs"]
mod tests;
