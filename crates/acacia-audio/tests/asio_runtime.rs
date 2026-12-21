#![cfg(all(target_os = "windows", feature = "asio"))]

#[path = "support/wait.rs"]
mod workloads;

use std::sync::Mutex;
use std::time::Duration;

use acacia_app::App;
use acacia_audio::{
    Audio, AudioBackend, AudioClip, AudioClock, AudioInput, AudioInputOptions, AudioMixerSettings, AudioPlayOptions,
    AudioPlugin, AudioRenderState, engine::AudioState, switch_audio_output_device,
};

#[path = "support/asio_fixture.rs"]
mod asio_fixture;
use asio_fixture::{EVENT, FixtureControl};

static DRIVER_TEST: Mutex<()> = Mutex::new(());

fn app(device: String) -> App {
    let mut app = App::new();
    app.add_plugin(acacia_loader::AssetLoaderPlugin);
    app.add_resource(AudioMixerSettings {
        output_backend: Some(AudioBackend::Asio),
        output_device: Some(device),
        buffer_size: 256,
        physical_voices: 2,
        ..Default::default()
    });
    app.add_plugin(AudioPlugin);
    assert!(AudioState::of(&app.world.resource::<Audio>()).output_format().is_some());
    app
}

fn clock_advances(app: &mut App) {
    let clock = app.world.resource::<AudioClock>().0.clone();
    let before = clock.current_samples();

    crate::workloads::wait_until("realtime output clock did not advance", None, || {
        (clock.current_samples() > before && AudioState::of(&app.world.resource::<Audio>()).output_format().is_some())
            .then_some(())
    });
}

#[test]
#[ignore = "requires the SDK ASIO fixture drivers with reset injection"]
fn duplex_reset_recovers_capture_without_waiting_for_app_frames() {
    let _test = DRIVER_TEST.lock().unwrap_or_else(|error| error.into_inner());
    let reset = FixtureControl::new(EVENT);
    let id = std::env::var("ACACIA_ASIO_TEST_FLOAT64_DEVICE").unwrap();
    let mut app = app(id.clone());
    let clock = AudioClock(app.world.resource::<AudioClock>().0.clone());
    let memory = acacia_audio::engine::AudioState::of(&app.world.resource::<acacia_audio::Audio>()).memory();
    let clip = AudioClip::buffered(vec![0.0; 48000].into(), 48000, 1, 48000, 1.0);
    let voice = AudioState::of_mut(app.world.resource_mut::<Audio>())
        .play(
            &clip,
            &AudioPlayOptions {
                looping: true,
                ..Default::default()
            },
        )
        .unwrap();
    let monitor = AudioState::of(&app.world.resource::<Audio>())
        .voice_monitor(voice)
        .unwrap();
    let mut capture = app
        .world
        .resource_mut::<AudioInput>()
        .open(
            &AudioInputOptions {
                device: Some(id),
                buffer_size: 256,
                ..Default::default()
            },
            &clock,
            &memory,
        )
        .unwrap();
    clock_advances(&mut app);

    crate::workloads::wait_until("ASIO input did not capture its first buffer", None, || {
        (capture.position().captured != 0).then_some(())
    });
    assert!(capture.position().captured > 0);
    let before = clock.0.current_samples();
    let played = monitor.played_seconds();
    reset.set("reset");
    std::thread::sleep(Duration::from_millis(100));
    reset.clear();
    // Native input recovery must not depend on the application's update loop.
    let captured_before_recovery = capture.position().captured;

    crate::workloads::wait_until("ASIO input did not resume after reset", None, || {
        ((capture.is_capturing()) && (capture.position().captured > captured_before_recovery)).then_some(())
    });
    assert!(capture.is_capturing(), "capture was lost: {:?}", capture.error());
    let mut pcm = [0.0; 4096];
    while capture.available_frames() > 0 {
        capture.read(&mut pcm).unwrap();
    }
    let captured = capture.position().captured;

    crate::workloads::wait_until("capture did not recover", None, || {
        if capture.position().captured > captured {
            return Some(());
        }

        capture.read(&mut pcm).unwrap();

        None
    });
    clock_advances(&mut app);
    assert!(clock.0.current_samples() >= before);
    assert!(monitor.played_seconds() >= played);
    assert_eq!(monitor.read().state, AudioRenderState::Playing);
    assert!(AudioState::of(&app.world.resource::<Audio>()).output_format().is_some());
    drop(capture);
    drop(app);
}

#[test]
#[ignore = "requires two SDK ASIO fixture drivers"]
fn switches_asio_drivers_and_restores_output_after_failed_selection() {
    let _test = DRIVER_TEST.lock().unwrap_or_else(|error| error.into_inner());
    let first = std::env::var("ACACIA_ASIO_TEST_FIRST_DEVICE").unwrap();
    let second = std::env::var("ACACIA_ASIO_TEST_FLOAT64_DEVICE").unwrap();
    let mut app = app(first);
    clock_advances(&mut app);
    switch_audio_output_device(&mut app.world, Some(&second), Some(AudioBackend::Asio)).unwrap();
    assert_eq!(
        AudioState::of(&app.world.resource::<Audio>())
            .output_format()
            .unwrap()
            .device_id,
        second
    );
    clock_advances(&mut app);
    assert!(
        switch_audio_output_device(
            &mut app.world,
            Some("asio:Acacia missing fixture"),
            Some(AudioBackend::Asio),
        )
        .is_err()
    );
    clock_advances(&mut app);
    assert_eq!(
        AudioState::of(&app.world.resource::<Audio>())
            .output_format()
            .unwrap()
            .device_id,
        second
    );
}
