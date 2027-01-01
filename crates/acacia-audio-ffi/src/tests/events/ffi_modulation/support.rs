use acacia_audio_clock::AudioClock;
use acacia_audio_clock::AudioClockInternal as _;
use acacia_audio_device::{Audio, AudioMixer, AudioState};
use acacia_audio_mixer::{command::AudioCommand, config::AudioMixerSettings};
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;
use acacia_ecs::World;
use acacia_ffi_abi::Out;
use acacia_scripting_core::StatusCode;
use crossbeam_channel::Receiver;

fn world_with_audio_state(config: &AudioMixerSettings) -> (World, Receiver<AudioCommand>) {
    let mut world = World::new();
    let (tx, rx) = crossbeam_channel::bounded(config.command_queue_capacity);
    world.insert_resource(AudioState::new(tx, config).into_audio());
    (world, rx)
}

pub fn voice_world() -> (World, Receiver<AudioCommand>) {
    world_with_audio_state(&AudioMixerSettings::default())
}

pub fn mixer_world() -> (World, Receiver<AudioCommand>) {
    let config = AudioMixerSettings::default();
    let (mut world, rx) = world_with_audio_state(&config);
    let mixer = AudioMixer::new(AudioState::of(&world.resource::<Audio>()).mixer_parts(), &config).unwrap();
    world.insert_resource(mixer);
    (world, rx)
}

pub fn audio_world_with_queue_capacity(capacity: usize) -> (World, Receiver<AudioCommand>) {
    audio_world_with_config(AudioMixerSettings {
        command_queue_capacity: capacity,
        ..AudioMixerSettings::default()
    })
}

pub fn audio_world_with_config(config: AudioMixerSettings) -> (World, Receiver<AudioCommand>) {
    let (mut world, rx) = world_with_audio_state(&config);
    let mixer = AudioMixer::new(AudioState::of(&world.resource::<Audio>()).mixer_parts(), &config).unwrap();
    world.insert_resource(mixer);
    let clock = AudioState::of(&world.resource::<Audio>()).clock_handle();
    world.insert_resource(AudioClock::from_dsp(clock));
    world.insert_resource(config);
    (world, rx)
}

pub fn kept<T: Copy>(before: T, export: impl FnOnce(Out<'_, T>) -> StatusCode) -> (StatusCode, T) {
    let mut out = before;
    let status = export(Out::from(&mut out));
    (status, out)
}
