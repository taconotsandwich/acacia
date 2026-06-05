use acacia_audio::{AudioCommand, AudioState, VoiceId, VoiceState};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::StatusCode;

fn validate_non_negative_finite(value: f32, name: &str) -> Result<(), StatusCode> {
    if !value.is_finite() || value < 0.0 {
        set_last_error(&format!("{name} must be non-negative and finite"));
        return Err(StatusCode::InvalidArgument);
    }
    Ok(())
}

fn validate_positive_finite(value: f32, name: &str) -> Result<(), StatusCode> {
    if !value.is_finite() || value <= 0.0 {
        set_last_error(&format!("{name} must be positive and finite"));
        return Err(StatusCode::InvalidArgument);
    }
    Ok(())
}

fn validate_pan(value: f32) -> Result<(), StatusCode> {
    if !value.is_finite() || !(-1.0..=1.0).contains(&value) {
        set_last_error("pan must be finite and in the range -1..=1");
        return Err(StatusCode::InvalidArgument);
    }
    Ok(())
}

/// Stop a voice with optional fade-out.
#[no_mangle]
pub extern "C" fn acacia_audio_voice_stop(voice_id: u32, fade_ms: u32) -> StatusCode {
    match with_world_mut(|world| {
        let state = world.resource_mut::<AudioState>();
        if state
            .command_tx
            .send(AudioCommand::StopVoice {
                voice_id: VoiceId(voice_id),
                fade_ms,
            })
            .is_err()
        {
            set_last_error("audio command channel closed");
            return StatusCode::InternalError;
        }
        if let Some(voice) = state
            .voice_pool
            .virtual_voices
            .iter_mut()
            .find(|voice| voice.id == VoiceId(voice_id))
        {
            voice.state = if fade_ms == 0 {
                VoiceState::Inactive
            } else {
                VoiceState::Stopping
            };
        }
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Pause a voice.
#[no_mangle]
pub extern "C" fn acacia_audio_voice_pause(voice_id: u32) -> StatusCode {
    match with_world_mut(|world| {
        let state = world.resource_mut::<AudioState>();
        if state
            .command_tx
            .send(AudioCommand::PauseVoice {
                voice_id: VoiceId(voice_id),
            })
            .is_err()
        {
            set_last_error("audio command channel closed");
            return StatusCode::InternalError;
        }
        if let Some(voice) = state
            .voice_pool
            .virtual_voices
            .iter_mut()
            .find(|voice| voice.id == VoiceId(voice_id))
        {
            voice.state = VoiceState::Paused;
        }
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Resume a paused voice.
#[no_mangle]
pub extern "C" fn acacia_audio_voice_resume(voice_id: u32) -> StatusCode {
    match with_world_mut(|world| {
        let state = world.resource_mut::<AudioState>();
        if state
            .command_tx
            .send(AudioCommand::ResumeVoice {
                voice_id: VoiceId(voice_id),
            })
            .is_err()
        {
            set_last_error("audio command channel closed");
            return StatusCode::InternalError;
        }
        if let Some(voice) = state
            .voice_pool
            .virtual_voices
            .iter_mut()
            .find(|voice| voice.id == VoiceId(voice_id))
        {
            if voice.state == VoiceState::Paused {
                voice.state = VoiceState::Playing;
            }
        }
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Set voice volume.
#[no_mangle]
pub extern "C" fn acacia_audio_voice_set_volume(voice_id: u32, volume: f32) -> StatusCode {
    if let Err(status) = validate_non_negative_finite(volume, "voice volume") {
        return status;
    }
    match with_world_mut(|world| {
        let state = world.resource_mut::<AudioState>();
        if state
            .command_tx
            .send(AudioCommand::SetVoiceVolume {
                voice_id: VoiceId(voice_id),
                volume,
                fade_ms: 0,
            })
            .is_err()
        {
            set_last_error("audio command channel closed");
            return StatusCode::InternalError;
        }
        if let Some(voice) = state
            .voice_pool
            .virtual_voices
            .iter_mut()
            .find(|voice| voice.id == VoiceId(voice_id))
        {
            voice.volume = volume;
        }
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Set voice pitch multiplier.
#[no_mangle]
pub extern "C" fn acacia_audio_voice_set_pitch(voice_id: u32, pitch: f32) -> StatusCode {
    if let Err(status) = validate_positive_finite(pitch, "voice pitch") {
        return status;
    }
    match with_world_mut(|world| {
        let state = world.resource_mut::<AudioState>();
        if state
            .command_tx
            .send(AudioCommand::SetVoicePitch {
                voice_id: VoiceId(voice_id),
                pitch,
            })
            .is_err()
        {
            set_last_error("audio command channel closed");
            return StatusCode::InternalError;
        }
        if let Some(voice) = state
            .voice_pool
            .virtual_voices
            .iter_mut()
            .find(|voice| voice.id == VoiceId(voice_id))
        {
            voice.pitch = pitch;
        }
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Set voice stereo pan.
#[no_mangle]
pub extern "C" fn acacia_audio_voice_set_pan(voice_id: u32, pan: f32) -> StatusCode {
    if let Err(status) = validate_pan(pan) {
        return status;
    }
    match with_world_mut(|world| {
        let state = world.resource_mut::<AudioState>();
        if state
            .command_tx
            .send(AudioCommand::SetVoicePan {
                voice_id: VoiceId(voice_id),
                pan,
            })
            .is_err()
        {
            set_last_error("audio command channel closed");
            return StatusCode::InternalError;
        }
        if let Some(voice) = state
            .voice_pool
            .virtual_voices
            .iter_mut()
            .find(|voice| voice.id == VoiceId(voice_id))
        {
            voice.pan = pan;
        }
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Check if a voice has finished playback.
/// Returns 0 if still playing, 1 if finished/inactive, 2 if not found.
/// Callers that only need a playing/not-playing probe can treat nonzero as
/// not playing; callers that need diagnostics can distinguish inactive from
/// unknown voice ids.
#[no_mangle]
pub extern "C" fn acacia_audio_voice_is_finished(voice_id: u32) -> u8 {
    with_world(|world| {
        let state = world.resource::<AudioState>();
        let id = VoiceId(voice_id);
        match state.voice_pool.virtual_voices.iter().find(|v| v.id == id) {
            Some(v) => {
                if v.state == VoiceState::Inactive {
                    1u8
                } else {
                    0u8
                }
            }
            None => 2u8,
        }
    })
    .unwrap_or(2)
}

/// Get voice volume. Returns NaN if voice not found or no world pointer.
#[no_mangle]
pub extern "C" fn acacia_audio_voice_get_volume(voice_id: u32) -> f32 {
    match with_world(|world| {
        let state = world.resource::<AudioState>();
        state
            .voice_pool
            .virtual_voices
            .iter()
            .find(|v| v.id == VoiceId(voice_id))
            .map(|v| v.volume)
    }) {
        Some(Some(volume)) => volume,
        Some(None) => {
            set_last_error("audio voice not found");
            f32::NAN
        }
        None => {
            set_last_error("no world pointer set");
            f32::NAN
        }
    }
}

/// Get voice pitch multiplier. Returns NaN if voice not found or no world pointer.
#[no_mangle]
pub extern "C" fn acacia_audio_voice_get_pitch(voice_id: u32) -> f32 {
    match with_world(|world| {
        let state = world.resource::<AudioState>();
        state
            .voice_pool
            .virtual_voices
            .iter()
            .find(|v| v.id == VoiceId(voice_id))
            .map(|v| v.pitch)
    }) {
        Some(Some(pitch)) => pitch,
        Some(None) => {
            set_last_error("audio voice not found");
            f32::NAN
        }
        None => {
            set_last_error("no world pointer set");
            f32::NAN
        }
    }
}

/// Get voice stereo pan. Returns NaN if voice not found or no world pointer.
#[no_mangle]
pub extern "C" fn acacia_audio_voice_get_pan(voice_id: u32) -> f32 {
    match with_world(|world| {
        let state = world.resource::<AudioState>();
        state
            .voice_pool
            .virtual_voices
            .iter()
            .find(|v| v.id == VoiceId(voice_id))
            .map(|v| v.pan)
    }) {
        Some(Some(pan)) => pan,
        Some(None) => {
            set_last_error("audio voice not found");
            f32::NAN
        }
        None => {
            set_last_error("no world pointer set");
            f32::NAN
        }
    }
}

/// Get voice playback state.
#[no_mangle]
pub extern "C" fn acacia_audio_voice_get_state(voice_id: u32) -> u8 {
    with_world(|world| {
        let state = world.resource::<AudioState>();
        let id = VoiceId(voice_id);
        match state.voice_pool.virtual_voices.iter().find(|v| v.id == id) {
            Some(v) => match v.state {
                VoiceState::Playing => 1,
                VoiceState::Paused => 2,
                VoiceState::Stopping => 3,
                VoiceState::Virtualized => 4,
                VoiceState::Inactive => 5,
            },
            None => 0,
        }
    })
    .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use acacia_ecs::world::World;

    use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};

    use super::*;

    fn setup_world() -> (World, crossbeam_channel::Receiver<AudioCommand>) {
        let mut world = World::new();
        let (tx, rx) = crossbeam_channel::unbounded();
        world.insert_resource(AudioState {
            command_tx: tx,
            voice_pool: acacia_audio::VoicePool::new(64),
            tracked_audio_sources: std::collections::HashMap::new(),
        });
        (world, rx)
    }

    #[test]
    fn voice_stop_sends_command() {
        let (mut world, rx) = setup_world();
        set_world_ptr(&mut world as *mut World);
        let status = acacia_audio_voice_stop(42, 100);
        assert_eq!(status, StatusCode::Ok);
        let cmd = rx.try_recv().unwrap();
        assert!(matches!(
            cmd,
            AudioCommand::StopVoice {
                voice_id: VoiceId(42),
                fade_ms: 100
            }
        ));
        clear_world_ptr();
    }

    #[test]
    fn voice_pause_sends_command() {
        let (mut world, rx) = setup_world();
        set_world_ptr(&mut world as *mut World);
        let status = acacia_audio_voice_pause(7);
        assert_eq!(status, StatusCode::Ok);
        let cmd = rx.try_recv().unwrap();
        assert!(matches!(
            cmd,
            AudioCommand::PauseVoice {
                voice_id: VoiceId(7)
            }
        ));
        clear_world_ptr();
    }

    #[test]
    fn voice_resume_sends_command() {
        let (mut world, rx) = setup_world();
        set_world_ptr(&mut world as *mut World);
        let status = acacia_audio_voice_resume(7);
        assert_eq!(status, StatusCode::Ok);
        let cmd = rx.try_recv().unwrap();
        assert!(matches!(
            cmd,
            AudioCommand::ResumeVoice {
                voice_id: VoiceId(7)
            }
        ));
        clear_world_ptr();
    }

    #[test]
    fn voice_set_volume_sends_command() {
        let (mut world, rx) = setup_world();
        set_world_ptr(&mut world as *mut World);
        let status = acacia_audio_voice_set_volume(5, 0.75);
        assert_eq!(status, StatusCode::Ok);
        let cmd = rx.try_recv().unwrap();
        assert!(matches!(
            cmd,
            AudioCommand::SetVoiceVolume {
                voice_id: VoiceId(5),
                ..
            }
        ));
        clear_world_ptr();
    }

    #[test]
    fn voice_set_pitch_sends_command() {
        let (mut world, rx) = setup_world();
        set_world_ptr(&mut world as *mut World);
        let status = acacia_audio_voice_set_pitch(5, 1.5);
        assert_eq!(status, StatusCode::Ok);
        let cmd = rx.try_recv().unwrap();
        assert!(matches!(
            cmd,
            AudioCommand::SetVoicePitch {
                voice_id: VoiceId(5),
                ..
            }
        ));
        clear_world_ptr();
    }

    #[test]
    fn voice_is_finished_not_found_returns_two() {
        let (mut world, _rx) = setup_world();
        set_world_ptr(&mut world as *mut World);
        assert_eq!(acacia_audio_voice_is_finished(999), 2);
        clear_world_ptr();
    }

    #[test]
    fn voice_is_finished_active_returns_false() {
        let (mut world, _rx) = setup_world();
        set_world_ptr(&mut world as *mut World);

        // Allocate a voice through the pool
        with_world_mut(|world| {
            let state = world.resource_mut::<AudioState>();
            let voice = acacia_audio::VirtualVoice {
                id: VoiceId(0),
                position: glam::Vec3::ZERO,
                velocity: glam::Vec3::ZERO,
                volume: 1.0,
                pitch: 1.0,
                pan: 0.0,
                priority: 128,
                min_distance: 1.0,
                max_distance: 100.0,
                attenuation_model: acacia_audio::AttenuationModel::Linear,
                state: VoiceState::Playing,
                bus: acacia_audio::BusId(1),
                playback_position: 0,
            };
            state.voice_pool.allocate(voice);
        });

        assert_eq!(acacia_audio_voice_is_finished(0), 0);
        clear_world_ptr();
    }

    #[test]
    fn no_world_voice_stop_returns_error() {
        clear_world_ptr();
        assert_eq!(acacia_audio_voice_stop(1, 0), StatusCode::InternalError);
    }

    #[test]
    fn no_world_voice_is_finished_returns_not_found() {
        clear_world_ptr();
        assert_eq!(acacia_audio_voice_is_finished(1), 2);
    }

    #[test]
    fn voice_get_volume_returns_value() {
        let (mut world, _rx) = setup_world();
        set_world_ptr(&mut world as *mut World);
        let allocated_id = with_world_mut(|world| {
            let state = world.resource_mut::<AudioState>();
            let voice = acacia_audio::VirtualVoice {
                id: VoiceId(0),
                position: glam::Vec3::ZERO,
                velocity: glam::Vec3::ZERO,
                volume: 0.75,
                pitch: 1.0,
                pan: 0.0,
                priority: 128,
                min_distance: 1.0,
                max_distance: 100.0,
                attenuation_model: acacia_audio::AttenuationModel::Linear,
                state: VoiceState::Playing,
                bus: acacia_audio::BusId(1),
                playback_position: 0,
            };
            state.voice_pool.allocate(voice)
        })
        .unwrap()
        .unwrap();
        assert!((acacia_audio_voice_get_volume(allocated_id.0) - 0.75).abs() < f32::EPSILON);
        clear_world_ptr();
    }

    #[test]
    fn voice_get_volume_not_found_returns_nan() {
        let (mut world, _rx) = setup_world();
        set_world_ptr(&mut world as *mut World);
        assert!(acacia_audio_voice_get_volume(999).is_nan());
        clear_world_ptr();
    }

    #[test]
    fn voice_not_found_returns_2() {
        let (mut world, _rx) = setup_world();
        set_world_ptr(&mut world as *mut World);
        let result = acacia_audio_voice_is_finished(12345);
        assert_eq!(result, 2);
        clear_world_ptr();
    }

    #[test]
    fn send_error_returns_internal_error() {
        let mut world = World::new();
        let (tx, rx) = crossbeam_channel::unbounded();
        world.insert_resource(AudioState {
            command_tx: tx,
            voice_pool: acacia_audio::VoicePool::new(64),
            tracked_audio_sources: std::collections::HashMap::new(),
        });
        drop(rx);

        set_world_ptr(&mut world as *mut World);

        let status = acacia_audio_voice_stop(1, 0);
        assert_eq!(status, StatusCode::InternalError);

        let status = acacia_audio_voice_pause(1);
        assert_eq!(status, StatusCode::InternalError);

        let status = acacia_audio_voice_resume(1);
        assert_eq!(status, StatusCode::InternalError);

        let status = acacia_audio_voice_set_volume(1, 0.5);
        assert_eq!(status, StatusCode::InternalError);

        let status = acacia_audio_voice_set_pitch(1, 1.5);
        assert_eq!(status, StatusCode::InternalError);

        clear_world_ptr();
    }

    #[test]
    fn voice_get_pitch_returns_value() {
        let (mut world, _rx) = setup_world();
        set_world_ptr(&mut world as *mut World);
        let allocated_id = with_world_mut(|world| {
            let state = world.resource_mut::<AudioState>();
            let voice = acacia_audio::VirtualVoice {
                id: VoiceId(0),
                position: glam::Vec3::ZERO,
                velocity: glam::Vec3::ZERO,
                volume: 1.0,
                pitch: 2.0,
                pan: 0.0,
                priority: 128,
                min_distance: 1.0,
                max_distance: 100.0,
                attenuation_model: acacia_audio::AttenuationModel::Linear,
                state: VoiceState::Playing,
                bus: acacia_audio::BusId(1),
                playback_position: 0,
            };
            state.voice_pool.allocate(voice)
        })
        .unwrap()
        .unwrap();
        assert!((acacia_audio_voice_get_pitch(allocated_id.0) - 2.0).abs() < f32::EPSILON);
        clear_world_ptr();
    }
}
