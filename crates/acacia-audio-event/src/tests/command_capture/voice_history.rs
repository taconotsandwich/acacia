use acacia_audio_core::PreparedResampleHistory;
use acacia_audio_core::channels::SpeakerLayout;
use acacia_audio_device::command_capture::RecordedPreparedVoice;
use acacia_audio_effects::dsp::DspEffectConfig;
use acacia_audio_mixer::command_capture::AudioCommandCaptureOptions;
use acacia_audio_mixer::mixer::RenderLimits;
use acacia_audio_mixer::voice::modulation::LfoWaveform;
use acacia_audio_mixer::voice::modulation::MAX_MODULATORS;
use acacia_audio_mixer::voice::modulation::Modulator;
use acacia_audio_mixer::voice::modulation::ModulatorSource;
use acacia_audio_mixer::voice::time_stretch::TimeStretchOptions;
use acacia_audio_mixer::voice::time_stretch::TimeStretchQuality;

use super::*;
use acacia_audio_mixer::command_capture::{
    graph_replay::{GraphReplayRegistry, ReplayContext},
    transition_voice::BorrowedPreparedVoice,
};
use acacia_audio_mixer::dsp::chain::EffectChain;
use acacia_audio_mixer::voice::time_stretch::processor::PreparedTimeStretchInternal;
use acacia_audio_mixer::{
    command_capture::analyzers::replay::AnalyzerReplayRegistry,
    command_capture::stream::replay::StreamReplayRegistry,
};

pub(super) fn context(run: &Run) -> ReplayContext {
    let capture = run
        .audio
        .capture_commands(AudioCommandCaptureOptions {
            max_checkpoint_bytes: 256,
            max_input_bytes: 256,
            max_render_blocks: 1,
            ..Default::default()
        })
        .unwrap();
    capture.stop();
    let log = capture.snapshot().rehost::<RuntimeHost>();
    ReplayContext {
        analyzers: AnalyzerReplayRegistry::new(
            &[],
            vec![],
            None,
            &acacia_audio_core::AudioMemory::default(),
        )
        .unwrap(),
        streams: StreamReplayRegistry::new(
            &[],
            vec![],
            None,
            &acacia_audio_core::AudioMemory::default(),
        )
        .unwrap(),
        graphs: GraphReplayRegistry::new(&log, &acacia_audio_core::AudioMemory::default()).unwrap(),
        schedule: acacia_audio_mixer::clock::deadline::recording::ReplaySchedule::new(
            run.audio.clock_handle(),
            &acacia_audio_core::AudioMemory::default(),
        ),
        decision_failure: acacia_audio_mixer::command_capture::graph_replay::ReplayFailure::new(
            &acacia_audio_core::AudioMemory::default(),
        )
        .unwrap(),
    }
}

pub(super) fn playing(channels: u16, stretch: bool) -> Run {
    let run = Run::new();
    let samples: Vec<_> = (0..311 * usize::from(channels))
        .map(|index| {
            ((index / usize::from(channels)) as f32 * 0.093
                + (index % usize::from(channels)) as f32 * 0.17)
                .sin()
                * 0.31
        })
        .collect();
    let mut modulators = [None; MAX_MODULATORS];
    modulators[0] = Some(Modulator::volume(ModulatorSource::Random {
        min: 0.5,
        max: 0.9,
        rate_hz: 799.1,
        seed: 717,
    }));
    modulators[1] = Some(Modulator::volume(ModulatorSource::Lfo {
        waveform: LfoWaveform::Triangle,
        frequency_hz: 701.7,
        phase: 0.13,
        min: 0.3,
        max: 0.9,
    }));
    run.audio
        .try_send(AudioCommand::PlayVoice {
            voice_id: VoiceId(77),
            source: acacia_audio_mixer::voice::source::VoiceSource::Buffer,
            clip_data: samples.into(),
            clip_sample_rate: 44100,
            clip_channels: channels,
            start: VoiceStart {
                resample_history: PreparedResampleHistory::new(
                    channels,
                    &acacia_audio_core::AudioMemory::default(),
                )
                .unwrap(),
                looping: true,
                loop_region: Some(17..291),
                playback_rate: 0.913,
                fade_in: Fade::s_curve(0.013),
                modulators,
                effects: EffectChain::from_config(
                    &[DspEffectConfig::Delay {
                        time_ms: 0.5,
                        feedback: 0.3,
                        mix: 0.17,
                    }],
                    RenderLimits::new(64, 2),
                    48000,
                    &acacia_audio_core::AudioMemory::default(),
                )
                .unwrap(),
                time_stretch: stretch.then(|| {
                    acacia_audio_mixer::voice::time_stretch::PreparedTimeStretch::new(
                        TimeStretchOptions {
                            tempo: 0.73,
                            transpose_semitones: 3.7,
                            quality: TimeStretchQuality::LowLatency,
                        },
                        usize::from(channels),
                        44100,
                        &acacia_audio_core::AudioMemory::default(),
                    )
                    .unwrap()
                }),
                ..Default::default()
            },
        })
        .unwrap();
    run
}

