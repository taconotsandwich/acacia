//! Plays a tone, moves the output through every output device the host
//! lists and back to the host default, and prints what the clock did at
//! each step.
//!
//! ```bash
//! cargo run -p acacia-audio --example output_switch
//! ```

use acacia_audio::engine::AudioClockInternal as _;
use acacia_audio_core::engine::AudioClipInternal;
use std::sync::Arc;
use std::time::{Duration, Instant};

use acacia_app::App;
use acacia_audio::{
    Audio, AudioClip, AudioClock, AudioDeviceKind, AudioPlayOptions, AudioPlugin, engine::AudioState,
    switch_audio_output_device,
};
use acacia_loader::AssetLoaderPlugin;

fn main() {
    let outputs: Vec<_> = match acacia_audio::engine::enumerate_devices() {
        Ok(devices) => devices
            .into_iter()
            .filter(|device| device.kind == AudioDeviceKind::Output)
            .collect(),
        Err(error) => {
            println!("device list unavailable: {error}");
            Vec::new()
        }
    };
    for device in &outputs {
        println!(
            "output {}{}: {}",
            device.id,
            if device.is_default { " (default)" } else { "" },
            device.name,
        );
    }

    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin).add_plugin(AudioPlugin);
    let clock = Arc::clone(&app.world.resource::<AudioClock>().dsp());
    report(&app, "opened");
    play_tone(&mut app, clock.sample_rate());
    run(&mut app, Duration::from_millis(700));

    for device in &outputs {
        let before = clock.current_samples();
        match switch_audio_output_device(&mut app.world, Some(device.id.as_str()), None) {
            Ok(()) => println!("switched to {}", device.name),
            Err(error) => println!("switch to {} failed: {error}", device.name),
        }
        report(&app, "now");
        play_tone(&mut app, clock.sample_rate());
        run(&mut app, Duration::from_millis(700));
        println!("clock {before} -> {} samples", clock.current_samples());
    }

    match switch_audio_output_device(&mut app.world, None, None) {
        Ok(()) => println!("switched back to the host default"),
        Err(error) => println!("switch back failed: {error}"),
    }
    report(&app, "now");
    play_tone(&mut app, clock.sample_rate());
    run(&mut app, Duration::from_millis(700));
}

fn report(app: &App, when: &str) {
    let state_audio = app.world.resource::<Audio>();
    let state = AudioState::of(&state_audio);
    match state.output_format() {
        Some(format) => println!(
            "{when}: {} ({}) at {} Hz x {} channels",
            format.device_name, format.device_id, format.sample_rate, format.channels,
        ),
        None => println!(
            "{when}: no output ({})",
            state.output_error().unwrap_or("no error recorded"),
        ),
    }
}

/// Loop half a second of a 440 Hz sine.
fn play_tone(app: &mut App, sample_rate: u32) {
    let frames = u64::from(sample_rate) / 2;
    let data: Arc<[f32]> = (0..frames)
        .map(|frame| 0.2 * (2.0 * std::f32::consts::PI * 440.0 * frame as f32 / sample_rate as f32).sin())
        .collect();
    let clip = AudioClip::buffered(data, sample_rate, 1, frames, frames as f64 / f64::from(sample_rate));
    let options = AudioPlayOptions {
        looping: true,
        ..AudioPlayOptions::default()
    };
    match AudioState::of_mut(&mut app.world.resource_mut::<Audio>()).play(&clip, &options) {
        Ok(voice) => println!("tone playing as {voice}"),
        Err(error) => println!("tone refused: {error}"),
    }
}

fn run(app: &mut App, for_how_long: Duration) {
    let end = Instant::now() + for_how_long;
    while Instant::now() < end {
        app.update();
        std::thread::sleep(Duration::from_millis(10));
    }
}
