//! Wind measured: what its seed and value pins change and by how much, and that
//! the graph's machinery still works with the node in it.

use crate::{AudioState, source_graph::AudioSourceGraphDefinition, source_graph::SourceGraphNodeKind};
use acacia_audio_clock::AudioFade;
use acacia_audio_core::{AudioMemory, channels::AudioSpeakerLayout};
use acacia_audio_effects::effects::AudioProcessorSnapshotError;
use acacia_audio_mixer::mixer::state::MixerEngine;
use acacia_audio_mixer::{command::AudioCommand, config::AudioMixerSettings, state::options::AudioPlayOptions};
use acacia_audio_source_graph::engine::SourceGraphDefinitionInternal as _;
use acacia_audio_source_graph::{
    AudioGraphPin, AudioGraphReplacementState, AudioGraphSignal, AudioGraphValue, AudioSourceGraph,
    AudioSourceGraphOptions,
};
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

use acacia_audio_source_graph::wind::{FULL_LEVEL, STILL_LEVEL, Wind, WindOptions};
use realfft::RealFftPlanner;
use std::f64::consts::PI;

#[path = "source_graph_wind/options.rs"]
mod options;

const SAMPLE_RATE: u32 = 48_000;
const RATE: f64 = SAMPLE_RATE as f64;
/// Twelve smoother time constants: long past anything a measurement can see.
const SETTLE: usize = 12_000;
const WINDOW: usize = 4096;
/// Measured spectra sit within this share of the filter's own centroid.
const CENTROID_TOLERANCE: f64 = 0.01;
/// Noise RMS over these renders sits within this many dB of the authored level.
const LEVEL_TOLERANCE_DB: f64 = 0.2;

fn calm() -> WindOptions {
    WindOptions {
        turbulence: 0.0,
        ..Default::default()
    }
}

fn input(name: &str, value: f32) -> SourceGraphNodeKind {
    SourceGraphNodeKind::Input {
        name: name.into(),
        signal: AudioGraphSignal::Float,
        default: Some(AudioGraphValue::Float(value)),
    }
}

fn pin(node: u32, name: &str) -> AudioGraphPin {
    AudioGraphPin::new(node, name)
}

/// Wind with both value pins driven by named inputs starting at these values.
fn driven(options: WindOptions, speed: f32, intensity: f32) -> AudioSourceGraphDefinition {
    let mut graph = AudioSourceGraphDefinition::default();
    graph
        .node(1, SourceGraphNodeKind::Wind { options })
        .node(2, input("speed", speed))
        .node(3, input("intensity", intensity))
        .connect(pin(2, "out"), pin(1, "speed"))
        .connect(pin(3, "out"), pin(1, "intensity"))
        .output("audio", pin(1, "audio"));
    graph
}

fn prepared(graph: &AudioSourceGraphDefinition, tail_seconds: f32) -> AudioSourceGraph {
    graph
        .prepare(
            &AudioMemory::default(),
            None,
            SAMPLE_RATE,
            AudioSourceGraphOptions {
                tail_seconds,
                control_capacity: 8,
            },
            |_| None,
        )
        .unwrap()
}

fn render_at(graph: &AudioSourceGraphDefinition, frames: usize, playback_rate: f32) -> Vec<f32> {
    let graph = prepared(graph, 0.0);
    let mut renderer =
        acacia_audio_mixer::graph_runtime::instantiate_source_graph(&graph, None, &AudioMemory::default()).unwrap();
    let mut sample = [0.0];
    (0..frames)
        .map(|frame| {
            renderer.sample(frame as u64, playback_rate, &mut sample);
            sample[0]
        })
        .collect()
}

/// `frames` past the time the smoothers need to reach the pins.
fn settled(graph: &AudioSourceGraphDefinition, frames: usize) -> Vec<f32> {
    render_at(graph, SETTLE + frames, 1.0).split_off(SETTLE)
}

fn rms_db(samples: &[f32]) -> f64 {
    let power = samples.iter().map(|s| f64::from(*s).powi(2)).sum::<f64>() / samples.len() as f64;
    10.0 * power.log10()
}

