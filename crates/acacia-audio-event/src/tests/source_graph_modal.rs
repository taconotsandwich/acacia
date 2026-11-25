//! The modal bank measured: each mode's frequency, gain and decay, and what a
//! retrigger, a velocity, the playback rate and the tail do to them.

use acacia_audio_core::{AudioMemory, channels::SpeakerLayout};
use acacia_audio_device::{
    AudioState, source_graph::SourceGraphDefinition, source_graph::SourceGraphNodeKind,
};
use acacia_audio_mixer::mixer::state::MixerEngine;
use acacia_audio_mixer::{command::AudioCommand, config::AudioConfig, state::options::PlayOptions};
use acacia_audio_source_graph::{
    GraphPin, GraphSignal, GraphValue, SourceGraph, SourceGraphOptions,
};

use acacia_audio_source_graph::modal::{Modal, ModalMaterial, ModalMode, ModalOptions, ModeState};
use realfft::RealFftPlanner;
use std::f64::consts::PI;

#[path = "source_graph_modal_machinery.rs"]
mod machinery;

const SAMPLE_RATE: u32 = 48_000;
const RATE: f64 = SAMPLE_RATE as f64;
const FREQUENCY_TOLERANCE: f64 = 0.001;
const DECAY_TOLERANCE: f64 = 0.01;
const GAIN_TOLERANCE_DB: f64 = 0.05;

const AUTHORED: [ModalMode; 4] = [
    ModalMode {
        frequency: 220.0,
        decay: 2.0,
        gain: 0.5,
    },
    ModalMode {
        frequency: 587.3,
        decay: 1.2,
        gain: 0.25,
    },
    ModalMode {
        frequency: 1_400.0,
        decay: 0.8,
        gain: 0.15,
    },
    ModalMode {
        frequency: 3_100.5,
        decay: 0.5,
        gain: 0.1,
    },
];

fn authored(modes: &[ModalMode]) -> ModalOptions {
    ModalOptions {
        modes: modes.to_vec(),
        ..Default::default()
    }
}

fn one_mode(frequency: f32, decay: f32, gain: f32) -> ModalOptions {
    authored(&[ModalMode {
        frequency,
        decay,
        gain,
    }])
}

fn pin(node: u32, name: &str) -> GraphPin {
    GraphPin::new(node, name)
}

/// A bank struck once on the first frame.
fn struck_at_start(options: ModalOptions) -> SourceGraphDefinition {
    let mut graph = SourceGraphDefinition::default();
    graph
        .node(1, SourceGraphNodeKind::Modal { options })
        .node(2, SourceGraphNodeKind::OnStart)
        .connect(pin(2, "out"), pin(1, "strike"))
        .output("audio", pin(1, "audio"));
    graph
}

/// A bank struck by named `strike` and `velocity` inputs.
fn struck_by_inputs(options: ModalOptions) -> SourceGraphDefinition {
    let mut graph = SourceGraphDefinition::default();
    graph
        .node(1, SourceGraphNodeKind::Modal { options })
        .node(
            2,
            SourceGraphNodeKind::Input {
                name: "strike".into(),
                signal: GraphSignal::Trigger,
                default: None,
            },
        )
        .node(
            3,
            SourceGraphNodeKind::Input {
                name: "velocity".into(),
                signal: GraphSignal::Float,
                default: Some(GraphValue::Float(1.0)),
            },
        )
        .connect(pin(2, "out"), pin(1, "strike"))
        .connect(pin(3, "out"), pin(1, "velocity"))
        .output("audio", pin(1, "audio"));
    graph
}

fn prepared(graph: &SourceGraphDefinition, tail_seconds: f32) -> SourceGraph {
    graph
        .prepare(
            &AudioMemory::default(),
            None,
            SAMPLE_RATE,
            SourceGraphOptions {
                tail_seconds,
                control_capacity: 16,
            },
            |_| None,
        )
        .unwrap()
}

