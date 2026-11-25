use acacia_audio_mixer::components::AudioSourceSettings;
use acacia_audio_spatial::spatial::attenuation::AttenuationModel;
use acacia_scripting_core::FfiAudioSource;

pub fn source_cone(
    data: FfiAudioSource,
) -> Option<acacia_audio_spatial::spatial::cone::DirectionalCone> {
    (data.cone_enabled != 0).then_some(acacia_audio_spatial::spatial::cone::DirectionalCone {
        inner_angle: data.cone_inner_angle,
        outer_angle: data.cone_outer_angle,
        outer_gain: data.cone_outer_gain,
        forward: glam::Vec3::Z,
    })
}

pub fn source_time_stretch(
    data: FfiAudioSource,
) -> Result<
    acacia_audio_voice::voice::time_stretch::TimeStretchOptions,
    acacia_audio_core::AudioError,
> {
    let options = acacia_audio_voice::voice::time_stretch::TimeStretchOptions {
        tempo: data.tempo,
        transpose_semitones: data.transpose_semitones,
        quality: acacia_audio_voice::voice::time_stretch::TimeStretchQuality::try_from(
            data.time_stretch_quality,
        )?,
    };
    options.validate()?;
    Ok(options)
}

fn attenuation_model_to_ffi(model: &AttenuationModel) -> u8 {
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

pub fn source_data(source: &AudioSourceSettings) -> FfiAudioSource {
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

pub fn apply_source_data(source: &mut AudioSourceSettings, data: FfiAudioSource) {
    source.listeners = crate::device::listeners::selection(data.listener_mask, data.listener_blend)
        .expect("validated source listener selection");
    source.cone = source_cone(data);
    source.occlusion = acacia_audio_spatial::spatial::occlusion::OcclusionParams {
        occlusion: data.occlusion,
        obstruction: data.obstruction,
    };
    source.volume = data.volume;
    source.bus = acacia_audio_core::BusId(data.bus_id);
    source.playback_rate = data.playback_rate;
    source.time_stretch = source_time_stretch(data).expect("validated source processing options");
    source.pan = data.pan;
    source.min_distance = data.min_distance;
    source.max_distance = data.max_distance;
    apply_attenuation_model(data.falloff_model, &mut source.attenuation_model);
    source.loop_enabled = data.loop_enabled != 0;
}
