use acacia_audio_device::state::internal::AudioStateInternal as _;
use std::sync::Arc;

use acacia_app::App;
use acacia_ecs::Phase;
use acacia_loader::AssetLoaderPlugin;

use crate::{AudioPlugin, switch_audio_output_device};
use acacia_audio_clock::DspClock;
use acacia_audio_clock::transport::{RuntimeReceiver, runtime_channel};
use acacia_audio_core::AudioError;
use acacia_audio_device::notices::{AudioOutputDeviceChanged, AudioOutputDeviceFailed};
use acacia_audio_device::{Audio, AudioState};
use acacia_audio_io::AudioOutputFormat;
use acacia_audio_io::runtime_control::AudioRuntimeControl;
use acacia_audio_mixer::mixer::reclaim::reclaim_channel;
use acacia_audio_mixer::{command::AudioCommand, config::AudioMixerSettings};
use acacia_audio_voice::stream::diagnostics::AudioDiagnostics;

use super::audio_output_switch;

/// The failures the frame just sent; a frame's events sit in the back
/// buffer until the next frame swaps them in.
fn failed_notices(app: &mut App) -> usize {
    app.world.swap_events();
    app.world
        .read_events::<AudioOutputDeviceFailed>()
        .map_or(0, |events| events.len())
}

pub(crate) fn offline_app() -> App {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_plugin(AudioPlugin::without_output());
    app
}

#[test]
fn an_uncompiled_startup_backend_reports_the_failure_without_opening_a_default() {
    let backend = acacia_audio_mixer::backend::AudioBackend::ALL
        .iter()
        .copied()
        .find(|backend| acacia_audio_mixer::engine::backend_host_id(*backend).is_none())
        .unwrap();
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_resource(AudioMixerSettings {
        output_backend: Some(backend),
        ..Default::default()
    });
    app.add_plugin(AudioPlugin);
    let state_audio = app.world.resource::<Audio>();
    let state = AudioState::of(&state_audio);
    assert!(state.output_format().is_none());
    assert!(
        state
            .output_error()
            .unwrap()
            .contains(acacia_audio_mixer::engine::backend_id(backend))
    );
    assert_eq!(state.runtime_config().output_backend, Some(backend));
}

