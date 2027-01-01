use super::*;
use acacia_audio_core::AudioVoiceId;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_device::notices::AudioOutputDeviceFailed;
use acacia_audio_device::{Audio, AudioState};
use acacia_audio_mixer::AudioOutputMode;
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_audio_mixer::{command::AudioCommand, command::VoiceStart};
use acacia_audio_voice::voice::source::VoiceSource;
use acacia_loader::AssetLoaderPlugin;

fn app() -> App {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_resource(AudioMixerSettings {
        buffer_size: 8,
        output_backend: Some(if cfg!(target_os = "windows") {
            acacia_audio_mixer::backend::AudioBackend::CoreAudio
        } else {
            acacia_audio_mixer::backend::AudioBackend::Wasapi
        }),
        ..Default::default()
    });
    app.add_plugin(AudioPlugin::without_output());
    AudioState::of(&app.world.resource::<Audio>())
        .try_send(AudioCommand::PlayVoice {
            voice_id: AudioVoiceId::from_raw(1),
            source: VoiceSource::Buffer,
            clip_data: vec![0.5; 512].into(),
            clip_sample_rate: 48_000,
            clip_channels: 1,
            start: VoiceStart::default(),
        })
        .unwrap();
    app
}

#[test]
fn manual_apps_own_independent_renderers_and_validate_buffers_before_advancing() {
    let first = app();
    let second = app();
    let state_audio = first.world.resource::<Audio>();
    let state = AudioState::of(&state_audio);
    assert_eq!(state.output_mode(), Some(AudioOutputMode::Manual));
    assert!(state.output_format().is_none());
    let mut invalid = [9.0; 3];
    assert!(state.render_into(&mut invalid).is_err());
    assert_eq!(invalid, [9.0; 3]);
    assert_eq!(state.clock_handle().current_samples(), 0);
    let mut output = [0.0; 34];
    state.render_into(&mut output).unwrap();
    assert!(output.iter().all(|sample| *sample > 0.0));
    assert_eq!(state.clock_handle().current_samples(), 17);
    let other_audio = second.world.resource::<Audio>();
    let other = AudioState::of(&other_audio);
    assert_eq!(other.clock_handle().current_samples(), 0);
    assert_eq!(other.render(17).unwrap(), output);
    assert!(state.render(usize::MAX).is_err());
}

#[test]
fn a_failed_realtime_request_retains_the_manual_mixer_and_reports_its_failure() {
    let mut app = app();
    let before = AudioState::of(&app.world.resource::<Audio>()).render(3).unwrap();
    let control = AudioState::of(&app.world.resource::<Audio>())
        .runtime_lifecycle()
        .unwrap();
    AudioState::of_mut(&mut app.world.resource_mut::<Audio>())
        .set_output_mode(AudioOutputMode::Realtime)
        .unwrap();
    assert!(AudioState::of(&app.world.resource::<Audio>()).output_mode_pending());
    assert!(AudioState::of(&app.world.resource::<Audio>()).render(1).is_err());
    app.update();
    let state_audio = app.world.resource::<Audio>();
    let state = AudioState::of(&state_audio);
    assert!(!state.output_mode_pending());
    assert_eq!(state.output_mode(), Some(AudioOutputMode::Manual));
    assert!(
        state
            .output_error()
            .unwrap()
            .contains(acacia_audio_mixer::engine::backend_id(
                state.runtime_config().output_backend.unwrap()
            ))
    );
    assert_eq!(state.clock_handle().current_samples(), 3);
    assert_eq!(state.render(3).unwrap(), before);
    assert_eq!(state.clock_handle().current_samples(), 6);
    assert_eq!(control.0.current_generation(), control.1);
    drop(state_audio);
    app.world.swap_events();
    assert_eq!(app.world.read_events::<AudioOutputDeviceFailed>().unwrap().len(), 1);
}

