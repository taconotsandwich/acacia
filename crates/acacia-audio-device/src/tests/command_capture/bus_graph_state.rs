use super::*;
use acacia_audio_capture::RecordedBusGraph;
use acacia_audio_capture::analyzers::replay::AnalyzerReplayRegistry;
use acacia_audio_capture::bus_graph::recorded::BorrowedBusGraph;
use acacia_audio_capture_api::FadeState;
use acacia_audio_clock::AudioAutomationPoint;
use acacia_audio_clock::AudioSendTap;
use acacia_audio_clock::AutomationCurve;
use acacia_audio_core::RenderLimits;
use acacia_audio_effects::CurveShape;
use acacia_audio_effects::effects::AudioEffectConfig;
use acacia_audio_effects::effects::AudioEffectKind;
use acacia_audio_mixer::config::{AudioBusConfig, AudioMixerSettings, BusSend, SidechainDuck};
use acacia_audio_mixer::mixer::topology::GraphRoutingInternal;
use acacia_audio_mixer::mixer::{
    graph::BusGraph,
    snapshot_ramp::{SnapshotLayer, SnapshotMix, SnapshotRamp},
};
use acacia_audio_mixer::state::options::AudioPlayOptions;
use acacia_audio_voice::voice::modulation::AudioLfoWaveform;
use acacia_audio_voice::voice::modulation::AudioModulationCombination;
use acacia_audio_voice::voice::modulation::AudioModulationTarget;
use acacia_audio_voice::voice::modulation::AudioModulator;
use acacia_audio_voice::voice::modulation::ModulatorState;

