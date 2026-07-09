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
mod tests;
