use super::core::AudioSourceFfiDomain;
use acacia_audio_device::{
    ffi::source_data::apply_source_data, ffi::source_data::source_cone,
    ffi::source_data::source_data, ffi::source_data::source_time_stretch,
};
use acacia_audio_mixer::components::AudioSourceComponent;

use acacia_scripting_core::abi::{ArgError, In, Out, required};
use acacia_scripting_core::error_buffer::{report, set_last_error};
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::{FfiAudioSource, FfiEntity, StatusCode, script_commands};

pub(super) fn audio_source_get<D: AudioSourceFfiDomain>(
    entity: FfiEntity,
    out: Out<'_, FfiAudioSource>,
) -> StatusCode {
    if out.is_null() {
        return report("out", ArgError::Null { len: None });
    }

    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        if let Some(component) = script_commands::overlay_get_value(e, D::OVERLAY_KEY) {
            out.write(component);
            return StatusCode::Ok;
        }
        match world.get_component::<D::Component>(e) {
            Some(component) => {
                let source = component.settings();
                out.write(source_data(source));
                StatusCode::Ok
            }
            None => {
                set_last_error(&format!("entity has no {}", D::COMPONENT_NAME));
                StatusCode::ComponentNotFound
            }
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

pub(super) fn audio_source_set<D: AudioSourceFfiDomain>(
    entity: FfiEntity,
    data: In<'_, FfiAudioSource>,
) -> StatusCode {
    let data = match required(data) {
        Ok(data) => *data,
        Err(err) => return report("data", err),
    };
    if data.falloff_model > 4 {
        return acacia_audio_core::ffi::value::invalid("source attenuation model must be in 0..=4");
    }
    if let Err(error) =
        acacia_audio_device::ffi::listeners::selection(data.listener_mask, data.listener_blend)
    {
        return crate::ffi::status_from_audio_error(error);
    }
    if data.cone_enabled > 1 {
        return acacia_audio_core::ffi::value::invalid("source cone_enabled must be 0 or 1");
    }
    if let Err(error) = source_time_stretch(data) {
        return crate::ffi::status_from_audio_error(error);
    }
    if let Err(error) = source_cone(data)
        .map_or(
            Ok(()),
            acacia_audio_spatial::spatial::cone::DirectionalCone::validate,
        )
        .and_then(|()| {
            acacia_audio_spatial::spatial::occlusion::OcclusionParams {
                occlusion: data.occlusion,
                obstruction: data.obstruction,
            }
            .validate()
        })
    {
        return crate::ffi::status_from_audio_error(error);
    }

    if script_commands::is_deferred() {
        return match with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            if world.get_component::<D::Component>(e).is_none() {
                set_last_error(&format!("entity has no {}", D::COMPONENT_NAME));
                return StatusCode::ComponentNotFound;
            }
            let component = world
                .get_component::<D::Component>(e)
                .expect("checked component");
            let previous = script_commands::overlay_get_value::<FfiAudioSource>(e, D::OVERLAY_KEY)
                .unwrap_or_else(|| source_data(component.settings()));
            if data.falloff_model != 4 || previous.falloff_model != 4 {
                script_commands::overlay_record_value(
                    e,
                    D::CURVE_KEY,
                    acacia_audio_spatial::spatial::PreparedAttenuation::default(),
                );
            }
            script_commands::overlay_record_value(e, D::OVERLAY_KEY, data);
            script_commands::push_world_command(move |world| {
                if let Some(component) = world.get_component_mut::<D::Component>(e) {
                    apply_source_data(component.settings_mut(), data);
                }
            });
            StatusCode::Ok
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        };
    }

    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component_mut::<D::Component>(e) {
            Some(component) => {
                apply_source_data(component.settings_mut(), data);
                StatusCode::Ok
            }
            None => {
                set_last_error(&format!("entity has no {}", D::COMPONENT_NAME));
                StatusCode::ComponentNotFound
            }
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}
