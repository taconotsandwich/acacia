use acacia_audio_device::{Audio, AudioState};
use acacia_audio_mixer::config::AudioMixerSettings;

use cpal::traits::{DeviceTrait, HostTrait};

use super::*;
use acacia_audio_core::AudioRenderState;
use acacia_audio_core::AudioVoiceId;
use acacia_audio_device::AudioNotice;
use acacia_audio_mixer::{AudioOutputMode, backend::AudioBackend, command::AudioCommand, command::VoiceStart};
use acacia_audio_voice::voice::source::VoiceSource;

fn until(app: &mut App, mut predicate: impl FnMut(&AudioState) -> bool) {
    crate::workloads::wait::wait_until("process output recovery timed out", None, || {
        app.update();
        if predicate(AudioState::of(&app.world.resource::<Audio>())) {
            return Some(());
        }

        None
    })
}

#[test]
#[ignore = "opens silent PHASE/CoreAudio output; injects process output loss in an acceptance app bundle"]
fn a_live_fallback_policy_change_reaches_process_recovery_and_reports_the_effective_backend() {
    assert!(acacia_audio_io::output::phase::available());
    let sample_rate = cpal::default_host()
        .default_output_device()
        .unwrap()
        .default_output_config()
        .unwrap()
        .sample_rate();
    let mut app = App::new();
    app.add_plugin(acacia_loader::AssetLoaderPlugin);
    app.add_resource(AudioMixerSettings {
        output_backend: Some(AudioBackend::Phase),
        sample_rate,
        buffer_size: 256,
        ..Default::default()
    });
    app.add_plugin(AudioPlugin);
    let state_audio = app.world.resource::<Audio>();
    let state = AudioState::of(&state_audio);
    assert_eq!(state.output_format().unwrap().backend, AudioBackend::Phase);
    assert_eq!(state.output_fallback_backend(), None);
    let clock = state.clock_handle();
    let (control, generation) = state.runtime_lifecycle().unwrap();
    let monitor = acacia_audio_voice::voice::monitor::VoiceMonitor::default();
    state
        .try_send(AudioCommand::PlayVoice {
            voice_id: AudioVoiceId(1),
            source: VoiceSource::Buffer,
            clip_data: vec![0.0; sample_rate as usize].into(),
            clip_sample_rate: sample_rate,
            clip_channels: 1,
            start: VoiceStart {
                looping: true,
                monitor: Some(monitor.clone()),
                ..Default::default()
            },
        })
        .unwrap();
    drop(state);
    until(&mut app, |_| monitor.played_seconds() > 0.05);

    {
        let mut process = PROCESS_AUDIO_RUNTIME.lock().unwrap();
        let runtime = process.as_mut().unwrap();
        assert!(owns(runtime, &control, generation));
        // Keep the real PHASE output, but make its next open fail predictably.
        // This is local test state; no shipping fault-injection hook is needed.
        runtime.handles.effective_config.output_backend = Some(AudioBackend::Wasapi);
        runtime.handles.effective_config.output_device = None;
    }
    acacia_audio_io::session::Session::for_clock(&clock).route_changed(false);
    until(&mut app, |state| {
        state.output_format().is_none() && state.output_error().is_some_and(|error| error.contains("wasapi"))
    });
    app.update();
    assert!(
        app.world
            .read_events::<AudioNotice>()
            .unwrap()
            .contains(&AudioNotice::OutputDeviceFailed)
    );
    let paused = clock.current_samples();
    {
        let process = PROCESS_AUDIO_RUNTIME.lock().unwrap();
        let output = &process.as_ref().unwrap().output;
        output.current_route();
        assert!(output.current_route().is_none(), "failed output still owns a route");
    }
    assert_eq!(clock.current_samples(), paused);
    assert_eq!(monitor.read().state, AudioRenderState::Playing);

    AudioState::of_mut(&mut app.world.resource_mut::<Audio>())
        .set_output_fallback_backend(Some(AudioBackend::CoreAudio))
        .unwrap();
    until(&mut app, |state| {
        state
            .output_format()
            .is_some_and(|format| format.backend == AudioBackend::CoreAudio)
    });
    app.update();
    assert!(
        app.world
            .read_events::<AudioNotice>()
            .unwrap()
            .contains(&AudioNotice::OutputDeviceChanged)
    );
    until(&mut app, |_| clock.current_samples() > paused);
    let state_audio = app.world.resource::<Audio>();
    let state = AudioState::of(&state_audio);
    assert!(state.output_error().is_none());
    assert_eq!(state.output_mode(), Some(AudioOutputMode::Realtime));
    assert_eq!(state.runtime_config().output_backend, Some(AudioBackend::CoreAudio));
    assert!(Arc::ptr_eq(&state.clock_handle(), &clock));
    assert_eq!(control.current_generation(), generation);
    drop(state);
    AudioState::of_mut(&mut app.world.resource_mut::<Audio>())
        .set_output_fallback_backend(None)
        .unwrap();
    assert_eq!(
        AudioState::of(&app.world.resource::<Audio>()).output_fallback_backend(),
        None
    );
    retire_runtime(&control, generation);
    drop(app);
    let stopped = clock.current_samples();

    crate::workloads::wait::wait_until("process output retained renderer access after retirement", None, || {
        (control.output_access().is_none()).then_some(())
    });
    assert!(PROCESS_AUDIO_RUNTIME.lock().unwrap().is_none());
    assert_eq!(clock.current_samples(), stopped);
    eprintln!(
        "Process PHASE recovery acceptance: live_policy_change=true, effective_backend=coreaudio, failure_notice=true, recovery_notice=true, clock_preserved=true, stopped=true"
    );
}
