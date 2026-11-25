use crate::state::AudioStateInternal as _;
use crate::*;
use acacia_audio_clock::Fade;
use acacia_audio_clock::FadeShape;
use acacia_audio_clock::SendTap;
#[cfg(feature = "dimension-3d")]
use acacia_audio_core::channels::Speaker;
use acacia_audio_core::{AudioError, BusId, VoiceId, channels::SpeakerLayout, clip::AudioClip};

use acacia_audio_clock::{AutomationPoint, ClockAutomationTarget};
use acacia_audio_core::RenderLimits;
use acacia_audio_effects::dsp::DspEffectConfig;
use acacia_audio_mixer::mixer::state::MixerEngineInternal;
#[cfg(feature = "dimension-3d")]
use acacia_audio_mixer::state::options::Placement;
use acacia_audio_mixer::{
    command::AudioCommand, config::AudioConfig, config::BusConfig,
    mixer::compensation::LatencyCompensationState, mixer::compensation::LatencyCompensationStatus,
    state::options::PlayOptions, voice::modulation::LfoWaveform, voice::modulation::Modulator,
    voice::modulation::ModulatorSource, voice::monitor::PlaybackState, voice::monitor::VoiceStatus,
    voice::source::VoiceState,
};
use acacia_audio_spatial::reverb_zone::ReverbZone;
use acacia_benchmark_support::counting_alloc::{MemoryOperations, measure_memory_operations};

#[test]
fn compensation_uses_installed_voice_capacity_when_app_configuration_differs() {
    let installed = AudioConfig {
        sample_rate: 1_000,
        buffer_size: 16,
        physical_voices: 4,
        virtual_voices: 8,
        mix_layout: Some(SpeakerLayout::mono()),
        ..Default::default()
    };
    let requested = AudioConfig {
        physical_voices: 2,
        ..installed.clone()
    };
    let mut engine = MixerEngine::new_from_config(&installed);
    let control = crate::state::AudioRuntimeControl::new(Default::default());
    control.set_render_resources(engine.render_resources().unwrap());
    let generation = control.begin_generation();
    let (sender, mut receiver) = acacia_audio_clock::transport::runtime_channel(32);
    let (_reclaims, reclaim_rx) =
        acacia_audio_mixer::mixer::reclaim::reclaim_channel(4, &control.memory).unwrap();
    let mut audio = AudioState::from_runtime(
        sender,
        engine.clock_handle(),
        acacia_audio_mixer::stream::diagnostics::AudioDiagnostics::default(),
        reclaim_rx,
        control,
        generation,
        true,
        &requested,
    )
    .unwrap();
    let mut mixer = AudioMixer::new(&audio, &requested).unwrap();
    mixer.set_latency_compensation(8).unwrap();
    let clip = AudioClip::buffered(std::sync::Arc::from([0.25; 32]), 1_000, 1, 32, 0.032);
    for _ in 0..3 {
        audio.play(&clip, &PlayOptions::default()).unwrap();
    }
    while let Ok(command) = receiver.pop() {
        engine.apply_command(command.command).unwrap();
    }
    let mut output = [0.0; 16];
    engine.render(&mut output, 16, 1, 1_000);
    assert_eq!(
        mixer.latency_compensation().state,
        LatencyCompensationState::Active
    );
    assert_eq!(output[..8], [0.0; 8]);
    assert_eq!(output[8..], [0.75; 8]);
}

struct Harness {
    audio: AudioState,
    mixer: AudioMixer,
    engine: MixerEngine,
    receiver: crossbeam_channel::Receiver<AudioCommand>,
}

fn limiter(frames: f32) -> DspEffectConfig {
    DspEffectConfig::Limiter {
        ceiling_db: 0.0,
        lookahead_ms: frames,
        release_ms: 0.0,
    }
}

impl Harness {
    fn new() -> Self {
        Self::with_layout(SpeakerLayout::mono())
    }