pub(super) fn record(run: &Run) -> RecordedPreparedVoice {
    let voice = run.mixer.active_voices.get(&VoiceId(77)).unwrap();
    let mut bytes = vec![0; 8 * 1024 * 1024];
    let mut length = 0;
    let memory = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        let borrowed = BorrowedPreparedVoice::capture(voice).unwrap();
        let capacity = bytes.len();
        let mut output = bytes.as_mut_slice();
        serde_json::to_writer(&mut output, &borrowed).unwrap();
        length = capacity - output.len();
    });
    assert_eq!((memory.allocations, memory.deallocations), (0, 0));
    serde_json::from_slice(&bytes[..length]).unwrap()
}

#[test]
fn command_capture_voice_history_continues_resampling_modulation_effects_and_loops() {
    for channels in [1, 2, 9, 64] {
        for history in [1, 17, 129] {
            compare(channels, history, false);
        }
    }
    for channels in [1, 2] {
        compare(channels, 2173, true);
    }
}

fn compare(channels: u16, history: usize, stretch: bool) {
    let mut original = playing(channels, stretch);
    original.render(history);
    let recorded = record(&original);
    if history > 1 {
        assert!(!recorded.resample_history_bits.is_empty());
    }
    if !stretch {
        assert_ne!(recorded.resample_phase_bits, 0);
    }
    let mut restored = Run::new();
    let voice = recorded
        .rehost::<RuntimeHost>()
        .prepare(&SpeakerLayout::stereo(), 48000, &mut context(&restored))
        .unwrap();
    restored.mixer.active_voices.insert(voice);
    restored.mixer.clock.advance(history as u64);
    original.samples.clear();
    for frames in [1, 37, 64, 103, 711] {
        original.render(frames);
        restored.render(frames);
        assert_eq!(
            original.samples, restored.samples,
            "channels {channels}, history {history}, stretch {stretch}, chunk {frames}"
        );
        let original = original.mixer.active_voices.get(&VoiceId(77)).unwrap();
        let restored = restored.mixer.active_voices.get(&VoiceId(77)).unwrap();
        assert_eq!(original.playback_position, restored.playback_position);
        assert_eq!(
            original.resample_phase.to_bits(),
            restored.resample_phase.to_bits()
        );
    }
}

#[test]
fn command_capture_voice_history_rejects_invalid_samples_phase_and_modulator_definitions() {
    let mut run = playing(2, false);
    run.render(37);
    let recorded = record(&run);
    for fault in 0..7 {
        let mut broken = recorded.clone();
        match fault {
            0 => broken.resample_phase_bits = f64::NAN.to_bits(),
            1 => broken.resample_phase_bits = (-0.1_f64).to_bits(),
            2 => {
                broken.resample_history_bits.pop();
            }
            3 => broken.resample_history_bits[0] = f32::INFINITY.to_bits(),
            4 => broken.resample_history_bits.resize(1000, 0),
            5 => broken.modulators[0] = None,
            6 => broken.modulators[0].as_mut().unwrap().phase_bits = 1_f64.to_bits(),
            _ => unreachable!(),
        }
        assert!(
            broken
                .rehost::<RuntimeHost>()
                .prepare(&SpeakerLayout::stereo(), 48000, &mut context(&run))
                .is_err(),
            "fault {fault}"
        );
    }
}