fn render_at(graph: &SourceGraphDefinition, frames: usize, playback_rate: f32) -> Vec<f32> {
    let graph = prepared(graph, 0.0);
    let mut renderer = acacia_audio_mixer::graph_runtime::instantiate_source_graph(
        &graph,
        None,
        &AudioMemory::default(),
    )
    .unwrap();
    (0..frames)
        .map(|frame| renderer.sample(frame as u64, playback_rate).0[0])
        .collect()
}

/// The spectrum's peak within 3% of `around`, refined by a parabola through the
/// log magnitudes around the bin.
fn peak_frequency(samples: &[f32], around: f64) -> f64 {
    let size = samples.len();
    let fft = RealFftPlanner::<f64>::new().plan_fft_forward(size);
    let (mut input, mut output) = (fft.make_input_vec(), fft.make_output_vec());
    for (index, (slot, sample)) in input.iter_mut().zip(samples).enumerate() {
        *slot = f64::from(*sample) * hann(index, size);
    }
    fft.process(&mut input, &mut output).unwrap();
    let hertz = RATE / size as f64;
    let first = ((around * 0.97 / hertz) as usize).max(1);
    let last = (around * 1.03 / hertz).ceil() as usize;
    let bin = (first..=last)
        .max_by(|a, b| output[*a].norm().total_cmp(&output[*b].norm()))
        .unwrap();
    let level = |bin: usize| output[bin].norm().ln();
    let (a, b, c) = (level(bin - 1), level(bin), level(bin + 1));
    (bin as f64 + 0.5 * (a - c) / (a - 2.0 * b + c)) * hertz
}

fn hann(index: usize, size: usize) -> f64 {
    0.5 - 0.5 * (2.0 * PI * index as f64 / size as f64).cos()
}

/// The amplitude of one known frequency under a Hann window. Reading it at the
/// frequency itself leaves no scalloping between FFT bins to correct for.
fn amplitude_at(samples: &[f32], frequency: f64) -> f64 {
    let step = 2.0 * PI * frequency / RATE;
    let (mut re, mut im, mut weight) = (0.0, 0.0, 0.0);
    for (index, sample) in samples.iter().enumerate() {
        let window = hann(index, samples.len());
        let (sin, cos) = (step * index as f64).sin_cos();
        re += f64::from(*sample) * window * cos;
        im += f64::from(*sample) * window * sin;
        weight += window;
    }
    2.0 * (re * re + im * im).sqrt() / weight
}

struct Measured {
    frequency: f64,
    decay: f64,
    gain: f64,
}

/// One mode out of a struck render: its frequency from the first window, then a
/// line through its windowed level in dB while that is within `range_db` of its
/// start. The line's slope is the decay, and where it meets the strike the gain,
/// less what a Hann window reads high over an exponential: for a window of half
/// length H and a decay rate a, with x = aH, that is sinh(x)/x * pi^2/(pi^2+x^2).
fn measure(samples: &[f32], mode: &ModalMode, window: usize, range_db: f64) -> Measured {
    let hop = window / 4;
    let frequency = peak_frequency(&samples[..window], f64::from(mode.frequency));
    let mut points = Vec::new();
    for start in (0..samples.len() - window).step_by(hop) {
        let amplitude = amplitude_at(&samples[start..start + window], frequency);
        let center = (start + window / 2) as f64 / RATE;
        points.push((center, 20.0 * amplitude.log10()));
    }
    let top = points[0].1;
    let points: Vec<_> = points
        .into_iter()
        .take_while(|(_, level)| *level > top - range_db)
        .collect();
    assert!(points.len() >= 3, "only {} windows to fit", points.len());
    let count = points.len() as f64;
    let mean_t = points.iter().map(|p| p.0).sum::<f64>() / count;
    let mean_db = points.iter().map(|p| p.1).sum::<f64>() / count;
    let slope = points
        .iter()
        .map(|p| (p.0 - mean_t) * (p.1 - mean_db))
        .sum::<f64>()
        / points.iter().map(|p| (p.0 - mean_t).powi(2)).sum::<f64>();
    let half_window = window as f64 / 2.0 / RATE;
    let x = -slope * 10f64.ln() / 20.0 * half_window;
    let window_reads_high = x.sinh() / x * (PI * PI / (PI * PI + x * x));
    Measured {
        frequency,
        decay: -60.0 / slope,
        gain: mean_db - slope * mean_t - 20.0 * window_reads_high.log10(),
    }
}