#[test]
fn the_latest_mode_request_supersedes_an_unapplied_mode_or_device_request() {
    let mut app = app();
    let mut audio = app.world.resource_mut::<Audio>();
    let state = AudioState::of_mut(&mut audio);
    state
        .switch_output_device(Some("acacia-test:unavailable"), None)
        .unwrap();
    state.set_output_mode(AudioOutputMode::Realtime).unwrap();
    state.set_output_mode(AudioOutputMode::Manual).unwrap();
    app.update();
    app.update();
    let state_audio = app.world.resource::<Audio>();
    let state = AudioState::of(&state_audio);
    assert!(!state.output_mode_pending());
    assert_eq!(state.output_mode(), Some(AudioOutputMode::Manual));
    assert_eq!(state.output_error(), None);
    assert_eq!(state.clock_handle().current_samples(), 0);
    assert!(state.render(5).unwrap().iter().all(|sample| *sample > 0.0));
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "requires a real default output device"]
fn runtime_modes_preserve_a_live_voice_through_repeated_hardware_round_trips() {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_resource(AudioMixerSettings {
        buffer_size: 256,
        ..Default::default()
    });
    app.add_plugin(AudioPlugin::without_output());
    let monitor = acacia_audio_voice::voice::monitor::AudioVoiceMonitor::default();
    let state_audio = app.world.resource::<Audio>();
    let state = AudioState::of(&state_audio);
    let clock = state.clock_handle();
    let (control, generation) = state.runtime_lifecycle().unwrap();
    state
        .try_send(AudioCommand::PlayVoice {
            voice_id: AudioVoiceId::from_raw(1),
            source: VoiceSource::Buffer,
            clip_data: vec![0.0; 480_000].into(),
            clip_sample_rate: 48_000,
            clip_channels: 1,
            start: VoiceStart {
                monitor: Some(monitor.clone()),
                ..Default::default()
            },
        })
        .unwrap();
    state.render(17).unwrap();
    drop(state_audio);
    for cycle in 0..3 {
        if cycle == 0 {
            crate::switch_audio_output_device(&mut app.world, None, None).unwrap();
            assert_eq!(
                AudioState::of(&app.world.resource::<Audio>()).output_mode(),
                Some(AudioOutputMode::Realtime)
            );
        } else {
            assert!(switch_audio_output_mode(&mut app.world, AudioOutputMode::Realtime).unwrap());
        }
        eprintln!(
            "mode test output: {:?}",
            AudioState::of(&app.world.resource::<Audio>()).output_format()
        );
        let start = clock.current_samples();

        crate::workloads::wait::wait_until("realtime output did not advance", None, || {
            (clock.current_samples() >= start + 512).then_some(())
        });

        crate::workloads::wait::wait_until("renderer did not hand back manual ownership", None, || {
            (switch_audio_output_mode(&mut app.world, AudioOutputMode::Manual).unwrap()).then_some(())
        });
        let manual_start = clock.current_samples();
        assert_eq!(
            AudioState::of(&app.world.resource::<Audio>()).output_mode(),
            Some(AudioOutputMode::Manual)
        );
        assert_eq!(clock.current_samples(), manual_start);
        let state_audio = app.world.resource::<Audio>();
        let state = AudioState::of(&state_audio);
        assert!(state.output_format().is_none());
        assert_eq!(state.render(1000).unwrap(), vec![0.0; 2000]);
        assert_eq!(clock.current_samples(), manual_start + 1000);
        assert_eq!(monitor.read().state, acacia_audio_core::AudioRenderState::Playing);
        assert!((monitor.played_seconds() - clock.current_samples() as f64 / 48_000.0).abs() < 1e-9);
        assert_eq!(control.current_generation(), generation);
    }
    let stopped = clock.current_samples();
    drop(app);

    crate::workloads::wait::wait_until(
        "application output retained renderer access after shutdown",
        None,
        || (control.output_access().is_none()).then_some(()),
    );
    assert_eq!(clock.current_samples(), stopped);
}