fn authored_db(speed: f64, intensity: f64) -> f64 {
    20.0 * (intensity * FULL_LEVEL * (STILL_LEVEL + (1.0 - STILL_LEVEL) * speed)).log10()
}

/// Hann-windowed power spectrum, averaged over half-overlapping windows.
fn spectrum(samples: &[f32]) -> Vec<f64> {
    let fft = RealFftPlanner::<f64>::new().plan_fft_forward(WINDOW);
    let (mut input, mut output) = (fft.make_input_vec(), fft.make_output_vec());
    let mut total = vec![0.0; output.len()];
    for window in samples.windows(WINDOW).step_by(WINDOW / 2) {
        for (index, (slot, sample)) in input.iter_mut().zip(window).enumerate() {
            let hann = 0.5 - 0.5 * (2.0 * PI * index as f64 / WINDOW as f64).cos();
            *slot = f64::from(*sample) * hann;
        }
        fft.process(&mut input, &mut output).unwrap();
        for (slot, bin) in total.iter_mut().zip(&output) {
            *slot += bin.norm_sqr();
        }
    }
    total
}

/// Power-weighted mean frequency in Hz, leaving out DC and Nyquist.
fn centroid(power: &[f64]) -> f64 {
    let bins = 1..power.len() - 1;
    let weighted: f64 = bins
        .clone()
        .map(|bin| bin as f64 * RATE / WINDOW as f64 * power[bin])
        .sum();
    weighted / bins.map(|bin| power[bin]).sum::<f64>()
}

/// The centroid of the filter's response through the same bilinear map.
fn filter_centroid(center: f64, q: f64) -> f64 {
    let g = (PI * center / RATE).tan();
    let power: Vec<f64> = (0..=WINDOW / 2)
        .map(|bin| {
            let w = (PI * bin as f64 / WINDOW as f64).tan() / g;
            let band = (w / q).powi(2);
            band / ((1.0 - w * w).powi(2) + band)
        })
        .collect();
    centroid(&power)
}

fn band_center(options: WindOptions, speed: f64) -> f64 {
    let (low, high) = (f64::from(options.low_hz), f64::from(options.high_hz));
    low * (high / low).powf(speed)
}

#[test]
fn the_same_seed_renders_identical_pcm_and_another_seed_differs() {
    let options = |seed| WindOptions {
        seed,
        ..Default::default()
    };
    let bits = |seed| -> Vec<u32> {
        render_at(&driven(options(seed), 0.5, 1.0), 48_000, 1.0)
            .iter()
            .map(|sample| sample.to_bits())
            .collect()
    };
    let first = bits(7);
    assert!(first.iter().any(|bits| f32::from_bits(*bits).abs() > 0.01));
    assert_eq!(first, bits(7));

    let other = bits(8);
    let differing = first.iter().zip(&other).filter(|(a, b)| a != b).count();
    assert!(differing > 47_900, "only {differing} samples differ");
    assert_eq!(bits(0), bits(1), "a zero seed would freeze the generator");
}

#[test]
fn unconnected_pins_hold_the_options() {
    let options = WindOptions {
        speed: 0.75,
        intensity: 0.5,
        ..Default::default()
    };
    let mut alone = AudioSourceGraphDefinition::default();
    alone
        .node(1, SourceGraphNodeKind::Wind { options })
        .output("audio", pin(1, "audio"));
    assert_eq!(
        render_at(&alone, 9_600, 1.0),
        render_at(&driven(options, 0.75, 0.5), 9_600, 1.0)
    );
}

#[test]
fn the_centroid_follows_the_speed_pin_to_where_the_filter_puts_it() {
    let mut last = 0.0;
    for speed in [0.0, 0.25, 0.5, 0.75, 1.0] {
        let samples = settled(&driven(calm(), speed, 1.0), 16 * SAMPLE_RATE as usize);
        let measured = centroid(&spectrum(&samples));
        let center = band_center(calm(), f64::from(speed));
        let expected = filter_centroid(center, f64::from(calm().q));
        eprintln!("wind speed {speed}: center {center:.1} Hz, centroid {measured:.1} Hz, expected {expected:.1} Hz");
        assert!(
            (measured / expected - 1.0).abs() < CENTROID_TOLERANCE,
            "speed {speed}: {measured} Hz, expected {expected} Hz"
        );
        assert!(measured > last, "speed {speed} did not raise the centroid");
        last = measured;
    }
}

