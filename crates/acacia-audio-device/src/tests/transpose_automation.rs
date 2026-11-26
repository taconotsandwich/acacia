use crate::*;
use acacia_audio_clock::FadeShape;

use acacia_audio_clock::{AutomationHandle, AutomationPoint, ClockAutomationTarget};
use acacia_audio_core::{AudioError, VoiceId, clip::AudioClip};
use acacia_audio_mixer::mixer::state::MixerEngineInternal;
use acacia_audio_mixer::{command::AudioCommand, config::AudioConfig, state::options::PlayOptions};
use acacia_audio_pcm::push::AudioPcmStreamOptions;
use acacia_audio_voice::{
    voice::monitor::PlaybackState, voice::oscillator::OscillatorOptions,
    voice::preset::AudioPreset, voice::time_stretch::TimeStretchOptions,
    voice::time_stretch::TimeStretchQuality,
};
use std::sync::Arc;

const RATE: u32 = 48_000;
const ORIGIN: u64 = 1 << 42;

struct Fixture {
    audio: AudioState,
    engine: MixerEngine,
    commands: crossbeam_channel::Receiver<AudioCommand>,
    voice: VoiceId,
}

fn point(sample: u64, value: f32) -> AutomationPoint {
    AutomationPoint {
        dsp_sample: ORIGIN + sample,
        value,
        shape: FadeShape::Linear,
    }
}

impl Fixture {
    fn new(capacity: usize, start: u64, length: usize) -> Self {
        Self::with_preset(capacity, start, length, None)
    }

    fn with_preset(
        capacity: usize,
        start: u64,
        length: usize,
        preset: Option<AudioPreset>,
    ) -> Self {
        let config = AudioConfig {
            sample_rate: RATE,
            buffer_size: 64,
            ..Default::default()
        };
        let (sender, commands) = crossbeam_channel::bounded(capacity);
        let mut audio = AudioState::new(sender, &config);
        let mut engine = MixerEngine::new_from_config(&config);
        engine
            .prepare_render(acacia_audio_core::RenderLimits::new(64, 1), RATE)
            .unwrap();
        let runtime =
            acacia_audio_io::runtime_control::AudioRuntimeControl::new(Default::default());
        runtime.set_render_resources(engine.render_resources().unwrap());
        audio.runtime_control = Some(runtime);
        engine.clock = audio.clock_handle();
        engine.advance_clock(ORIGIN);
        let samples: Arc<[f32]> = (0..length)
            .map(|index| (std::f32::consts::TAU * 375.0 * index as f32 / RATE as f32).sin() * 0.4)
            .collect::<Vec<_>>()
            .into();
        let voice = audio
            .play(
                &AudioClip::buffered(
                    samples,
                    RATE,
                    1,
                    length as u64,
                    length as f64 / f64::from(RATE),
                ),
                &PlayOptions {
                    preset,
                    start_at: Some((ORIGIN + start).into()),
                    time_stretch: TimeStretchOptions {
                        quality: TimeStretchQuality::LowLatency,
                        ..Default::default()
                    },
                    ..Default::default()
                },
            )
            .unwrap();
        Self {
            audio,
            engine,
            commands,
            voice,
        }
    }

    fn schedule(&mut self, points: &[AutomationPoint]) -> Result<AutomationHandle, AudioError> {
        self.audio.schedule_automation(
            ClockAutomationTarget::VoiceTransposition(self.voice),
            points,
        )
    }

    fn drain(&mut self) {
        let memory = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
            while let Ok(command) = self.commands.try_recv() {
                self.engine.apply_command(command).unwrap();
            }
        });
        assert_eq!((memory.allocations, memory.deallocations), (0, 0));
    }

    fn render(&mut self, output: &mut [f32], chunk: usize) {
        self.drain();
        let memory = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
            for block in output.chunks_mut(chunk) {
                self.engine.render(block, block.len(), 1, RATE);
                self.engine.advance_clock(block.len() as u64);
            }
        });
        assert_eq!((memory.allocations, memory.deallocations), (0, 0));
    }
}

