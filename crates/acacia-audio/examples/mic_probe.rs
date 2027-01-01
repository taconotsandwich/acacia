//! Lists the audio devices, captures two seconds from the default input, and
//! prints the peak, the RMS, and how far the ring's clock stamp sits from the
//! frames it counted.
//!
//! ```bash
//! cargo run -p acacia-audio --example mic_probe
//! ```

use acacia_audio::engine::AudioClockInternal as _;
use std::sync::Arc;
use std::time::{Duration, Instant};

use acacia_app::App;
use acacia_audio::{AudioClock, AudioInput, AudioInputOptions, AudioPlugin};
use acacia_loader::AssetLoaderPlugin;

fn main() {
    match acacia_audio::engine::enumerate_devices() {
        Ok(devices) => {
            for device in &devices {
                println!(
                    "{:?} {}{}: {} ({:?} channels, {:?} Hz)",
                    device.kind,
                    device.id,
                    if device.is_default { " (default)" } else { "" },
                    device.name,
                    device.channels,
                    device.sample_rate,
                );
            }
        }
        Err(error) => println!("device list unavailable: {error}"),
    }

    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin).add_plugin(AudioPlugin);
    let clock = AudioClock::from_dsp(Arc::clone(
        &app.world
            .get_resource::<AudioClock>()
            .expect("the audio plugin registers its clock")
            .dsp(),
    ));

    let options = AudioInputOptions::default();
    let memory = acacia_audio::engine::AudioState::of(&app.world.resource::<acacia_audio::Audio>()).memory();
    let mut input = {
        let mut input = app
            .world
            .get_resource_mut::<AudioInput>()
            .expect("the audio plugin registers the input");
        match input.open(&options, &clock, &memory) {
            Ok(session) => session,
            Err(error) => {
                println!("cannot open capture: {error}");
                return;
            }
        }
    };
    let format = input.format().expect("format of the open capture");
    // From here on the output clock and the device run side by side.
    let start_sample = clock.dsp().current_samples();
    println!(
        "capturing from {} ({} Hz x {} channels) as {} Hz x {} channels",
        format.device_name, format.device_sample_rate, format.device_channels, format.sample_rate, format.channels,
    );

    let channels = usize::from(format.channels);
    let mut block = vec![0.0f32; 4_096 * channels];
    let mut peak = 0.0f32;
    let mut sum_squares = 0.0f64;
    let mut frames_total = 0u64;
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(2) {
        app.update();
        loop {
            match input.read(&mut block) {
                Ok(read) if read.frames == 0 => break,
                Ok(read) => {
                    let frames = read.frames;
                    for sample in &block[..frames * channels] {
                        peak = peak.max(sample.abs());
                        sum_squares += f64::from(*sample) * f64::from(*sample);
                    }
                    frames_total += frames as u64;
                }
                Err(error) => {
                    println!("capture stopped: {error}");
                    return;
                }
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }

    let position = input.position();
    let diagnostics = input.diagnostics();
    input.stop();
    let rms = (sum_squares / (frames_total.max(1) * channels as u64) as f64).sqrt();
    let clock_seconds = position.dsp_sample.saturating_sub(start_sample) as f64 / f64::from(clock.dsp().sample_rate());
    let device_seconds = position.captured as f64 / f64::from(format.device_sample_rate);
    println!(
        "read {frames_total} frames in {:.2} s: peak {peak:.3}, rms {rms:.4}",
        started.elapsed().as_secs_f64(),
    );
    println!(
        "ring: captured {} device frames, consumed {}, overflow {} frames in {} blocks",
        position.captured, position.consumed, diagnostics.overflow_frames, diagnostics.overflows,
    );
    println!(
        "clock: the newest block landed {clock_seconds:.3} s after the open on the output clock \
         and holds {device_seconds:.3} s of device audio, so the device ran {:+.1} ms behind",
        (clock_seconds - device_seconds) * 1_000.0,
    );
}