#[test]
fn the_level_follows_the_speed_pin_by_the_authored_amount() {
    let measure = |speed: f32| {
        // The narrowest band here holds the least noise, so it sets the length.
        rms_db(&settled(&driven(calm(), speed, 1.0), 16 * SAMPLE_RATE as usize))
    };
    let mut levels = Vec::new();
    for speed in [0.0, 0.25, 0.5, 0.75, 1.0] {
        let level = measure(speed);
        let expected = authored_db(f64::from(speed), 1.0);
        eprintln!("wind speed {speed}: level {level:.3} dB, expected {expected:.3} dB");
        assert!(
            (level - expected).abs() < LEVEL_TOLERANCE_DB,
            "speed {speed}: {level} dB, expected {expected} dB"
        );
        levels.push(level);
    }
    assert!(levels.windows(2).all(|pair| pair[1] > pair[0]));
    let span = levels[4] - levels[0];
    let expected = 20.0 * STILL_LEVEL.recip().log10();
    eprintln!("wind speed span: {span:.3} dB, expected {expected:.3} dB");
    assert!((span - expected).abs() < 2.0 * LEVEL_TOLERANCE_DB);
}

#[test]
fn the_intensity_pin_scales_the_samples_and_leaves_the_spectrum_alone() {
    let frames = 8 * SAMPLE_RATE as usize;
    let full = settled(&driven(calm(), 0.5, 1.0), frames);
    let half = settled(&driven(calm(), 0.5, 0.5), frames);
    let quiet = settled(&driven(calm(), 0.5, 0.0), frames);

    let step = rms_db(&full) - rms_db(&half);
    let (full_hz, half_hz) = (centroid(&spectrum(&full)), centroid(&spectrum(&half)));
    eprintln!("wind intensity 1 over 0.5: {step:.4} dB; centroid {full_hz:.2} and {half_hz:.2} Hz");
    assert!((step - 20.0 * 2f64.log10()).abs() < 0.001, "{step} dB");
    assert!((full_hz / half_hz - 1.0).abs() < 1e-3);
    assert!(rms_db(&quiet) < -120.0, "{} dB", rms_db(&quiet));
}

#[test]
fn turbulence_wanders_the_band_without_moving_the_level() {
    let frames = 30 * SAMPLE_RATE as usize;
    let render = |turbulence| {
        settled(
            &driven(
                WindOptions {
                    turbulence,
                    ..Default::default()
                },
                0.5,
                1.0,
            ),
            frames,
        )
    };
    let wander = |samples: &[f32]| {
        let octaves: Vec<f64> = samples
            .as_chunks::<WINDOW>()
            .0
            .iter()
            .map(|window| centroid(&spectrum(window)).log2())
            .collect();
        let mean = octaves.iter().sum::<f64>() / octaves.len() as f64;
        (octaves.iter().map(|o| (o - mean).powi(2)).sum::<f64>() / octaves.len() as f64).sqrt()
    };
    let mut last = 0.0;
    for turbulence in [0.0, 0.3, 1.0] {
        let samples = render(turbulence);
        let (spread, level) = (wander(&samples), rms_db(&samples));
        eprintln!("wind turbulence {turbulence}: centroid spread {spread:.4} octaves, level {level:.3} dB");
        assert!(spread > last * 1.25, "{spread} octaves after {last}");
        assert!((level - authored_db(0.5, 1.0)).abs() < 3.0 * LEVEL_TOLERANCE_DB);
        last = spread;
    }
}

#[test]
fn playback_rate_carries_the_band_with_it() {
    let graph = driven(calm(), 0.5, 1.0);
    let frames = SETTLE + 16 * SAMPLE_RATE as usize;
    let samples = render_at(&graph, frames, 2.0).split_off(SETTLE);
    let measured = centroid(&spectrum(&samples));
    let center = 2.0 * band_center(calm(), 0.5);
    let expected = filter_centroid(center, f64::from(calm().q));
    eprintln!("wind at twice the rate: centroid {measured:.1} Hz, expected {expected:.1} Hz");
    assert!((measured / expected - 1.0).abs() < CENTROID_TOLERANCE);
}