    fn with_layout(layout: SpeakerLayout) -> Self {
        let config = AudioConfig {
            mix_layout: Some(layout.clone()),
            sample_rate: 1_000,
            buffer_size: 4,
            physical_voices: 4,
            buses: vec![
                BusConfig {
                    name: "Dry".into(),
                    id: Some(11),
                    ..Default::default()
                },
                BusConfig {
                    name: "Wet".into(),
                    id: Some(29),
                    effects: vec![limiter(3.0)],
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let (sender, receiver) = crossbeam_channel::bounded(16);
        let audio = AudioState::new(sender, &config);
        let mut mixer = AudioMixer::new(&audio, &config).unwrap();
        mixer.resources.limits = RenderLimits::new(4, layout.channels());
        let mut engine = MixerEngine::new_from_config(&config);
        engine
            .prepare_render(RenderLimits::new(4, layout.channels()), 1_000)
            .unwrap();
        engine.clock = audio.clock_handle();
        Self {
            audio,
            mixer,
            engine,
            receiver,
        }
    }

    fn play(&mut self, samples: &[f32], bus: u32, looping: bool) -> VoiceId {
        let clip = AudioClip::buffered(
            std::sync::Arc::from(samples),
            1_000,
            1,
            samples.len() as u64,
            samples.len() as f64 / 1_000.0,
        );
        self.audio
            .play(
                &clip,
                &PlayOptions {
                    bus: BusId(bus),
                    looping,
                    ..Default::default()
                },
            )
            .unwrap()
    }

    fn drain(&mut self) {
        while let Ok(command) = self.receiver.try_recv() {
            self.engine.apply_command(command).unwrap();
        }
    }

    fn render<const N: usize>(&mut self) -> [f32; N] {
        self.drain();
        let mut output = [0.0; N];
        self.engine.render(&mut output, N, 1, 1_000);
        self.engine.advance_clock(N as u64);
        output
    }
}

#[test]
fn reverb_zone_routes_deliver_delayed_samples_after_the_zone_is_removed() {
    let mut h = Harness::new();
    h.mixer.set_latency_compensation(8).unwrap();
    let voice = h.play(&[0.25], 11, false);
    h.audio
        .try_send(AudioCommand::SetVoicePosition {
            voice_id: voice,
            position: glam::Vec3::ZERO,
            source_rotation: None,
        })
        .unwrap();
    let zone = h
        .audio
        .add_reverb_zone(ReverbZone {
            bus: BusId(29),
            fade_seconds: 0.0,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(h.render::<2>(), [0.0; 2]);
    h.audio.remove_reverb_zone(zone).unwrap();
    let output = h.render::<14>();
    assert_eq!(output[..6], [0.0; 6]);
    assert!((output[6] - 0.5).abs() < 1e-5, "{output:?}");
    assert!(output[7..].iter().all(|value| value.abs() < 1e-5));
    assert_eq!(
        h.mixer.latency_compensation().state,
        LatencyCompensationState::Active
    );
}

#[test]
fn compensation_aligns_voice_bus_and_send_paths_at_the_fixed_budget() {
    for tap in [SendTap::PreFader, SendTap::PostFader] {
        let mut h = Harness::new();
        h.mixer.set_latency_compensation(8).unwrap();
        h.mixer.add_effect(BusId(0), &limiter(1.0)).unwrap();
        let voice = h.play(&[0.1], 11, false);
        h.audio.add_effect(voice, &limiter(2.0)).unwrap();
        h.audio.set_send(voice, BusId(29), 1.0, tap).unwrap();
        h.mixer.set_send(BusId(11), BusId(29), 1.0, tap).unwrap();
        h.play(&[0.1], 0, false);
        let output = h.render::<16>();
        assert_eq!(output[..8], [0.0; 8]);
        assert!((output[8] - 0.4).abs() < 1e-5, "{output:?}");
        assert!(output[9..].iter().all(|sample| sample.abs() < 1e-5));
        assert_eq!(
            h.mixer.latency_compensation(),
            LatencyCompensationStatus {
                state: LatencyCompensationState::Active,
                budget_frames: 8,
                required_frames: 4,
            }
        );
    }
}

#[test]
fn compensation_keeps_short_voice_alive_until_its_delay_drains() {
    let mut h = Harness::new();
    h.mixer.set_latency_compensation(8).unwrap();
    let voice = h.play(&[0.25], 0, false);
    let monitor = h.audio.voice_monitor(voice).unwrap();
    assert_eq!(h.render::<8>(), [0.0; 8]);
    assert_eq!(monitor.read().state, PlaybackState::Playing);
    assert_eq!(h.render::<3>(), [0.25, 0.0, 0.0]);
    assert_eq!(
        monitor.read(),
        VoiceStatus {
            state: PlaybackState::Finished,
            dsp_sample: 9
        }
    );
}

#[test]
fn compensation_tracks_physical_slots_when_retained_voice_indices_exceed_the_budget() {
    let mut h = Harness::new();
    h.mixer.set_latency_compensation(8).unwrap();
    let low = h.play(&[0.25; 4], 0, true);
    let mut high = Vec::new();
    let clip = AudioClip::buffered(std::sync::Arc::from([0.0; 4]), 1_000, 1, 4, 0.004);
    for _ in 0..5 {
        high.push(
            h.audio
                .play(
                    &clip,
                    &PlayOptions {
                        priority: 255,
                        looping: true,
                        ..Default::default()
                    },
                )
                .unwrap(),
        );
    }
    assert_eq!(h.render::<8>(), [0.0; 8]);
    assert_eq!(h.audio.voice_state(low), VoiceState::Virtualized);
    assert_eq!(
        h.mixer.latency_compensation().state,
        LatencyCompensationState::Active
    );
    for voice in high {
        h.audio.stop(voice, Fade::NONE).unwrap();
    }
    assert_eq!(h.render::<8>(), [0.0; 8]);
    assert_eq!(h.render::<1>(), [0.25]);
    assert_eq!(h.audio.voice_state(low), VoiceState::Playing);
}

#[test]
fn compensation_reports_budget_failures_and_recovers_after_effect_bypass() {
    let mut h = Harness::new();
    h.mixer.set_latency_compensation(4).unwrap();
    let voice = h.play(&[0.25; 8], 29, true);
    let effect = h.audio.add_effect(voice, &limiter(2.0)).unwrap();
    h.render::<2>();
    assert_eq!(
        h.mixer.latency_compensation(),
        LatencyCompensationStatus {
            state: LatencyCompensationState::BudgetExceeded,
            budget_frames: 4,
            required_frames: 5,
        }
    );
    h.audio.set_effect_bypass(effect, true).unwrap();
    h.render::<8>();
    assert_eq!(
        h.mixer.latency_compensation().state,
        LatencyCompensationState::Active
    );
    h.mixer.set_latency_compensation(0).unwrap();
    assert_eq!(
        h.mixer.latency_compensation(),
        LatencyCompensationStatus::default()
    );
    assert_eq!(h.render::<8>(), [0.25; 8]);
}

#[test]
fn compensation_freezes_voice_delay_on_pause_and_clears_it_on_seek_or_reuse() {
    let mut h = Harness::new();
    h.mixer.set_latency_compensation(8).unwrap();
    let voice = h.play(&[0.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], 0, true);
    assert_eq!(h.render::<2>(), [0.0; 2]);
    h.audio.pause(voice).unwrap();
    assert_eq!(h.render::<12>(), [0.0; 12]);
    h.audio.resume(voice).unwrap();
    assert_eq!(h.render::<7>(), [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.5]);
    h.audio.seek(voice, 0.004).unwrap();
    assert_eq!(h.render::<8>(), [0.0; 8]);
    h.audio.stop(voice, Fade::NONE).unwrap();
    h.play(&[0.0; 16], 0, false);
    assert_eq!(h.render::<16>(), [0.0; 16]);
}

#[test]
fn compensation_install_render_and_retirement_do_not_allocate() {
    let mut h = Harness::new();
    h.mixer.set_latency_compensation(8).unwrap();
    h.play(&[0.25], 0, false);
    let mut output = [0.0; 16];
    let operations = measure_memory_operations(|| {
        h.drain();
        h.engine.render(&mut output, 16, 1, 1_000);
        h.engine
            .apply_command(AudioCommand::SetLatencyCompensation { compensation: None })
            .unwrap();
    });
    assert_eq!(operations, MemoryOperations::default());
    assert_eq!(output[8], 0.25);
}

#[test]
fn compensation_rejects_unbounded_memory_and_preserves_status_on_queue_failure() {
    let config = AudioConfig::default();
    let (sender, receiver) = crossbeam_channel::bounded(1);
    let audio = AudioState::new(sender, &config);
    let mut mixer = AudioMixer::new(&audio, &config).unwrap();
    assert!(mixer.set_latency_compensation(u32::MAX).is_err());
    assert!(receiver.is_empty());
    mixer.set_latency_compensation(8).unwrap();
    let status = mixer.latency_compensation();
    assert_eq!(status.state, LatencyCompensationState::Pending);
    assert!(matches!(
        mixer.set_latency_compensation(0),
        Err(AudioError::CommandQueueFull)
    ));
    assert_eq!(mixer.latency_compensation(), status);
}

#[test]
fn compensation_disables_for_a_changed_output_format() {
    let mut h = Harness::new();
    h.mixer.set_latency_compensation(8).unwrap();
    h.drain();
    h.engine
        .prepare_render(RenderLimits::new(4, 2), 1_000)
        .unwrap();
    let mut output = [0.0; 8];
    h.engine.render(&mut output, 4, 2, 1_000);
    assert_eq!(
        h.mixer.latency_compensation().state,
        LatencyCompensationState::FormatMismatch
    );
}

#[test]
fn runtime_restart_disables_compensation_and_discards_old_delay_history() {
    let mut h = Harness::new();
    h.mixer.set_latency_compensation(8).unwrap();
    h.play(&[0.25], 0, false);
    assert_eq!(h.render::<4>(), [0.0; 4]);
    let operations = measure_memory_operations(|| h.engine.reset_runtime_generation());
    assert_eq!(operations, MemoryOperations::default());
    assert_eq!(
        h.mixer.latency_compensation(),
        LatencyCompensationStatus::default()
    );
    h.play(&[0.5], 0, false);
    assert_eq!(
        h.render::<12>(),
        [0.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]
    );
}

#[test]
fn compensation_delays_the_send_envelope_together_with_its_samples() {
    let mut h = Harness::new();
    h.mixer.set_latency_compensation(8).unwrap();
    h.mixer.set_bus_volume(BusId(11), 0.0, Fade::NONE).unwrap();
    let voice = h.play(&[0.25; 16], 11, false);
    h.audio
        .set_send(voice, BusId(29), 1.0, SendTap::PostFader)
        .unwrap();
    h.audio
        .set_modulator(
            voice,
            0,
            Some(Modulator::send(
                BusId(29),
                SendTap::PostFader,
                ModulatorSource::Lfo {
                    waveform: LfoWaveform::Saw,
                    frequency_hz: 250.0,
                    phase: 0.0,
                    min: 0.0,
                    max: 1.0,
                },
            )),
        )
        .unwrap();
    let output = h.render::<32>();
    assert_eq!(output[..8], [0.0; 8]);
    for (frame, sample) in output[8..24].iter().enumerate() {
        assert!((sample - 0.25 * (frame % 4) as f32 / 4.0).abs() < 1e-6);
    }
    assert!(output[24..].iter().all(|sample| sample.abs() < 1e-6));
}

#[test]
#[cfg(feature = "dimension-3d")]
fn spatial_compensation_keeps_impulses_aligned_for_speaker_layouts() {
    use acacia_benchmark_support::audio_processor_fixture::{Counters, spatial_factory};
    use std::sync::Arc;
    for layout in [
        SpeakerLayout::mono(),
        SpeakerLayout::surround_7_1_4(),
        SpeakerLayout::new(vec![Speaker::FrontRight, Speaker::FrontLeft]).unwrap(),
        SpeakerLayout::new(vec![Speaker::FrontCenter, Speaker::LowFrequency]).unwrap(),
    ] {
        let channels = layout.channels();
        let mut h = Harness::with_layout(layout);
        h.mixer.set_latency_compensation(8).unwrap();
        let counts = Arc::new(Counters::default());
        let factory = spatial_factory(&counts, |name, descriptor| {
            // SAFETY: the shared fixture owns valid SDK descriptors and callbacks.
            unsafe {
                acacia_audio_dsp::processor::NativeSpatializerFactory::from_descriptor(
                    name,
                    descriptor,
                    &acacia_audio_core::AudioMemory::default(),
                )
            }
        });
        h.audio
            .register_spatializer("delay", move |rate| {
                factory.create(rate, &acacia_audio_core::AudioMemory::default())
            })
            .unwrap();
        let clip = AudioClip::buffered(Arc::from([0.25]), 1_000, 1, 1, 0.001);
        for spatializer in ["delay", "panning"] {
            h.audio
                .play(
                    &clip,
                    &PlayOptions {
                        spatializer: Some(spatializer.into()),
                        placement: Some(Placement::At3D(glam::Vec3::Z)),
                        ..Default::default()
                    },
                )
                .unwrap();
        }
        let mut output = vec![0.0; 16 * channels];
        let operations = measure_memory_operations(|| {
            h.drain();
            h.engine.render(&mut output, 16, channels, 1_000);
        });
        assert_eq!((operations.allocations, operations.deallocations), (0, 0));
        assert!(
            output[..8 * channels]
                .iter()
                .all(|value| value.abs() < 1e-6),
            "{output:?}"
        );
        assert!(
            output[8 * channels..9 * channels]
                .iter()
                .any(|value| *value > 0.1),
            "{output:?}"
        );
        assert!(
            output[9 * channels..]
                .iter()
                .all(|value| value.abs() < 1e-6),
            "{output:?}"
        );
        assert_eq!(
            h.mixer.latency_compensation().state,
            LatencyCompensationState::Active
        );
    }
}

#[test]
#[cfg(feature = "dimension-3d")]
fn compensation_aligns_native_spatializer_and_source_effect_delays() {
    use acacia_benchmark_support::audio_processor_fixture::{Counters, spatial_factory};
    use std::sync::Arc;
    let mut h = Harness::with_layout(SpeakerLayout::stereo());
    h.mixer.resources.limits = RenderLimits::new(4, 2);
    h.engine
        .prepare_render(RenderLimits::new(4, 2), 1_000)
        .unwrap();
    h.mixer.set_latency_compensation(8).unwrap();
    let counts = Arc::new(Counters::default());
    let factory = spatial_factory(&counts, |name, descriptor| {
        // SAFETY: the shared fixture owns valid SDK descriptors and callbacks.
        unsafe {
            acacia_audio_dsp::processor::NativeSpatializerFactory::from_descriptor(
                name,
                descriptor,
                &acacia_audio_core::AudioMemory::default(),
            )
        }
    });
    h.audio
        .register_spatializer("native delay", move |rate| {
            factory.create(rate, &acacia_audio_core::AudioMemory::default())
        })
        .unwrap();
    let clip = AudioClip::buffered(Arc::from([0.25]), 1_000, 1, 1, 0.001);
    for name in ["native delay", "panning"] {
        let voice = h
            .audio
            .play(
                &clip,
                &PlayOptions {
                    bus: BusId(11),
                    spatializer: Some(name.into()),
                    placement: Some(Placement::At3D(glam::Vec3::Z)),
                    ..Default::default()
                },
            )
            .unwrap();
        if name == "native delay" {
            h.audio.add_effect(voice, &limiter(2.0)).unwrap();
        }
    }
    let mut output = [0.0; 32];
    let operations = measure_memory_operations(|| {
        h.drain();
        h.engine.render(&mut output, 16, 2, 1_000);
    });
    assert_eq!(operations, MemoryOperations::default());
    assert!(output[..16].iter().all(|sample| sample.abs() < 1e-6));
    assert!(output[16] > 0.3 && output[17] > 0.3, "{output:?}");
    assert!(
        output[18..].iter().all(|sample| sample.abs() < 1e-6),
        "{output:?}"
    );
    assert_eq!(h.mixer.latency_compensation().required_frames, 5);
    h.engine.advance_clock(16);
    let mut silence = [0.0; 64];
    let operations = measure_memory_operations(|| {
        h.engine.render(&mut silence, 32, 2, 1_000);
    });
    assert_eq!(operations, MemoryOperations::default());
    assert_eq!(
        counts.destroyed.load(std::sync::atomic::Ordering::Relaxed),
        0
    );
    h.engine.drain_reclaims();
    assert_eq!(
        counts.destroyed.load(std::sync::atomic::Ordering::Relaxed),
        acacia_audio_spatial::spatial::listeners::MAX_LISTENERS
    );
}

#[test]
fn compensation_delays_clock_send_automation_with_its_audio() {
    for voice_send in [false, true] {
        for tap in [SendTap::PreFader, SendTap::PostFader] {
            let mut h = Harness::new();
            h.mixer.set_latency_compensation(8).unwrap();
            let voice = h.play(&[0.25; 32], 11, false);
            // The dry bus receives audio after five padding frames; its wet
            // route has three frames remaining. Voice sends run before padding.
            // Each curve uses the absolute clock at its own processing stage.
            let origin = if voice_send { 0 } else { 5 };
            let points = [
                AutomationPoint {
                    dsp_sample: origin,
                    value: 0.0,
                    shape: FadeShape::Linear,
                },
                AutomationPoint {
                    dsp_sample: origin + 16,
                    value: 1.0,
                    shape: FadeShape::Linear,
                },
            ];
            if voice_send {
                h.audio.set_send(voice, BusId(29), 1.0, tap).unwrap();
                h.audio
                    .schedule_automation(
                        ClockAutomationTarget::VoiceSend {
                            voice,
                            bus: BusId(29),
                            tap,
                        },
                        &points,
                    )
                    .unwrap();
            } else {
                h.mixer.set_send(BusId(11), BusId(29), 1.0, tap).unwrap();
                h.mixer
                    .schedule_automation(
                        ClockAutomationTarget::BusSend {
                            source: BusId(11),
                            destination: BusId(29),
                            tap,
                        },
                        &points,
                    )
                    .unwrap();
            }
            let output = h.render::<48>();
            assert_eq!(output[..8], [0.0; 8]);
            for (frame, sample) in output[8..40].iter().enumerate() {
                let expected = 0.25 + 0.25 * (frame as f32 / 16.0).min(1.0);
                assert!(
                    (sample - expected).abs() < 1e-6,
                    "voice={voice_send} tap={tap:?} frame={frame}: {sample} != {expected}"
                );
            }
            assert!(output[40..].iter().all(|sample| sample.abs() < 1e-6));
        }
    }
}