fn graph() -> Box<BusGraph> {
    let config = AudioMixerSettings {
        buffer_size: 64,
        vcas: vec![acacia_audio_mixer::config::AudioVcaConfig {
            name: "Music".into(),
            volume_db: -3.0,
        }],
        buses: vec![
            AudioBusConfig {
                name: "Dry".into(),
                id: Some(41),
                vca: Some("Music".into()),
                effects: vec![AudioEffectConfig::Gain { gain_db: -2.0 }],
                ..Default::default()
            },
            AudioBusConfig {
                name: "Room".into(),
                id: Some(9),
                effects: vec![AudioEffectConfig::Delay {
                    time_ms: 1.0,
                    feedback: 0.71,
                    mix: 0.43,
                }],
                ..Default::default()
            },
            AudioBusConfig {
                name: "Key".into(),
                id: Some(23),
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    let mut graph = BusGraph::from_config(
        &config,
        &RenderLimits::new(64, 2),
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    assert!(graph.layout.set_send(
        AudioBusId::from_raw(41),
        AudioBusId::MASTER,
        0.25,
        AudioSendTap::PreFader
    ));
    assert!(graph.layout.set_send(
        AudioBusId::from_raw(41),
        AudioBusId::from_raw(9),
        0.47,
        AudioSendTap::PostFader
    ));
    assert!(graph.layout.set_send(
        AudioBusId::from_raw(41),
        AudioBusId::MASTER,
        0.0,
        AudioSendTap::PreFader
    ));
    assert!(graph.layout.set_sidechain(
        AudioBusId::from_raw(41),
        Some(SidechainDuck {
            key_bus: AudioBusId::from_raw(23),
            threshold_db: -24.0,
            ratio: 3.5,
            attack_ms: 0.71,
            release_ms: 37.0
        })
    ));
    graph.send_automation[1] = curve(0.15, 0.83);
    graph.buses[1].gain_automation = curve(0.9, 0.37);
    graph.buses[1].fade = FadeState::new_transition(0.1, 0.91, 531, CurveShape::EaseIn);
    graph.vcas[0].fade = FadeState::new_transition(0.3, 0.73, 791, CurveShape::SCurve);
    graph.buses[1].snapshot = SnapshotMix::new(
        std::iter::once_with(|| {
            SnapshotLayer::new(
                -6.3,
                [Ok(SnapshotRamp {
                    from_weight: 0.1,
                    to_weight: 0.83,
                    start_at: 17.into(),
                    duration_samples: 719,
                    shape: CurveShape::EaseOut,
                })]
                .into_iter(),
                &acacia_audio_core::AudioMemory::default(),
            )
        }),
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    graph.buses[1].modulators[0] = Some(ModulatorState::new(AudioModulator::Random {
        min: 0.53,
        max: 0.91,
        rate_hz: 771.3,
        seed: 713,
        target: AudioModulationTarget::Volume,
        combination: AudioModulationCombination::Multiply,
    }));
    graph.buses[1].modulators[1] = Some(ModulatorState::new(AudioModulator::Lfo {
        waveform: AudioLfoWaveform::Sine,
        frequency_hz: 711.13,
        phase: 0.73,
        min: 0.3,
        max: 0.8,
        target: AudioModulationTarget::Volume,
        combination: AudioModulationCombination::Multiply,
    }));
    graph.buses[1].modulators[2] = Some(ModulatorState::new(AudioModulator::Sidechain {
        key_bus: AudioBusId::MASTER,
        attack_seconds: 0.001,
        release_seconds: 0.03,
        floor_db: -40.0,
        ceiling_db: 0.0,
        min: 0.0,
        max: 1.0,
        inverted: false,
        target: AudioModulationTarget::EffectParameter {
            slot: 0,
            parameter: acacia_audio_effects::engine::effect_parameter(AudioEffectKind::Gain, 0),
            amount: -3.0,
        },
        combination: AudioModulationCombination::Add,
    }));
    let bus = &mut graph.buses[1];
    bus.effects.sync_modulation(&bus.modulators);
    graph
}

fn curve(from: f32, to: f32) -> AutomationCurve {
    AutomationCurve::new(
        &[
            AudioAutomationPoint {
                dsp_sample: 0,
                value: from,
                shape: CurveShape::SCurve,
            },
            AudioAutomationPoint {
                dsp_sample: 817,
                value: to,
                shape: CurveShape::Linear,
            },
        ],
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap()
}

fn process(graph: &mut BusGraph, frames: usize, start: u64) {
    for bus in &mut graph.buses {
        bus.clear_buffer();
    }
    for frame in 0..frames {
        let phase = (start + frame as u64) as f32 * 0.073;
        graph.buses[1].mix_buffer[frame * 2] = phase.sin() * 0.31;
        graph.buses[1].mix_buffer[frame * 2 + 1] = phase.cos() * 0.17;
        let key = if (start + frame as u64) % 197 < 73 { 0.51 } else { 0.001 };
        graph.buses[3].mix_buffer[frame * 2..frame * 2 + 2].fill(key);
    }
    graph.process(frames, 2, 48000, start, None);
}

fn record(graph: &BusGraph) -> RecordedBusGraph {
    let mut bytes = Vec::with_capacity(16 * 1024 * 1024);
    let memory = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        let borrowed = BorrowedBusGraph::capture(graph).unwrap();
        serde_json::to_writer(&mut bytes, &borrowed).unwrap();
    });
    assert_eq!((memory.allocations, memory.deallocations), (0, 0));
    serde_json::from_slice(&bytes).unwrap()
}

fn restore(recorded: RecordedBusGraph) -> Box<BusGraph> {
    recorded
        .prepare(
            &mut AnalyzerReplayRegistry::new(&[], vec![], None, &acacia_audio_core::AudioMemory::default()).unwrap(),
            &mut acacia_audio_clock::clock::deadline::ReplaySchedule::new(
                std::sync::Arc::new(acacia_audio_clock::DspClock::new(48000)),
                &acacia_audio_core::AudioMemory::default(),
            ),
        )
        .unwrap()
}

#[test]
fn command_capture_bus_checkpoint_keeps_running_fades_dsp_modulation_and_routing_without_allocating() {
    for history in [0, 1, 37, 129, 2000] {
        let mut original = graph();
        let mut position = 0;
        while position < history {
            let frames = (history - position).min(64);
            process(&mut original, frames, position as u64);
            position += frames;
        }
        let recorded = record(&original);
        assert!(recorded.sends[0].is_none());
        assert_eq!(recorded.sends[1].unwrap().target, 2);
        if history > 0 {
            assert!(recorded.buses[1].duck_gain < 1.0);
        }
        let mut restored = restore(recorded);
        assert_eq!(original.layout, restored.layout);
        for frames in [1, 13, 64].into_iter().cycle().take(60) {
            process(&mut original, frames, position as u64);
            process(&mut restored, frames, position as u64);
            for (index, (expected, actual)) in original.buses.iter().zip(&restored.buses).enumerate() {
                assert_eq!(
                    &*expected.mix_buffer, &*actual.mix_buffer,
                    "history {history}, bus {index}, position {position}"
                );
                assert_eq!(expected.duck_gain, actual.duck_gain);
            }
            position += frames;
        }
        original.reset();
        restored.reset();
        process(&mut original, 64, 0);
        process(&mut restored, 64, 0);
        assert_eq!(original.layout, restored.layout);
        assert_eq!(&*original.buses[0].mix_buffer, &*restored.buses[0].mix_buffer);
    }
}

#[test]
fn command_capture_bus_checkpoint_rejects_malformed_histories_and_routing() {
    let mut graph = graph();
    process(&mut graph, 37, 0);
    let recorded = record(&graph);
    for fault in 0..13 {
        let mut broken = recorded.clone();
        match fault {
            0 => broken.sends[1].as_mut().unwrap().source = u16::MAX,
            1 => broken.sends[0] = broken.sends[1],
            2 => {
                broken.sends[0] = Some(BusSend {
                    source: 2,
                    target: 1,
                    level: 0.1,
                    tap: AudioSendTap::PreFader,
                })
            }
            3 => broken.sidechains[1].as_mut().unwrap().key_bus = AudioBusId::from_raw(999),
            4 => broken.sidechains[1].as_mut().unwrap().ratio = 0.1,
            5 => {
                broken.sidechains.pop();
            }
            6 => broken.buses[1].sidechain_levels.range = 0..129,
            7 => broken.buses[1].sidechain_levels.delay_frames = 0,
            8 => broken.buses[1].sidechain_levels.levels[0] = f32::NAN,
            9 => broken.buses[1].duck_gain = -0.1,
            10 => broken.buses[1].fade.elapsed = broken.buses[1].fade.duration,
            11 => broken.buses[1].modulators[0].as_mut().unwrap().phase_bits = f64::NAN.to_bits(),
            12 => broken.buses[1].snapshot.layers[0].ramps[0].to_weight = 1.1,
            _ => unreachable!(),
        }
        assert!(broken.validate().is_err(), "fault {fault}");
    }
    let original_layout = graph.layout.copy(&acacia_audio_core::AudioMemory::default()).unwrap();
    let mut sends = recorded.sends.clone();
    sends[0] = sends[1];
    assert!(graph.layout.restore_recorded(&sends, &recorded.sidechains).is_err());
    assert_eq!(graph.layout, original_layout);
}

#[test]
fn command_capture_replays_graph_with_preexisting_history_and_later_runtime_edits() {
    let mut graph = graph();
    let config = graph.recording_config().clone();
    for start in [0, 64, 128] {
        process(&mut graph, 64, start);
    }
    let mut run = Run::configured(config);
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    run.audio.try_send(AudioCommand::SetBusGraph { graph }).unwrap();
    run.audio
        .play(
            &clip(),
            &AudioPlayOptions {
                bus: AudioBusId::from_raw(41),
                looping: true,
                ..Default::default()
            },
        )
        .unwrap();
    run.render(37);
    run.audio
        .try_send(AudioCommand::SetBusSolo {
            bus_id: AudioBusId::from_raw(9),
            soloed: true,
        })
        .unwrap();
    run.render(121);
    run.audio
        .try_send(AudioCommand::SetVcaVolume {
            vca: 0,
            volume: 0.21,
            fade: AudioFade::s_curve(0.003),
        })
        .unwrap();
    run.render(197);
    capture.stop();
    let log = capture.snapshot();
    assert_eq!(log.status.unavailable, 0);
    assert_eq!(log.status.missed_commands, 0);
    assert!(run.samples.iter().any(|sample| sample.abs() > 0.001));
    assert_eq!(replay(log.clone(), &[1, 13, 97]), run.samples);
    assert_eq!(replay(log, &[4096]), run.samples);
}
