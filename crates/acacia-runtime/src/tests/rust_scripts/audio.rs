use super::{build_fixture, read_counter, reset_counters};
use crate::rust_scripts::{run_native_boot_attach, wire_native_rust_scripts};
use acacia_app::App;
use acacia_audio::testing::MixerEngine;
use acacia_audio::{
    AudioClock, AudioConfig, AudioEvents, AudioMixer, AudioNotice, AudioState, BeatClock, BusId,
    DspClock,
};
use acacia_scripting_core::PendingScriptFields;
use std::sync::Arc;

#[test]
fn audio_script_plays_changes_effects_and_reads_host_notices() {
    let _guard = crate::tests::lock_native_plugin_fixture();
    let fixture = build_fixture("script-audio-plugin");
    let mut app = App::new();
    app.load_dylib_plugin(&fixture).unwrap();
    reset_counters(&app, "script_audio_plugin", b"script_audio_plugin_reset\0");
    let config = AudioConfig::default();
    let mut engine = MixerEngine::new_from_config(&config);
    let (sender, receiver) = crossbeam_channel::bounded(16);
    let state = AudioState::new(sender, &config);
    let mixer = AudioMixer::new(&state, &config).unwrap();
    let clock = Arc::new(DspClock::new(config.sample_rate));
    app.add_resource(state);
    app.add_resource(mixer);
    app.add_resource(AudioClock(clock.clone()));
    app.add_resource(BeatClock::new(clock));
    app.add_resource(AudioEvents::default());
    app.add_resource(config);
    app.add_event::<AudioNotice>();
    wire_native_rust_scripts(&mut app, &[]).unwrap();
    PendingScriptFields::register(&mut app.world);
    let entity = app.world.spawn();
    let mut pending = PendingScriptFields::default();
    pending.insert_authored_fields_with_enabled(
        "script_audio_plugin::AudioProbe".into(),
        acacia_scripting_core::field_tlv::encode_fields(&[]),
        true,
    );
    app.world.add_component(entity, pending);
    run_native_boot_attach(&mut app).unwrap();
    app.world.send_event(AudioNotice::Beat {
        beat: 26.0,
        bar: 7,
        beat_in_bar: 2,
        dsp_sample: 624_000,
    });
    app.run_once();
    assert_eq!(
        read_counter(&app, "script_audio_plugin", b"script_audio_plugin_starts\0"),
        1
    );
    assert_eq!(
        read_counter(&app, "script_audio_plugin", b"script_audio_plugin_beats\0"),
        1
    );
    assert_eq!(
        app.world
            .resource::<AudioState>()
            .voice_pool
            .virtual_count(),
        1
    );
    assert_eq!(
        app.world
            .resource::<AudioMixer>()
            .bus(BusId(0))
            .unwrap()
            .effects[0]
            .as_ref()
            .unwrap()
            .values[0],
        -6.0
    );
    for command in receiver.try_iter() {
        engine.apply_command(command).unwrap();
    }
    let mut output = [0.0; 16];
    engine.render(&mut output, 8, 2, 48_000);
    assert!(output
        .iter()
        .all(|sample| sample.is_finite() && *sample > 0.1 && *sample < 0.3));
    app.run_once();
    assert_eq!(
        read_counter(&app, "script_audio_plugin", b"script_audio_plugin_beats\0"),
        1
    );
    drop(engine);
}
