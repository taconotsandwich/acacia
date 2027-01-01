use super::*;
use acacia_audio_clock::AudioFade;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_core::{AudioClip, AudioError};

#[test]
fn cancelling_a_transition_refuses_while_the_pool_cannot_take_its_sources_back() {
    let config = AudioMixerSettings {
        physical_voices: 2,
        virtual_voices: 2,
        ..Default::default()
    };
    let (tx, _rx) = crossbeam_channel::bounded(8);
    let mut state = AudioState::new(tx, &config);
    let clip = AudioClip::buffered(Arc::from([0.25; 480]), 48_000, 1, 480, 0.01);
    let old = [
        state.play(&clip, &AudioPlayOptions::default()).unwrap(),
        state.play(&clip, &AudioPlayOptions::default()).unwrap(),
    ];
    let (replacements, progress) = state
        .transition_event_group(
            &old,
            &[(&clip, AudioPlayOptions::default())],
            false,
            false,
            AudioFade::IMMEDIATE,
            Default::default(),
            acacia_audio_mixer::event::AudioTransitionLatePolicy::WaitForReady,
            false,
            None,
        )
        .unwrap();
    let other = state.play(&clip, &AudioPlayOptions::default()).unwrap();
    assert_eq!(state.voice_pool.virtual_count(), 2);

    assert!(matches!(
        state.cancel_event_group(old.iter().copied(), replacements.iter().copied(), &progress),
        Err(AudioError::NoVoiceSlot)
    ));

    state.voice_pool.free(other);
    assert!(
        state
            .cancel_event_group(old.iter().copied(), replacements.iter().copied(), &progress)
            .unwrap()
    );
    let restored: Vec<_> = state.voice_pool.virtual_voices.iter().map(|voice| voice.id).collect();
    assert_eq!(restored.len(), 2);
    assert!(old.iter().all(|id| restored.contains(id)));
}