#[test]
fn draining_fades_without_a_click_and_the_tail_finishes() {
    let graph = prepared(&driven(calm(), 1.0, 1.0), 0.25);
    let mut renderer =
        acacia_audio_mixer::graph_runtime::instantiate_source_graph(&graph, None, &AudioMemory::default()).unwrap();
    let mut before = Vec::new();
    let mut sample = [0.0];
    for frame in 0..SETTLE {
        renderer.sample(frame as u64, 1.0, &mut sample);
        before.push(sample[0]);
    }
    renderer.begin_tail();
    let mut after = Vec::new();
    let mut finished = false;
    for frame in 0..12_000 {
        let mut value = [0.0; acacia_audio_core::MAX_AUDIO_CHANNELS];
        let (ended, _) = renderer.sample((SETTLE + frame) as u64, 1.0, &mut value);
        after.push(value[0]);
        finished |= ended;
    }
    let largest_step = |samples: &[f32]| {
        samples
            .windows(2)
            .map(|pair| (pair[1] - pair[0]).abs())
            .fold(0.0_f32, f32::max)
    };
    assert!(finished, "the tail did not finish");
    assert!(
        largest_step(&after) <= largest_step(&before),
        "{} after {}",
        largest_step(&after),
        largest_step(&before)
    );
    // Twenty millisecond smoothing has taken more than 60 dB by 180 ms.
    let late = rms_db(&after[8_640..9_600]);
    assert!(late < authored_db(1.0, 1.0) - 60.0, "{late} dB");
}

fn engine() -> (AudioState, MixerEngine, crossbeam_channel::Receiver<AudioCommand>) {
    let config = AudioMixerSettings {
        mix_layout: Some(AudioSpeakerLayout::for_channels(1).unwrap()),
        buffer_size: 1024,
        ..Default::default()
    };
    let (tx, rx) = crossbeam_channel::bounded(64);
    (AudioState::new(tx, &config), MixerEngine::new_from_config(&config), rx)
}

fn apply(mixer: &mut MixerEngine, rx: &crossbeam_channel::Receiver<AudioCommand>) {
    while let Ok(command) = rx.try_recv() {
        mixer.apply_command(command).unwrap();
    }
}

fn mix(mixer: &mut MixerEngine, output: &mut [f32], block: usize) {
    for part in output.chunks_mut(block) {
        mixer.render(part, part.len(), 1, SAMPLE_RATE);
        mixer.advance_clock(part.len() as u64);
    }
}

/// Wind through the real mixer with its pins moved on exact samples mid-render.
fn mixed_with_pin_moves(frames: usize, block: usize) -> Vec<f32> {
    let graph = prepared(&driven(calm(), 0.1, 1.0), 0.0);
    let (mut audio, mut mixer, rx) = engine();
    let voice = audio.play(&graph, &AudioPlayOptions::default()).unwrap();
    audio
        .set_graph_value(voice, "speed", AudioGraphValue::Float(0.9), frames as u64 / 2)
        .unwrap();
    apply(&mut mixer, &rx);
    let mut output = vec![0.0; frames];
    mix(&mut mixer, &mut output, block);
    output
}

#[test]
fn render_is_independent_of_the_block_size_with_pins_moving() {
    let frames = 48_000;
    let first = mixed_with_pin_moves(frames, 64);
    assert!(first.iter().any(|sample| sample.abs() > 0.01));
    for block in [1024, 17] {
        let other = mixed_with_pin_moves(frames, block);
        assert!(
            first
                .iter()
                .map(|sample| sample.to_bits())
                .eq(other.iter().map(|sample| sample.to_bits())),
            "blocks of {block} differ from blocks of 64"
        );
    }
}

