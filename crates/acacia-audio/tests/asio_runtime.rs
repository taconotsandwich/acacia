#![cfg(all(target_os = "windows", feature = "asio"))]

//! The engine's output on whichever real ASIO drivers are installed.

#[path = "support/wait.rs"]
mod workloads;

use acacia_app::App;
use acacia_audio::engine::AudioClockInternal as _;
use acacia_audio::{
    Audio, AudioBackend, AudioClock, AudioDeviceKind, AudioMixerSettings, AudioPlugin, engine::AudioState,
    switch_audio_output_device,
};

fn plays_on(app: &App, driver: &str) {
    let clock = app.world.resource::<AudioClock>().dsp().clone();
    let before = clock.current_samples();
    crate::workloads::wait_until("the output clock did not advance", None, || {
        (clock.current_samples() > before).then_some(())
    });
    let audio = app.world.resource::<Audio>();
    assert_eq!(AudioState::of(&audio).output_format().unwrap().device_id, driver);
}

#[test]
#[ignore = "requires an installed ASIO driver that plays"]
fn switches_asio_drivers_and_restores_output_after_failed_selection() {
    let drivers: Vec<_> = acacia_audio::engine::enumerate_devices()
        .unwrap()
        .into_iter()
        .filter(|device| device.backend == AudioBackend::Asio && device.kind == AudioDeviceKind::Output)
        .map(|device| device.id)
        .collect();
    println!("ASIO drivers under test: {drivers:?}");
    assert!(!drivers.is_empty(), "no installed ASIO driver plays");
    let mut app = App::new();
    app.add_plugin(acacia_loader::AssetLoaderPlugin);
    app.add_resource(
        AudioMixerSettings::default()
            .with_output_backend(AudioBackend::Asio)
            .with_output_device(drivers[0].clone())
            .with_physical_voices(2),
    );
    app.add_plugin(AudioPlugin);
    plays_on(&app, &drivers[0]);
    for driver in &drivers {
        switch_audio_output_device(&mut app.world, Some(driver), Some(AudioBackend::Asio)).unwrap();
        plays_on(&app, driver);
        let missing = Some("asio:Acacia missing driver");
        assert!(switch_audio_output_device(&mut app.world, missing, Some(AudioBackend::Asio)).is_err());
        plays_on(&app, driver);
    }
}