#[path = "transpose_modulation.rs"]
mod transpose_modulation;

fn frequency(samples: &[f32]) -> f64 {
    let crossings: Vec<_> = samples
        .windows(2)
        .enumerate()
        .filter(|(_, pair)| pair[0] <= 0.0 && pair[1] > 0.0)
        .map(|(i, pair)| i as f64 - f64::from(pair[0]) / f64::from(pair[1] - pair[0]))
        .collect();
    assert!(crossings.len() >= 8);
    (crossings.len() - 1) as f64 * f64::from(RATE) / (crossings.last().unwrap() - crossings[0])
}

#[test]
fn transpose_curves_are_callback_independent_and_preserve_source_duration() {
    let points = [
        point(0, 0.0),
        point(7_000, 0.0),
        point(9_000, 12.0),
        point(15_000, 12.0),
        point(17_000, -12.0),
    ];
    let mut reference = Vec::new();
    for chunk in [1, 13, 257] {
        let mut f = Fixture::new(4, 31, 24_000);
        let handle = f.schedule(&points).unwrap();
        assert_eq!(f.audio.automation_points(handle).unwrap(), points);
        assert_eq!(
            f.audio.time_stretch(f.voice).unwrap().transpose_semitones,
            0.0
        );
        assert!(f.audio.time_stretch_lookahead_frames(f.voice).unwrap() > 0);
        let monitor = f.audio.voice_monitor(f.voice).unwrap();
        let mut output = vec![0.0; 25_000];
        f.render(&mut output, chunk);
        assert!(output[..31].iter().all(|sample| *sample == 0.0));
        assert!(output[24_032..].iter().all(|sample| *sample == 0.0));
        assert_eq!(monitor.read().state, PlaybackState::Finished);
        assert!((monitor.position_seconds() - 0.5).abs() < 1e-8);
        for (range, expected) in [
            (2_000..6_000, 375.0),
            (11_000..14_000, 750.0),
            (20_000..23_500, 187.5),
        ] {
            let hz = frequency(&output[range]);
            assert!(
                (hz / expected - 1.0).abs() < 0.03,
                "{chunk}: {hz} != {expected}"
            );
        }
        if reference.is_empty() {
            reference = output;
        } else {
            assert_eq!(reference, output, "callback size {chunk}");
        }
    }
}

#[test]
fn transpose_cancel_reveals_latest_base_and_keeps_tempo() {
    let mut f = Fixture::new(8, 0, 48_000);
    let handle = f.schedule(&[point(0, 12.0)]).unwrap();
    f.audio.set_transpose_semitones(f.voice, -12.0).unwrap();
    let mut output = vec![0.0; 8_000];
    f.render(&mut output, 127);
    assert!((frequency(&output[4_000..]) / 750.0 - 1.0).abs() < 0.03);
    assert_eq!(
        f.audio.time_stretch(f.voice).unwrap().transpose_semitones,
        -12.0
    );
    f.audio.cancel_automation(handle).unwrap();
    f.render(&mut output, 131);
    assert!((frequency(&output[4_000..]) / 187.5 - 1.0).abs() < 0.03);
    let monitor = f.audio.voice_monitor(f.voice).unwrap();
    assert!((monitor.position_seconds() * f64::from(RATE) - 16_000.0).abs() < 1e-6);
    assert!(f.audio.automation_points(handle).is_err());
}

