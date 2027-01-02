use super::*;
use acacia_app::SettingsProvider;
use acacia_audio_device::AudioMixer;
use acacia_audio_device::AudioState;
use acacia_audio_mixer::config::AudioMixerSettings;

#[test]
fn settings_reach_controls_in_a_world_without_the_audio_plugin() {
    let initial = mixer(None, None);
    let (sender, receiver) = crossbeam_channel::bounded(64);
    let state = AudioState::new(sender, &initial);
    let control = AudioMixer::new(state.mixer_parts(), &initial).unwrap();
    let music = control.find_bus("Music").unwrap();
    let mut world = acacia_ecs::World::new();
    world.insert_resource(initial.clone());
    world.insert_resource(state.into_audio());
    world.insert_resource(control);
    let mut changed = initial;
    changed.buses[0].hdr = Some(window());
    changed.prepare_apply(&world).unwrap()(&mut world);
    assert_eq!(world.resource::<AudioMixerSettings>().buses[0].hdr, Some(window()));
    assert!(receiver.try_iter().any(|command| matches!(command,
        acacia_audio_mixer::command::AudioCommand::Mix(acacia_audio_mixer::command::MixCommand::SetBusHdr { bus, config }) if bus == music && config == Some(window()))));
}