#[test]
fn each_mode_rings_at_its_authored_frequency_gain_and_decay() {
    let samples = render_at(
        &struck_at_start(authored(&AUTHORED)),
        3 * SAMPLE_RATE as usize,
        1.0,
    );
    assert_eq!(samples[0], 0.0, "a strike starts from zero");
    for mode in &AUTHORED {
        let measured = measure(&samples, mode, 8_192, 50.0);
        let expected_gain = 20.0 * f64::from(mode.gain).log10();
        eprintln!(
            "mode {} Hz: {:.3} Hz; decay {} s: {:.4} s; gain {expected_gain:.2} dB: {:.2} dB",
            mode.frequency, measured.frequency, mode.decay, measured.decay, measured.gain,
        );
        let frequency = f64::from(mode.frequency);
        assert!((measured.frequency / frequency - 1.0).abs() < FREQUENCY_TOLERANCE);
        assert!((measured.decay / f64::from(mode.decay) - 1.0).abs() < DECAY_TOLERANCE);
        assert!((measured.gain - expected_gain).abs() < GAIN_TOLERANCE_DB);
    }
}

#[test]
fn every_material_rings_at_the_modes_it_promises() {
    for material in [
        ModalMaterial::Metal,
        ModalMaterial::Wood,
        ModalMaterial::Glass,
        ModalMaterial::Stone,
    ] {
        let options = ModalOptions {
            material,
            fundamental_hz: 300.0,
            modes: Vec::new(),
        };
        let total: f32 = material.preset().iter().map(|mode| mode.gain).sum();
        assert!(
            (total - 1.0).abs() < 1e-5,
            "{material:?} gains sum to {total}"
        );
        let samples = render_at(
            &struck_at_start(options.clone()),
            4 * SAMPLE_RATE as usize,
            1.0,
        );
        let peak_sample = samples.iter().fold(0.0_f32, |peak, s| peak.max(s.abs()));
        assert!(peak_sample <= 1.0, "{material:?} peaks at {peak_sample}");
        for index in 0..options.count() {
            let mode = options.mode(index);
            let window = ((f64::from(mode.decay) * RATE * 0.25) as usize).clamp(1_024, 8_192);
            let measured = measure(&samples, &mode, window, 40.0);
            eprintln!(
                "{material:?} mode {index}: {} Hz measured {:.2}; decay {} s measured {:.4}",
                mode.frequency, measured.frequency, mode.decay, measured.decay,
            );
            let frequency = f64::from(mode.frequency);
            assert!((measured.frequency / frequency - 1.0).abs() < FREQUENCY_TOLERANCE);
            assert!((measured.decay / f64::from(mode.decay) - 1.0).abs() < DECAY_TOLERANCE);
        }
    }
}

