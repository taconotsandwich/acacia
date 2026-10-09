use super::core::AudioSourceFfiDomain;
use crate::{AttenuationModel, AudioSourceComponent, AudioSourceSettings};
use acacia_scripting_core::abi::{ArgError, In, Out, required};
use acacia_scripting_core::error_buffer::{report, set_last_error};
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::{FfiAudioSource, FfiEntity, StatusCode, script_commands};

fn source_cone(data: FfiAudioSource) -> Option<crate::DirectionalCone> {
    (data.cone_enabled != 0).then_some(crate::DirectionalCone {
        inner_angle: data.cone_inner_angle,
        outer_angle: data.cone_outer_angle,
        outer_gain: data.cone_outer_gain,
        forward: glam::Vec3::Z,
    })
}

fn source_time_stretch(
    data: FfiAudioSource,
) -> Result<crate::TimeStretchOptions, crate::AudioError> {
    let options = crate::TimeStretchOptions {
        tempo: data.tempo,
        transpose_semitones: data.transpose_semitones,
        quality: crate::TimeStretchQuality::try_from(data.time_stretch_quality)?,
    };
    options.validate()?;
    Ok(options)
}

pub(super) fn attenuation_model_to_ffi(model: &AttenuationModel) -> u8 {
    match model {
        AttenuationModel::Linear => 0,
        AttenuationModel::Inverse => 1,
        AttenuationModel::InverseSquared => 2,
        AttenuationModel::Logarithmic => 3,
        AttenuationModel::Custom { .. } => 4,
    }
}

fn apply_attenuation_model(value: u8, existing: &mut AttenuationModel) {
    let next = match value {
        0 => AttenuationModel::Linear,
        1 => AttenuationModel::Inverse,
        2 => AttenuationModel::InverseSquared,
        3 => AttenuationModel::Logarithmic,
        4 if matches!(existing, AttenuationModel::Custom { .. }) => return,
        4 => AttenuationModel::Custom { curve: Vec::new() },
        _ => unreachable!("validated attenuation model"),
    };
    *existing = next;
}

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

pub(super) fn source_data(source: &AudioSourceSettings) -> FfiAudioSource {
    FfiAudioSource {
        listener_mask: source.listeners.mask,
        listener_blend: source.listeners.blend as u8,
        cone_enabled: u8::from(source.cone.is_some()),
        cone_inner_angle: source.cone.unwrap_or_default().inner_angle,
        cone_outer_angle: source.cone.unwrap_or_default().outer_angle,
        cone_outer_gain: source.cone.unwrap_or_default().outer_gain,
        occlusion: source.occlusion.occlusion,
        obstruction: source.occlusion.obstruction,
        bus_id: source.bus.0,
        volume: source.volume,
        playback_rate: source.playback_rate,
        tempo: source.time_stretch.tempo,
        transpose_semitones: source.time_stretch.transpose_semitones,
        time_stretch_quality: source.time_stretch.quality as u8,
        pan: source.pan,
        min_distance: source.min_distance,
        max_distance: source.max_distance,
        falloff_model: attenuation_model_to_ffi(&source.attenuation_model),
        loop_enabled: if source.loop_enabled { 1 } else { 0 },
        is_playing: if !source.instances.is_empty() { 1 } else { 0 },
    }
}

pub(super) fn apply_source_data(source: &mut AudioSourceSettings, data: FfiAudioSource) {
    source.listeners = crate::ffi::listeners::selection(data.listener_mask, data.listener_blend)
        .expect("validated source listener selection");
    source.cone = source_cone(data);
    source.occlusion = crate::OcclusionParams {
        occlusion: data.occlusion,
        obstruction: data.obstruction,
    };
    source.volume = data.volume;
    source.bus = crate::BusId(data.bus_id);
    source.playback_rate = data.playback_rate;
    source.time_stretch = source_time_stretch(data).expect("validated source processing options");
    source.pan = data.pan;
    source.min_distance = data.min_distance;
    source.max_distance = data.max_distance;
    apply_attenuation_model(data.falloff_model, &mut source.attenuation_model);
    source.loop_enabled = data.loop_enabled != 0;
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
        return crate::ffi::value::invalid("source attenuation model must be in 0..=4");
    }
    if let Err(error) = crate::ffi::listeners::selection(data.listener_mask, data.listener_blend) {
        return crate::ffi::status_from_audio_error(error);
    }
    if data.cone_enabled > 1 {
        return crate::ffi::value::invalid("source cone_enabled must be 0 or 1");
    }
    if let Err(error) = source_time_stretch(data) {
        return crate::ffi::status_from_audio_error(error);
    }
    if let Err(error) = source_cone(data)
        .map_or(Ok(()), crate::DirectionalCone::validate)
        .and_then(|()| {
            crate::OcclusionParams {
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
                    crate::PreparedAttenuation::default(),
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