#[test]
fn a_pin_moved_while_playing_takes_the_band_and_level_with_it() {
    let half = 16 * SAMPLE_RATE as usize;
    let output = mixed_with_pin_moves(2 * half, 512);
    let before = &output[SETTLE..half];
    let after = &output[half + SETTLE..];
    let (slow, fast) = (centroid(&spectrum(before)), centroid(&spectrum(after)));
    let q = f64::from(calm().q);
    let slow_expected = filter_centroid(band_center(calm(), 0.1), q);
    let fast_expected = filter_centroid(band_center(calm(), 0.9), q);
    let step = rms_db(after) - rms_db(before);
    let step_expected = authored_db(0.9, 1.0) - authored_db(0.1, 1.0);
    eprintln!(
        "wind pin moved 0.1 to 0.9: centroid {slow:.1} to {fast:.1} Hz, expected {slow_expected:.1} to {fast_expected:.1}; level step {step:.3} dB, expected {step_expected:.3}"
    );
    assert!((slow / slow_expected - 1.0).abs() < CENTROID_TOLERANCE);
    assert!((fast / fast_expected - 1.0).abs() < CENTROID_TOLERANCE);
    assert!((step - step_expected).abs() < 2.0 * LEVEL_TOLERANCE_DB);
}

#[test]
fn rendering_allocates_nothing() {
    let graph = prepared(&driven(WindOptions::default(), 0.5, 1.0), 0.1);
    let mut renderer =
        acacia_audio_mixer::graph_runtime::instantiate_source_graph(&graph, None, &AudioMemory::default()).unwrap();
    let operations = measure_memory_operations(|| {
        for frame in 0..4_800 {
            renderer.sample(frame, 1.0, &mut [0.0; acacia_audio_core::MAX_AUDIO_CHANNELS]);
        }
        renderer.begin_tail();
        for frame in 4_800..9_600 {
            renderer.sample(frame, 1.0, &mut [0.0; acacia_audio_core::MAX_AUDIO_CHANNELS]);
        }
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));

    let (mut audio, mut mixer, rx) = engine();
    audio.play(&graph, &AudioPlayOptions::default()).unwrap();
    apply(&mut mixer, &rx);
    let mut output = vec![0.0; 4_800];
    let operations = measure_memory_operations(|| mix(&mut mixer, &mut output, 64));
    assert!(output.iter().any(|sample| sample.abs() > 0.01));
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
}

#[test]
fn a_graph_holding_wind_is_replaced_on_its_exact_sample() {
    let seeded = |seed| WindOptions {
        seed,
        ..Default::default()
    };
    let old = prepared(&driven(seeded(3), 0.5, 1.0), 0.0);
    let new = prepared(&driven(seeded(4), 0.5, 1.0), 0.0);
    let alone = |graph: &AudioSourceGraph| {
        let (mut audio, mut mixer, rx) = engine();
        audio.play(graph, &AudioPlayOptions::default()).unwrap();
        apply(&mut mixer, &rx);
        let mut output = vec![0.0; 4_000];
        mix(&mut mixer, &mut output, 64);
        output
    };

    let (mut audio, mut mixer, rx) = engine();
    let voice = audio.play(&old, &AudioPlayOptions::default()).unwrap();
    audio.replace_graph(voice, &new, 1_000, AudioFade::IMMEDIATE).unwrap();
    apply(&mut mixer, &rx);
    let mut output = vec![0.0; 4_000];
    let operations = measure_memory_operations(|| mix(&mut mixer, &mut output, 64));
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));

    assert_eq!(
        audio.graph_replacement_state(voice).unwrap(),
        AudioGraphReplacementState::Complete
    );
    assert_eq!(&output[..1_000], &alone(&old)[..1_000]);
    assert_eq!(&output[1_000..], &alone(&new)[..3_000]);
    audio
        .set_graph_value(voice, "speed", AudioGraphValue::Float(0.9), 4_100)
        .expect("the replacement's own pins answer");
}