#[test]
fn transpose_preparation_and_curve_installation_are_one_queue_transaction() {
    let mut f = Fixture::new(1, 0, 48_000);
    assert!(matches!(
        f.schedule(&[point(0, 12.0)]),
        Err(AudioError::CommandQueueFull)
    ));
    assert_eq!(f.audio.time_stretch_lookahead_frames(f.voice).unwrap(), 0);
    f.drain();
    for value in [-24.1, 24.1, f32::NAN, f32::INFINITY] {
        assert!(f.schedule(&[point(0, value)]).is_err());
        assert!(f.commands.is_empty());
    }
    let empty = f.schedule(&[]).unwrap();
    assert_eq!(f.audio.time_stretch_lookahead_frames(f.voice).unwrap(), 0);
    f.drain();
    f.audio
        .replace_automation(empty, &[point(0, 12.0)])
        .unwrap();
    assert!(f.audio.time_stretch_lookahead_frames(f.voice).unwrap() > 0);
    assert!(matches!(
        f.audio.cancel_automation(empty),
        Err(AudioError::CommandQueueFull)
    ));
    assert_eq!(f.audio.automation_points(empty).unwrap(), &[point(0, 12.0)]);
    f.drain();
    f.audio.cancel_automation(empty).unwrap();
    f.drain();
    assert!(f.audio.automation_points(empty).is_err());
}

#[test]
fn scheduled_transposition_does_not_change_earlier_audio_and_responds_within_lookahead() {
    let boundary = 2_048;
    let mut baseline = Fixture::new(4, 0, 8_192);
    baseline.schedule(&[point(0, 0.0)]).unwrap();
    let mut automated = Fixture::new(4, 0, 8_192);
    automated
        .schedule(&[
            point(0, 0.0),
            point(boundary, 0.0),
            point(boundary + 1, 12.0),
        ])
        .unwrap();
    let lookahead = automated
        .audio
        .time_stretch_lookahead_frames(automated.voice)
        .unwrap();
    let mut plain = vec![0.0; 8_192];
    let mut changed = vec![0.0; 8_192];
    baseline.render(&mut plain, 257);
    automated.render(&mut changed, 257);
    assert_eq!(&plain[..boundary as usize], &changed[..boundary as usize]);
    let first_difference = plain
        .iter()
        .zip(&changed)
        .position(|(a, b)| (a - b).abs() > 1e-5)
        .unwrap();
    assert!(first_difference > boundary as usize);
    assert!(
        first_difference <= (boundary + u64::from(lookahead)) as usize,
        "response at {first_difference}, boundary {boundary}, lookahead {lookahead}"
    );
    assert!((frequency(&changed[5_000..]) / 750.0 - 1.0).abs() < 0.03);
}

#[test]
fn transpose_curves_work_on_external_pcm_and_preserve_the_finished_cursor() {
    let mut f = Fixture::new(8, 48_000, 1);
    let mut stream = f
        .audio
        .play_pcm_stream(AudioPcmStreamOptions {
            sample_rate: RATE,
            channels: 1,
            latency_ms: 1_000,
            ..Default::default()
        })
        .unwrap();
    f.voice = stream.voice();
    let samples: Vec<_> = (0..16_000)
        .map(|index| (std::f32::consts::TAU * 375.0 * index as f32 / RATE as f32).sin() * 0.4)
        .collect();
    assert_eq!(stream.write_interleaved(&samples), samples.len());
    stream.finish();
    f.schedule(&[point(0, 12.0)]).unwrap();
    let mut output = vec![0.0; 17_000];
    f.render(&mut output, 73);
    assert!((frequency(&output[6_000..15_000]) / 750.0 - 1.0).abs() < 0.03);
    assert!(output[16_001..].iter().all(|sample| *sample == 0.0));
    assert!(stream.status().voice_finished);
    assert!((stream.completion().position_seconds() * f64::from(RATE) - 16_000.0).abs() < 1e-6);
    assert_eq!(stream.status().underrun_frames, 0);
}

#[test]
fn transpose_curves_reject_generators_and_unknown_voices_before_queueing() {
    let mut f = Fixture::new(4, 0, 1);
    let oscillator = f
        .audio
        .play_oscillator(OscillatorOptions::default(), &PlayOptions::default())
        .unwrap();
    let queued = f.commands.len();
    for voice in [oscillator, VoiceId(u32::MAX)] {
        assert!(
            f.audio
                .schedule_automation(
                    ClockAutomationTarget::VoiceTransposition(voice),
                    &[point(0, 12.0)]
                )
                .is_err()
        );
        assert_eq!(f.commands.len(), queued);
    }
    f.drain();
}