/// An app whose state owns a runtime that never opened a device, the way
/// the plugin leaves it when the host has no output. The receiver keeps
/// the command channel connected.
pub(crate) fn app_with_dead_runtime() -> (
    App,
    AudioRuntimeControl,
    u64,
    RuntimeReceiver<acacia_audio_mixer::state::RuntimeAudioCommand>,
) {
    let config = AudioMixerSettings::default();
    let control = AudioRuntimeControl::new(Default::default());
    let generation = control.begin_generation();
    let (command_tx, command_rx) = runtime_channel(4);
    let (_reclaim_tx, reclaim_rx) = reclaim_channel(
        config.physical_voices as usize,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let state = AudioState::from_runtime(
        command_tx,
        Arc::new(DspClock::new(config.sample_rate)),
        AudioDiagnostics::default(),
        reclaim_rx,
        control.clone(),
        generation,
        true,
        &config,
    )
    .unwrap();
    let mut app = App::new();
    app.add_resource(state.into_audio());
    (app, control, generation, command_rx)
}

#[test]
fn switching_needs_an_installed_output() {
    let mut bare = App::new();
    assert!(matches!(
        switch_audio_output_device(&mut bare.world, None, None),
        Err(AudioError::Device(message)) if message == "audio is not installed"
    ));

    let mut offline = offline_app();
    assert!(matches!(
        switch_audio_output_device(&mut offline.world, Some("any"), None),
        Err(AudioError::Device(message)) if message.contains("any")
    ));
    let state_audio = offline.world.resource::<Audio>();
    let state = AudioState::of(&state_audio);
    assert!(state.output_error().unwrap().contains("any"));
    assert_eq!(state.output_mode(), Some(acacia_audio_mixer::AudioOutputMode::Manual));
    assert!(state.output_format().is_none());
    drop(state_audio);

    let (sender, _receiver) = crossbeam_channel::bounded(1);
    let mut state = AudioState::new(sender, &AudioMixerSettings::default());
    assert!(matches!(
        state.switch_output_device(None, None),
        Err(AudioError::Device(message)) if message == "audio has no output runtime"
    ));
    assert!(state.output_error().is_none(), "nothing was queued");
}

#[test]
fn a_blank_device_id_is_refused() {
    let mut offline = offline_app();
    for blank in ["", "  "] {
        assert!(matches!(
            switch_audio_output_device(&mut offline.world, Some(blank), None),
            Err(AudioError::InvalidParameter { name: "device", .. })
        ));
        let mut audio = offline.world.resource_mut::<Audio>();
        let state = AudioState::of_mut(&mut audio);
        assert!(matches!(
            state.switch_output_device(Some(blank), None),
            Err(AudioError::InvalidParameter { name: "device", .. })
        ));
    }
}

#[test]
fn a_queued_request_fails_between_frames_with_a_notice() {
    let mut app = offline_app();
    AudioState::of_mut(&mut app.world.resource_mut::<Audio>())
        .switch_output_device(Some("any"), None)
        .expect("the request queues");
    app.update();
    assert_eq!(failed_notices(&mut app), 1);
    assert!(
        AudioState::of(&app.world.resource::<Audio>())
            .output_error()
            .unwrap()
            .contains("any")
    );

    // The request was consumed: a quiet frame follows.
    app.update();
    assert_eq!(failed_notices(&mut app), 0);
}

#[test]
fn asking_for_the_open_device_changes_nothing() {
    let (mut app, control, generation, _rx) = app_with_dead_runtime();
    let format = AudioOutputFormat {
        buffering: Default::default(),
        backend: acacia_audio_mixer::backend::AudioBackend::CoreAudio,
        device_id: "acacia-test:open".into(),
        device_name: "Open".into(),
        sample_rate: 48_000,
        channels: 2,
    };
    {
        let mut audio = app.world.resource_mut::<Audio>();
        let state = AudioState::of_mut(&mut audio);
        state.set_output_device(Some(format.device_id.clone()), format.backend);
        state.set_output_format(Some(format.clone()));
    }

    switch_audio_output_device(&mut app.world, Some("acacia-test:open"), None).expect("a no-op");

    let state_audio = app.world.resource::<Audio>();
    let state = AudioState::of(&state_audio);
    assert_eq!(state.output_format(), Some(&format));
    assert_eq!(state.output_error(), None);
    assert_eq!(control.current_generation(), generation);
}

#[test]
fn selecting_a_server_moved_device_must_apply_the_new_request() {
    let (mut app, _, _, _rx) = app_with_dead_runtime();
    {
        let mut audio = app.world.resource_mut::<Audio>();
        let state = AudioState::of_mut(&mut audio);
        state.set_output_device(
            Some("acacia-test:original".into()),
            acacia_audio_mixer::backend::AudioBackend::CoreAudio,
        );
        state.set_output_format(Some(AudioOutputFormat {
            buffering: Default::default(),
            backend: acacia_audio_mixer::backend::AudioBackend::CoreAudio,
            device_id: "acacia-test:moved".into(),
            device_name: "Moved".into(),
            sample_rate: 48_000,
            channels: 2,
        }));
    }
    // The fake device cannot open. Returning success would mean that merely
    // matching the server's current route silently ignored the new request.
    let result = switch_audio_output_device(&mut app.world, Some("acacia-test:moved"), None);
    assert!(matches!(result, Err(AudioError::Device(message)) if message.contains("acacia-test:moved")));
}

#[test]
fn a_missing_device_fails_with_a_notice_and_leaves_the_state_usable() {
    let (mut app, control, generation, mut rx) = app_with_dead_runtime();
    app.add_event::<AudioOutputDeviceChanged>();
    app.add_event::<AudioOutputDeviceFailed>();
    app.add_system(Phase::EarlyUpdate, audio_output_switch);
    AudioState::of_mut(&mut app.world.resource_mut::<Audio>())
        .switch_output_device(Some("acacia-test:no-such-device"), None)
        .expect("the request queues");

    app.update();

    assert_eq!(failed_notices(&mut app), 1);
    let state_audio = app.world.resource::<Audio>();
    let state = AudioState::of(&state_audio);
    let error = state.output_error().expect("the failure is kept");
    assert!(error.contains("acacia-test:no-such-device"), "{error}");
    assert!(state.output_format().is_none());
    assert_eq!(control.current_generation(), generation);
    state
        .try_send(AudioCommand::SetMasterVolume { volume: 0.5 })
        .expect("the runtime that never opened stays as it was");
    assert_eq!(rx.pop().unwrap().generation, generation);
}