#[test]
fn a_crossfaded_replacement_completes_with_wind_on_both_sides() {
    let old = prepared(&driven(WindOptions::default(), 0.5, 1.0), 0.05);
    let new = prepared(
        &driven(
            WindOptions {
                seed: 5,
                ..Default::default()
            },
            0.8,
            1.0,
        ),
        0.05,
    );
    let (mut audio, mut mixer, rx) = engine();
    let voice = audio.play(&old, &AudioPlayOptions::default()).unwrap();
    audio.replace_graph(voice, &new, 480, AudioFade::linear(0.01)).unwrap();
    apply(&mut mixer, &rx);
    let mut output = vec![0.0; 9_600];
    let operations = measure_memory_operations(|| mix(&mut mixer, &mut output, 64));
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert!(output[8_000..].iter().any(|sample| sample.abs() > 0.01));
    assert_eq!(
        audio.graph_replacement_state(voice).unwrap(),
        AudioGraphReplacementState::Complete
    );
}

#[test]
fn a_snapshot_resumes_the_same_samples_through_moves_and_the_tail() {
    let source = prepared(&driven(WindOptions::default(), 0.5, 1.0), 0.05);
    let mut original =
        acacia_audio_mixer::graph_runtime::instantiate_source_graph(&source, None, &AudioMemory::default()).unwrap();
    for frame in 0..2_711 {
        original.sample(frame, 0.791, &mut [0.0; acacia_audio_core::MAX_AUDIO_CHANNELS]);
    }
    let size = original.snapshot_size().unwrap();
    let mut bytes = vec![0; size];
    let mut writer = std::io::Cursor::new(bytes.as_mut_slice());
    let operations = measure_memory_operations(|| {
        assert_eq!(original.snapshot_size().unwrap(), size);
        assert_eq!(original.write_snapshot(&mut writer).unwrap(), size);
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));

    let mut restored =
        acacia_audio_mixer::graph_runtime::instantiate_source_graph(&source, None, &AudioMemory::default()).unwrap();
    restored.load_snapshot(&bytes).unwrap();
    for frame in 2_711..9_000 {
        if frame == 7_000 {
            original.begin_tail();
            restored.begin_tail();
        }
        let rate = if frame < 5_000 { 1.319 } else { 0.713 };
        let mut expected = [0.0; acacia_audio_core::MAX_AUDIO_CHANNELS];
        let mut actual = [0.0; acacia_audio_core::MAX_AUDIO_CHANNELS];
        let expected_end = original.sample(frame, rate, &mut expected);
        let actual_end = restored.sample(frame, rate, &mut actual);
        assert_eq!(actual.map(f32::to_bits), expected.map(f32::to_bits), "frame {frame}");
        assert_eq!(actual_end, expected_end);
    }

    let mut trailing = bytes.clone();
    trailing.push(0);
    for invalid in [&bytes[..bytes.len() - 1], &[], &trailing] {
        assert!(
            acacia_audio_mixer::graph_runtime::instantiate_source_graph(&source, None, &AudioMemory::default())
                .unwrap()
                .load_snapshot(invalid)
                .is_err()
        );
    }
}

#[test]
fn restore_refuses_state_the_node_could_not_have_reached() {
    let mut wind = Wind::new(WindOptions::default(), SAMPLE_RATE);
    for _ in 0..64 {
        wind.sample(0.5, 1.0, 1.0, false);
    }
    let good = wind.state();
    let mut noise = good;
    noise.noise = 0;
    let mut band = good;
    band.band = f64::NAN;
    let mut speed = good;
    speed.speed = 1.5;
    let mut intensity = good;
    intensity.intensity = f64::INFINITY;
    for bad in [noise, band, speed, intensity] {
        assert_eq!(wind.restore(bad), Err(AudioProcessorSnapshotError::InvalidState));
        assert_eq!(wind.state(), good, "a refused restore changed the node");
    }
    assert_eq!(wind.restore(good), Ok(()));
}

#[test]
fn a_pin_value_that_is_not_finite_holds_the_last_one() {
    let mut driven = Wind::new(calm(), SAMPLE_RATE);
    let mut held = Wind::new(calm(), SAMPLE_RATE);
    for _ in 0..4_800 {
        let expected = driven.sample(0.5, 1.0, 1.0, false);
        assert_eq!(held.sample(f32::NAN, f32::INFINITY, 1.0, false), expected);
    }
}
