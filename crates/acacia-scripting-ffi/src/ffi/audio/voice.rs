use acacia_audio::{
    AttenuationModel, AudioCommand, AudioSourceKey, AudioState, SpatialParams, VirtualVoice,
    VoiceId, VoiceState,
};
use acacia_ecs::World;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::StatusCode;
use glam::Vec3;

use super::{ResolvedAudioClip, ResolvedAudioPlayOptions};

pub(crate) fn play_resolved_voice(
    world: &mut World,
    clip: ResolvedAudioClip,
    options: ResolvedAudioPlayOptions,
    position: Option<Vec3>,
    track_source: Option<AudioSourceKey>,
) -> Result<VoiceId, StatusCode> {
    if clip.channels == 0 || clip.sample_rate == 0 {
        set_last_error("audio clip has invalid format metadata");
        return Err(StatusCode::InvalidArgument);
    }

    let start_frame = if options.start_seconds > 0.0 {
        (options.start_seconds * clip.sample_rate as f32) as u64
    } else {
        0
    };
    let fade_in_samples = if options.fade_in_seconds > 0.0 {
        (options.fade_in_seconds * clip.sample_rate as f32) as u32
    } else {
        0
    };
    let spatial = position.and_then(|position| {
        options
            .attenuation
            .clone()
            .map(|attenuation| SpatialParams {
                position,
                velocity: Vec3::ZERO,
                min_distance: attenuation.min_distance,
                max_distance: attenuation.max_distance,
                attenuation_model: attenuation.model,
            })
    });
    let voice_position = position.unwrap_or(Vec3::ZERO);
    let (min_distance, max_distance, attenuation_model) = options
        .attenuation
        .clone()
        .map(|attenuation| {
            (
                attenuation.min_distance,
                attenuation.max_distance,
                attenuation.model,
            )
        })
        .unwrap_or((1.0, 100.0, AttenuationModel::Linear));

    let state = world.resource_mut::<AudioState>();
    let default_voice = VirtualVoice {
        id: VoiceId(0),
        position: voice_position,
        velocity: Vec3::ZERO,
        volume: options.volume,
        pitch: options.pitch,
        pan: options.pan,
        priority: options.priority,
        min_distance,
        max_distance,
        attenuation_model,
        state: VoiceState::Playing,
        bus: options.bus,
        playback_position: start_frame,
    };

    let voice_id = match state.voice_pool.allocate(default_voice) {
        Some(id) => id,
        None => {
            set_last_error("voice pool at capacity");
            return Err(StatusCode::InternalError);
        }
    };

    if state
        .command_tx
        .send(AudioCommand::PlayVoice {
            voice_id,
            source: clip.source,
            bus: options.bus,
            priority: options.priority,
            clip_data: clip.data,
            clip_sample_rate: clip.sample_rate,
            clip_channels: clip.channels,
            start_frame,
            fade_in_samples,
            volume: options.volume,
            pitch: options.pitch,
            pan: options.pan,
            looping: options.looping,
            spatial,
        })
        .is_err()
    {
        state.voice_pool.free(voice_id);
        set_last_error("audio command channel closed");
        return Err(StatusCode::InternalError);
    }

    if let Some(source_key) = track_source {
        state
            .tracked_audio_sources
            .entry(source_key)
            .or_default()
            .push(voice_id);
    }

    Ok(voice_id)
}
