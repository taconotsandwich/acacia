use crate::device::attenuation;
use crate::ffi_types::FfiAudioSource;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_core::engine::Validate;
use acacia_audio_mixer::components::AudioSourceSettings;
use acacia_core::Vector3;

pub fn source_cone(data: FfiAudioSource) -> Option<acacia_audio_spatial::spatial::cone::AudioCone> {
    (data.cone_enabled != 0).then_some(
        acacia_audio_spatial::spatial::cone::AudioCone::default()
            .with_inner_angle(data.cone_inner_angle)
            .with_outer_angle(data.cone_outer_angle)
            .with_outer_gain(data.cone_outer_gain)
            .with_forward(Vector3::UNIT_Z),
    )
}

pub fn source_time_stretch(
    data: FfiAudioSource,
) -> Result<acacia_audio_voice::voice::time_stretch::AudioTimeStretchOptions, acacia_audio_core::AudioError> {
    let options = acacia_audio_voice::voice::time_stretch::AudioTimeStretchOptions::default()
        .with_tempo(data.tempo)
        .with_transpose_semitones(data.transpose_semitones)
        .with_quality(
            acacia_audio_voice::voice::time_stretch::AudioTimeStretchQuality::try_from(data.time_stretch_quality)?,
        );
    options.validate()?;
    Ok(options)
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
        bus_id: source.bus.raw(),
        volume: source.volume,
        playback_rate: source.playback_rate,
        tempo: source.time_stretch.tempo,
        transpose_semitones: source.time_stretch.transpose_semitones,
        time_stretch_quality: source.time_stretch.quality as u8,
        pan: source.pan,
        min_distance: source.min_distance,
        max_distance: source.max_distance,
        falloff_model: attenuation::code(&source.attenuation_model),
        looping: if source.looping { 1 } else { 0 },
        is_playing: if !source.instances.is_empty() { 1 } else { 0 },
    }
}

pub fn apply_source_data(source: &mut AudioSourceSettings, data: FfiAudioSource) {
    source.listeners = crate::device::listeners::selection(data.listener_mask, data.listener_blend)
        .expect("validated source listener selection");
    source.cone = source_cone(data);
    source.occlusion = acacia_audio_spatial::spatial::occlusion::AudioOcclusion::default()
        .with_occlusion(data.occlusion)
        .with_obstruction(data.obstruction);
    source.volume = data.volume;
    source.bus = acacia_audio_core::AudioBusId::from_raw(data.bus_id);
    source.playback_rate = data.playback_rate;
    source.time_stretch = source_time_stretch(data).expect("validated source processing options");
    source.pan = data.pan;
    source.min_distance = data.min_distance;
    source.max_distance = data.max_distance;
    if data.falloff_model != attenuation::code(&source.attenuation_model) {
        source.attenuation_model =
            attenuation::from_code(data.falloff_model, Vec::new).expect("validated attenuation model");
    }
    source.looping = data.looping != 0;
}