fn engine() -> (
    AudioState,
    MixerEngine,
    crossbeam_channel::Receiver<AudioCommand>,
) {
    let config = AudioConfig {
        mix_layout: Some(SpeakerLayout::for_channels(1).unwrap()),
        buffer_size: 1024,
        ..Default::default()
    };
    let (tx, rx) = crossbeam_channel::bounded(64);
    (
        AudioState::new(tx, &config),
        MixerEngine::new_from_config(&config),
        rx,
    )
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

/// Struck on these frames through the real mixer, each at its velocity.
fn mixed(strikes: &[(u64, f32)], frames: usize, block: usize) -> Vec<f32> {
    let graph = prepared(&struck_by_inputs(authored(&AUTHORED)), 0.0);
    let (mut audio, mut mixer, rx) = engine();
    let voice = audio.play(&graph, &PlayOptions::default()).unwrap();
    for (frame, velocity) in strikes {
        audio
            .set_graph_value(voice, "velocity", GraphValue::Float(*velocity), *frame)
            .unwrap();
        audio.trigger_graph(voice, "strike", *frame).unwrap();
    }
    apply(&mut mixer, &rx);
    let mut output = vec![0.0; frames];
    mix(&mut mixer, &mut output, block);
    output
}

#[test]
fn a_retrigger_adds_to_what_still_rings_as_two_separate_strikes_would() {
    // 4800 frames after the first strike are 22 whole cycles of the strongest
    // mode, so here the two add. A retrigger keeps the phase of what is ringing:
    // at another moment the same strike can take energy out of that mode.
    let (first_strike, second_strike) = (100, 4_900);
    let frames = 24_000;
    let first = mixed(&[(first_strike, 1.0)], frames, 64);
    let second = mixed(&[(second_strike, 1.0)], frames, 64);
    let both = mixed(&[(first_strike, 1.0), (second_strike, 1.0)], frames, 64);
    let boundary = second_strike as usize;
    assert_eq!(&both[..boundary], &first[..boundary]);
    assert_eq!(second[boundary], 0.0, "the second strike starts from zero");
    for (index, sample) in both.iter().enumerate() {
        let sum = first[index] + second[index];
        assert!(
            (sample - sum).abs() < 2e-6,
            "frame {index}: {sample} against {sum}"
        );
    }
    let tail = |samples: &[f32]| rms(&samples[boundary..boundary + 2_400]);
    eprintln!(
        "after the retrigger: {:.4} against {:.4}",
        tail(&both),
        tail(&first)
    );
    assert!(
        tail(&both) > tail(&first) * 1.2,
        "the retrigger added nothing"
    );
}

fn rms(samples: &[f32]) -> f64 {
    (samples.iter().map(|s| f64::from(*s).powi(2)).sum::<f64>() / samples.len() as f64).sqrt()
}

#[test]
fn velocity_scales_a_strike_and_a_silent_one_does_nothing() {
    let full = mixed(&[(10, 1.0)], 9_600, 64);
    let half = mixed(&[(10, 0.5)], 9_600, 64);
    for (full, half) in full.iter().zip(&half) {
        assert!((full * 0.5 - half).abs() < 1e-6);
    }
    assert!(full.iter().any(|sample| sample.abs() > 0.05));

    let silent = mixed(&[(10, 0.0)], 9_600, 64);
    assert!(silent.iter().all(|sample| *sample == 0.0));
}

#[test]
fn render_is_independent_of_the_block_size_with_strikes_landing_anywhere() {
    let strikes = [(0, 1.0), (63, 0.5), (64, 0.25), (5_003, 1.0), (5_004, 0.75)];
    let first = mixed(&strikes, 12_000, 64);
    assert!(first.iter().any(|sample| sample.abs() > 0.05));
    for block in [1024, 17] {
        let other = mixed(&strikes, 12_000, block);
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
fn the_finished_pin_fires_once_when_the_bank_falls_silent_and_ends_the_graph() {
    let (gain, decay) = (1.0, 0.1);
    let mut graph = struck_at_start(one_mode(440.0, decay, gain));
    graph.output("finished", pin(1, "finished"));
    let graph = prepared(&graph, 0.0);
    let mut renderer = acacia_audio_mixer::graph_runtime::instantiate_source_graph(
        &graph,
        None,
        &AudioMemory::default(),
    )
    .unwrap();
    let ended = (0..24_000u64)
        .find(|frame| renderer.sample(*frame, 1.0).1)
        .expect("the graph did not finish");
    // The n-th rotation leaves the power at this, and it runs on frame n - 1.
    let radius = (-1000f64.ln() / (f64::from(decay) * RATE)).exp();
    let rotations = (1..)
        .find(|n| f64::from(gain).powi(2) * radius.powi(2 * n) < 1e-12)
        .unwrap();
    eprintln!(
        "finished on frame {ended}, {} s after the strike",
        ended as f64 / RATE
    );
    assert_eq!(ended, u64::try_from(rotations - 1).unwrap());

    let memory = AudioMemory::default();
    let mut bank = Modal::new(&authored(&AUTHORED[3..]), SAMPLE_RATE, &memory).unwrap();
    let ring = |bank: &mut Modal, strikes: &[usize]| {
        (0..64_000)
            .filter(|frame| {
                if strikes.contains(frame) {
                    bank.strike(1.0);
                }
                bank.sample(1.0).1
            })
            .count()
    };
    assert_eq!(ring(&mut bank, &[0, 1_000, 2_000]), 1);
    assert!(!bank.ringing());
    assert!(
        bank.states()
            .iter()
            .all(|state| *state == ModeState::default())
    );
    assert_eq!(bank.sample(1.0), (0.0, false));
    assert_eq!(ring(&mut bank, &[5]), 1, "the next ring fires again");
}

#[test]
fn strikes_are_ignored_while_draining_and_the_ring_carries_on() {
    let mut graph = SourceGraphDefinition::default();
    graph
        .node(
            1,
            SourceGraphNodeKind::Modal {
                options: one_mode(1_000.0, 0.2, 0.1),
            },
        )
        .node(2, SourceGraphNodeKind::Interval { seconds: 0.01 })
        .connect(pin(2, "out"), pin(1, "strike"))
        .output("audio", pin(1, "audio"));
    let graph = prepared(&graph, 0.5);
    let mut renderer = acacia_audio_mixer::graph_runtime::instantiate_source_graph(
        &graph,
        None,
        &AudioMemory::default(),
    )
    .unwrap();
    for frame in 0..4_800 {
        renderer.sample(frame, 1.0);
    }
    renderer.begin_tail();
    let tail: Vec<f32> = (4_800..14_400)
        .map(|frame| renderer.sample(frame, 1.0).0[0])
        .collect();
    let levels: Vec<f64> = tail
        .as_chunks::<960>()
        .0
        .iter()
        .map(|chunk| rms(chunk.as_slice()))
        .collect();
    assert!(
        levels[0] > 0.01,
        "the ring stopped at the tail: {}",
        levels[0]
    );
    assert!(
        levels.windows(2).all(|pair| pair[1] < pair[0]),
        "a strike landed in the tail: {levels:?}"
    );
}

#[test]
fn playback_rate_moves_the_modes_and_their_decay_together() {
    let frames = 2 * SAMPLE_RATE as usize;
    let samples = render_at(&struck_at_start(authored(&AUTHORED[..1])), frames, 2.0);
    let doubled = ModalMode {
        frequency: AUTHORED[0].frequency * 2.0,
        ..AUTHORED[0]
    };
    let measured = measure(&samples, &doubled, 8_192, 50.0);
    eprintln!(
        "at twice the rate: {:.3} Hz, decay {:.4} s",
        measured.frequency, measured.decay
    );
    assert!((measured.frequency / 440.0 - 1.0).abs() < FREQUENCY_TOLERANCE);
    assert!((measured.decay / 1.0 - 1.0).abs() < DECAY_TOLERANCE);
}

#[test]
fn a_mode_past_the_limit_is_muted_instead_of_folding_back() {
    let kept = ModalMode {
        frequency: 1_000.0,
        decay: 1.0,
        gain: 0.5,
    };
    let upper = ModalMode {
        frequency: 20_000.0,
        ..kept
    };
    // At the authored rate the upper mode is in range and rings.
    let both = struck_at_start(authored(&[kept, upper]));
    let alone = struck_at_start(authored(&[kept]));
    assert_ne!(render_at(&both, 4_096, 1.0), render_at(&alone, 4_096, 1.0));
    // At twice the rate it would fold back to 8 kHz. It leaves no trace instead.
    let doubled = render_at(&both, 4_096, 2.0);
    assert!(doubled.iter().any(|sample| sample.abs() > 0.1));
    assert_eq!(doubled, render_at(&alone, 4_096, 2.0));
}
