//! What a source component does to the voices it started, for the C exports
//! and the script calls of the component.

use acacia_audio_clock::AudioFade;
use acacia_audio_core::{AudioError, AudioVoiceId};
use acacia_audio_voice::voice::source::AudioPlaybackState;

use crate::state::source_tracking::AudioSourceTrackingBoundary2Internal as _;
use crate::{AudioSourceKey, AudioState};

/// Stop `voices` of source `key` with `fade`, and forget each one stopped.
/// Answers those, and the error that kept the rest from stopping.
pub fn stop_voices(
    state: &mut AudioState,
    key: AudioSourceKey,
    voices: &[AudioVoiceId],
    fade: AudioFade,
) -> (Vec<AudioVoiceId>, Result<(), AudioError>) {
    let mut stopped = Vec::new();
    let mut result = Ok(());
    for &voice in voices {
        if let Err(error) = state.stop(voice, fade) {
            result = Err(error);
            break;
        }
        state.voice_pool.free(voice);
        stopped.push(voice);
    }
    if let Some(tracked) = state.tracked_audio_sources.get_mut(&key) {
        tracked.retain(|voice| !stopped.contains(voice));
        if tracked.is_empty() {
            state.tracked_audio_sources.remove(&key);
        }
    }
    (stopped, result)
}

/// Pause each of `voices` that plays.
pub fn pause_voices(state: &mut AudioState, voices: &[AudioVoiceId]) -> Result<(), AudioError> {
    for &voice in voices {
        if !matches!(
            state.voice_state(voice),
            AudioPlaybackState::Paused | AudioPlaybackState::Invalid
        ) {
            state.pause(voice)?;
        }
    }
    Ok(())
}

/// Resume each of `voices` that is paused.
pub fn resume_voices(state: &mut AudioState, voices: &[AudioVoiceId]) -> Result<(), AudioError> {
    for &voice in voices {
        if state.voice_state(voice) == AudioPlaybackState::Paused {
            state.resume(voice)?;
        }
    }
    Ok(())
}
