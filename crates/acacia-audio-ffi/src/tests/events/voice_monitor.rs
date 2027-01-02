use acacia_audio_core::AudioClip;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_device::{Audio, AudioState};
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_audio_mixer::mixer::state::MixerEngine;
use acacia_audio_mixer::state::options::AudioPlayOptions;
use std::sync::Arc;

#[test]
fn managed_position_survives_completion_until_game_side_reconciliation() {
    use crate::device::voice::{acacia_audio_voice_get_position, acacia_audio_voice_get_state};
    use acacia_scripting_core::ffi::world_ptr::enter_world;

    let config = AudioMixerSettings::default();
    let mut engine = MixerEngine::new_from_config(&config);
    let (sender, receiver) = crossbeam_channel::bounded(8);
    let mut state = AudioState::new(sender, &config);
    let clip = AudioClip::buffered(Arc::from([0.0; 2]), 48_000, 1, 2, 0.0);
    let voice = state.play(&clip, &AudioPlayOptions::default()).unwrap();
    let mut world = acacia_ecs::world::World::new();
    world.insert_resource(state.into_audio());
    enter_world(&mut world, |scope| {
        assert_eq!(acacia_audio_voice_get_state(voice.raw()), 1);
        engine.apply_command(receiver.recv().unwrap()).unwrap();
        engine.render(&mut [0.0; 8], 4, 2, 48_000);
        assert_eq!(acacia_audio_voice_get_state(voice.raw()), 0);
        assert_eq!(acacia_audio_voice_get_position(voice.raw()), 2.0 / 48_000.0);

        scope.with_mut(|world| AudioState::of_mut(&mut world.resource_mut::<Audio>()).reconcile_voices());
        assert!(acacia_audio_voice_get_position(voice.raw()).is_nan());
    })
    .expect("no world is bound");
}
