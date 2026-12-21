use super::*;
use acacia_audio_device::{Audio, AudioState};
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_audio_spatial::schema::AudioReflectSettings;
use acacia_scripting_core::ffi::world_ptr::enter_world;

#[test]
fn the_settings_cross_the_abi_and_bad_ones_stay_out() {
    let (sender, _receiver) = crossbeam_channel::bounded(8);
    let mut world = acacia_ecs::world::World::new();
    world.insert_resource(AudioState::new(sender, &AudioMixerSettings::default()).into_audio());
    let (status, settings, refused) = enter_world(&mut world, |scope| {
        let status = acacia_audio_reflect_set_settings(1, 3, 40, 80.0, -6.0);
        let settings = scope.with_mut(|world| *AudioState::of(&world.resource::<Audio>()).reflection_settings());
        let refused = acacia_audio_reflect_set_settings(1, 9, 40, 80.0, -6.0);
        (status, settings, refused)
    })
    .expect("no world is bound");
    let kept = *AudioState::of(&world.resource::<Audio>()).reflection_settings();
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(
        settings,
        AudioReflectSettings {
            enabled: true,
            max_order: 3,
            max_reflections: 40,
            max_distance: 80.0,
            level_db: -6.0,
        }
    );
    assert_ne!(refused, StatusCode::Ok);
    assert_eq!(kept, settings);
}
