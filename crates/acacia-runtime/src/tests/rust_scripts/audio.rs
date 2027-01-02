#[path = "fixtures/audio.rs"]
mod script_fixture;
use crate::rust_scripts::{run_native_boot_attach, wire_native_rust_scripts};
use acacia_audio::engine::AudioClockInternal as _;
use acacia_audio::engine::{AudioMixerInternal as _, AudioState};
use acacia_audio::{
    Audio, AudioBeatEvent, AudioBusId, AudioClock, AudioDevices, AudioEffectConfig, AudioEvents, AudioInput,
    AudioMixer, AudioMixerSettings, BeatClock, DspClock,
};
use acacia_audio_mixer::config::AudioMasterConfig;
use acacia_audio_mixer::mixer::state::MixerEngine;
use acacia_script_fields::PendingScriptFields;
use std::sync::Arc;

#[test]
fn audio_script_plays_changes_effects_and_reads_host_notices() {
    let _guard = super::fixtures::lock_fixtures();
    let mut app = super::fixture_app();
    script_fixture::script_audio_plugin_reset();
    let config = AudioMixerSettings {
        master: AudioMasterConfig {
            effects: vec![AudioEffectConfig::Gain { gain_db: 0.0 }],
            ..Default::default()
        },
        ..Default::default()
    };
    let mut engine = MixerEngine::new_from_config(&config);
    let (sender, receiver) = crossbeam_channel::bounded(16);
    let state = AudioState::new(sender, &config);
    let mixer = AudioMixer::new(state.mixer_parts(), &config).unwrap();
    let clock = Arc::new(DspClock::new(config.sample_rate));
    app.add_resource(state.into_audio());
    app.add_resource(mixer);
    app.add_resource(AudioClock::from_dsp(clock.clone()));
    app.add_resource(BeatClock::new(clock));
    let events = AudioEvents::new(AudioState::of(&app.world.resource::<Audio>()), 512, 0x6163_6163_6961).unwrap();
    app.add_resource(events);
    app.add_resource(config);
    app.add_resource(AudioInput::default());
    app.add_resource(AudioDevices::default());
    app.add_event::<AudioBeatEvent>();
    wire_native_rust_scripts(&mut app).unwrap();
    PendingScriptFields::register(&mut app.world);
    let entity = app.world.spawn();
    let mut pending = PendingScriptFields::default();
    pending.insert_authored_fields_with_enabled(
        "acacia_runtime::AudioProbe".into(),
        acacia_binary::binary_value::encode_table(&acacia_binary::Table::new()).unwrap(),
        true,
    );
    app.world.add_component(entity, pending);
    run_native_boot_attach(&mut app).unwrap();
    app.world.send_event(AudioBeatEvent {
        beat: 26.0,
        bar: 7,
        beat_in_bar: 2,
        dsp_sample: 624_000,
    });
    app.run_once();
    assert_eq!(script_fixture::script_audio_plugin_starts(), 1);
    assert_eq!(script_fixture::script_audio_plugin_beats(), 1);
    assert_eq!(
        AudioState::of(&app.world.resource::<Audio>())
            .voice_pool
            .virtual_count(),
        1
    );
    assert_eq!(
        app.world
            .resource::<AudioMixer>()
            .bus(AudioBusId::MASTER)
            .unwrap()
            .effects[0]
            .as_ref()
            .unwrap()
            .values[0]
            .float(),
        Some(-6.0)
    );
    for command in receiver.try_iter() {
        engine.apply_command(command).unwrap();
    }
    let mut output = [0.0; 16];
    engine.render(&mut output, 8, 2, 48_000);
    assert!(
        output
            .iter()
            .all(|sample| sample.is_finite() && *sample > 0.1 && *sample < 0.3)
    );
    app.run_once();
    assert_eq!(script_fixture::script_audio_plugin_beats(), 1);
    drop(engine);
}

#[test]
fn audio_script_controls_bus_volume_mute_solo_and_pause_through_script_mixer() {
    let _guard = super::fixtures::lock_fixtures();
    let mut app = super::fixture_app();
    script_fixture::script_audio_plugin_reset();
    let config = AudioMixerSettings::default();
    let mut engine = MixerEngine::new_from_config(&config);
    let (sender, receiver) = crossbeam_channel::bounded(16);
    let state = AudioState::new(sender, &config);
    let mixer = AudioMixer::new(state.mixer_parts(), &config).unwrap();
    app.add_resource(state.into_audio());
    app.add_resource(mixer);
    wire_native_rust_scripts(&mut app).unwrap();
    PendingScriptFields::register(&mut app.world);
    let entity = app.world.spawn();
    let mut pending = PendingScriptFields::default();
    pending.insert_authored_fields_with_enabled(
        "acacia_runtime::AudioMixerBusProbe".into(),
        acacia_binary::binary_value::encode_table(&acacia_binary::Table::new()).unwrap(),
        true,
    );
    app.world.add_component(entity, pending);
    run_native_boot_attach(&mut app).unwrap();
    app.run_once();
    assert_eq!(script_fixture::script_audio_mixer_bus_updates(), 1);
    let mixer = app.world.resource::<AudioMixer>();
    assert_eq!(mixer.bus_volume(AudioBusId::MUSIC), Some(0.25));
    assert_eq!(mixer.bus_muted(AudioBusId::MUSIC), Some(true));
    assert_eq!(mixer.bus_soloed(AudioBusId::MUSIC), Some(true));
    assert_eq!(mixer.bus_paused(AudioBusId::MUSIC), Some(true));
    let mut applied = 0usize;
    for command in receiver.try_iter() {
        engine.apply_command(command).unwrap();
        applied += 1;
    }
    assert_eq!(applied, 4);
    drop(engine);
}
