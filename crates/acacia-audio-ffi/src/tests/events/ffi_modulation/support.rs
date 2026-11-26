use acacia_audio_clock::AudioClock;
use acacia_audio_device::{AudioMixer, AudioState};
use acacia_audio_mixer::{command::AudioCommand, config::AudioConfig};
use acacia_ecs::World;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::Out;
use crossbeam_channel::Receiver;

fn world_with_audio_state(config: &AudioConfig) -> (World, Receiver<AudioCommand>) {
    let mut world = World::new();
    let (tx, rx) = crossbeam_channel::bounded(config.command_queue_capacity);
    world.insert_resource(AudioState::new(tx, config));
    (world, rx)
}

pub fn voice_world() -> (World, Receiver<AudioCommand>) {
    world_with_audio_state(&AudioConfig::default())
}

pub fn mixer_world() -> (World, Receiver<AudioCommand>) {
    let config = AudioConfig::default();
    let (mut world, rx) = world_with_audio_state(&config);
    let mixer = AudioMixer::new(world.resource::<AudioState>().mixer_parts(), &config).unwrap();
    world.insert_resource(mixer);
    (world, rx)
}

pub fn audio_world_with_queue_capacity(capacity: usize) -> (World, Receiver<AudioCommand>) {
    audio_world_with_config(AudioConfig {
        command_queue_capacity: capacity,
        ..AudioConfig::default()
    })
}

pub fn audio_world_with_config(config: AudioConfig) -> (World, Receiver<AudioCommand>) {
    let (mut world, rx) = world_with_audio_state(&config);
    let mixer = AudioMixer::new(world.resource::<AudioState>().mixer_parts(), &config).unwrap();
    world.insert_resource(mixer);
    let clock = world.resource::<AudioState>().clock_handle();
    world.insert_resource(AudioClock(clock));
    world.insert_resource(config);
    (world, rx)
}

pub fn kept<T: Copy>(before: T, export: impl FnOnce(Out<'_, T>) -> StatusCode) -> (StatusCode, T) {
    let mut out = before;
    let status = export(Out::from(&mut out));
    (status, out)
}
