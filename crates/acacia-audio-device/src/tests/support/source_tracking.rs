use crate::state::{AudioSourceKey, AudioState};
use acacia_audio_core::AudioVoiceId;

pub fn track_source(state: &mut AudioState, key: AudioSourceKey, voices: Vec<AudioVoiceId>) {
    let prepared = state
        .tracked_audio_sources
        .prepare(std::iter::repeat_n(key, voices.len()), &state.memory())
        .unwrap();
    state.tracked_audio_sources.commit(prepared);
    for voice in voices {
        state.tracked_audio_sources.push(&key, voice);
    }
}
