use crate::command_capture::AudioCommandReplay;
use crate::command_capture::RecordedAudioCommand;
use acacia_audio_capture::RecordedPreparedCommand;
use acacia_audio_capture_api::AudioCommandCaptureOptions;
use acacia_audio_clock::AudioAutomationPoint;
use acacia_audio_clock::AudioAutomationTarget;
use acacia_audio_clock::AudioEffect;
use acacia_audio_clock::AudioEffectInternal as _;
use acacia_audio_clock::AudioEffectTargetKind;
use acacia_audio_clock::AutomationCurve;
use acacia_audio_core::RenderLimits;
use acacia_audio_effects::CurveShape;
use acacia_audio_effects::effects::AudioEffectConfig;
use acacia_audio_effects::effects::AudioEffectKind;

use super::*;
use acacia_audio_mixer::effects::chain::EffectChainInternal;
use acacia_audio_mixer::effects::chain::ProcessBlock;
use acacia_audio_mixer::effects::chain::preparation::PreparedEffectInternal;
use acacia_audio_mixer::{effects::chain::EffectChain, effects::chain::PreparedEffect};

fn processed(config: &AudioEffectConfig) -> PreparedEffect {
    let mut effect = PreparedEffect::from_config(
        config,
        RenderLimits::new(64, 2),
        48000,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let (min, max, _) =
        acacia_audio_effects::engine::float_bounds(&acacia_audio_effects::engine::effect_params(config.kind())[0])
            .unwrap();
    effect.replace_automation(
        0,
        &mut AutomationCurve::new(
            &[
                AudioAutomationPoint {
                    dsp_sample: 0,
                    value: min * 0.8 + max * 0.2,
                    shape: CurveShape::Linear,
                },
                AudioAutomationPoint {
                    dsp_sample: 300,
                    value: min * 0.6 + max * 0.4,
                    shape: CurveShape::Linear,
                },
            ],
            &acacia_audio_core::AudioMemory::default(),
        )
        .unwrap(),
    );
    effect.process(
        &mut streams::pcm(145, 2),
        ProcessBlock {
            frames: 145,
            channels: 2,
            sample_rate: 48000,
            dsp_sample: 19,
        },
        None,
        None,
    );
    assert!(effect.processed);
    effect
}

#[test]
fn command_capture_replays_processed_effects_on_buses_and_voices_with_live_controls() {
    for kind in AudioEffectKind::ALL
        .iter()
        .copied()
        .take(14)
        .chain([
            AudioEffectKind::Eq,
            AudioEffectKind::Chorus,
            AudioEffectKind::Flanger,
            AudioEffectKind::Phaser,
            AudioEffectKind::Tremolo,
            AudioEffectKind::Distortion,
            AudioEffectKind::Bitcrusher,
            AudioEffectKind::PitchShift,
            AudioEffectKind::Normalize,
            AudioEffectKind::MultibandDynamics,
            AudioEffectKind::Harmonizer,
        ])
        .chain(std::iter::once(AudioEffectKind::ConvolutionReverb).filter(|_| cfg!(feature = "convolution")))
    {
        let config = AudioEffectConfig::for_kind(kind).unwrap();
        let mut run = Run::new();
        let capture = run.audio.capture_commands(Default::default()).unwrap();
        let mut effects = EffectChain::default();
        effects.install(3, Some(processed(&config)));
        run.audio
            .try_send(AudioCommand::PlayOscillator {
                voice_id: AudioVoiceId::from_raw(19),
                oscillator: Default::default(),
                start: VoiceStart {
                    effects,
                    ..Default::default()
                },
            })
            .unwrap();
        run.audio
            .try_send(AudioCommand::SetBusEffect {
                bus: AudioBusId::MASTER,
                slot: 1,
                effect: Some(processed(&config)),
                bypass: false,
            })
            .unwrap();
        run.render(371);
        for target in [
            AudioEffectTargetKind::Voice(AudioVoiceId::from_raw(19)),
            AudioEffectTargetKind::Bus(AudioBusId::MASTER),
        ] {
            let slot = if matches!(target, AudioEffectTargetKind::Voice(_)) {
                3
            } else {
                1
            };
            run.audio
                .try_send(AudioCommand::SetAutomation {
                    target: AudioAutomationTarget::EffectParameter {
                        effect: AudioEffect::from_parts(target, slot, 1),
                        parameter: acacia_audio_effects::effects::params::AudioGainParam::GainDb.into(),
                    },
                    curve: Default::default(),
                    prepared: None,
                })
                .unwrap();
        }
        run.render(177);
        capture.stop();
        let log = capture.snapshot();
        assert_eq!(log.status.unavailable, 0, "{kind:?}");
        assert_eq!(log.status.missed_commands, 0, "{kind:?}");
        let RecordedAudioCommand::Playback { playback } = &log.commands[0].command else {
            panic!()
        };
        assert!(playback.start.effects.slots[3].as_ref().unwrap().snapshot.is_some());
        assert_eq!(replay(log, &[1, 37, 211]), run.samples, "{kind:?}");
    }
}

#[test]
fn command_capture_keeps_a_delay_tail_when_a_processed_effect_is_installed() {
    let config = AudioEffectConfig::Delay {
        time_ms: 1.0,
        feedback: 0.7,
        mix: 1.0,
    };
    let mut effect = PreparedEffect::from_config(
        &config,
        RenderLimits::new(64, 2),
        48000,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let mut impulse = [0.0; 34];
    impulse[0] = 1.0;
    impulse[1] = -0.5;
    effect.process(
        &mut impulse,
        ProcessBlock {
            frames: 17,
            channels: 2,
            sample_rate: 48000,
            dsp_sample: 0,
        },
        None,
        None,
    );
    let mut run = Run::new();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    run.audio
        .try_send(AudioCommand::SetBusEffect {
            bus: AudioBusId::MASTER,
            slot: 0,
            effect: Some(effect),
            bypass: false,
        })
        .unwrap();
    run.render(257);
    capture.stop();
    let log = capture.snapshot();
    assert!(run.samples.iter().any(|sample| sample.abs() > 0.1));
    assert_eq!(replay(log.clone(), &[13, 51]), run.samples);
    let mut missing = log.clone();
    let RecordedAudioCommand::Prepared { command } = &mut missing.commands[0].command else {
        panic!()
    };
    let RecordedPreparedCommand::SetEffect {
        effect: Some(effect), ..
    } = command.as_mut()
    else {
        panic!()
    };
    effect.snapshot = None;
    assert_ne!(replay(missing, &[13, 51]), run.samples);
    for fault in 0..5 {
        let mut malformed = log.clone();
        let RecordedAudioCommand::Prepared { command } = &mut malformed.commands[0].command else {
            panic!()
        };
        let RecordedPreparedCommand::SetEffect {
            effect: Some(effect), ..
        } = command.as_mut()
        else {
            panic!()
        };
        match fault {
            0 => {
                effect.snapshot.as_mut().unwrap().pop();
            }
            1 => effect.snapshot.as_mut().unwrap().push(0),
            2 => effect.snapshot.as_mut().unwrap()[0] = AudioEffectKind::Pan as u8,
            3 => effect.preparation.channels = 1,
            4 => effect.parameters[0] = 2.0,
            _ => unreachable!(),
        }
        let mut replay = AudioCommandReplay::new(malformed, &acacia_audio_core::AudioMemory::default()).unwrap();
        let mut output = [99.0; 64];
        assert!(replay.render(&mut output).is_err(), "fault {fault}");
        assert!(output.iter().all(|sample| *sample == 0.0));
        assert!(replay.render(&mut output).is_err());
        assert!(!replay.is_finished());
    }
}

#[test]
fn command_capture_limits_processor_snapshots_without_losing_the_live_command() {
    let mut run = Run::new();
    let capture = run
        .audio
        .capture_commands(AudioCommandCaptureOptions {
            max_payload_bytes: 1024,
            ..Default::default()
        })
        .unwrap();
    let effect = processed(&AudioEffectConfig::for_kind(AudioEffectKind::Delay).unwrap());
    run.audio
        .try_send(AudioCommand::SetBusEffect {
            bus: AudioBusId::MASTER,
            slot: 0,
            effect: Some(effect),
            bypass: false,
        })
        .unwrap();
    run.render(31);
    capture.stop();
    let log = capture.snapshot();
    assert_eq!(log.status.missed_commands, 1);
    assert_eq!(log.status.payload_bytes, 0);
    assert_eq!(
        run.mixer.graph.buses[0].effects.slots[0]
            .as_ref()
            .unwrap()
            .effect()
            .kind(),
        AudioEffectKind::Delay
    );
    assert!(AudioCommandReplay::new(log, &acacia_audio_core::AudioMemory::default()).is_err());
}

#[test]
fn command_capture_rejects_processed_effects_without_a_reconstruction_recipe() {
    let mut run = Run::new();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let mut effect = processed(&AudioEffectConfig::for_kind(AudioEffectKind::PitchShift).unwrap());
    effect.preparation = None;
    run.audio
        .try_send(AudioCommand::SetBusEffect {
            bus: AudioBusId::MASTER,
            slot: 0,
            effect: Some(effect),
            bypass: false,
        })
        .unwrap();
    run.render(31);
    capture.stop();
    let log = capture.snapshot();
    assert_eq!(log.status.unavailable, 1);
    assert!(AudioCommandReplay::new(log, &acacia_audio_core::AudioMemory::default()).is_err());
}

#[test]
fn command_capture_keeps_pitch_shift_history_after_priming_and_transposition_changes() {
    let config = AudioEffectConfig::PitchShift {
        semitones: 7.13,
        mix: 0.7,
    };
    let mut effect = PreparedEffect::from_config(
        &config,
        RenderLimits::new(64, 2),
        48000,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    for (frames, semitones) in [(2179, 7.13f32), (173, -19.1), (137, 0.0)] {
        effect.set_param(acacia_audio_effects::effects::PitchShift::SEMITONES, semitones.into());
        effect.process(
            &mut streams::pcm(frames, 2),
            ProcessBlock {
                frames,
                channels: 2,
                sample_rate: 48000,
                dsp_sample: 0,
            },
            None,
            None,
        );
    }
    let mut run = Run::new();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    run.audio
        .try_send(AudioCommand::SetBusEffect {
            bus: AudioBusId::MASTER,
            slot: 0,
            effect: Some(effect),
            bypass: false,
        })
        .unwrap();
    for frames in [17, 257, 1999, 31] {
        run.render(frames);
    }
    capture.stop();
    let log = capture.snapshot();
    assert_eq!(log.status.unavailable, 0);
    assert_eq!(log.status.missed_commands, 0);
    assert!(run.samples.iter().any(|sample| sample.abs() > 0.001));
    assert_eq!(replay(log.clone(), &[3, 99, 409]), run.samples);
    let mut missing = log;
    let RecordedAudioCommand::Prepared { command } = &mut missing.commands[0].command else {
        panic!()
    };
    let RecordedPreparedCommand::SetEffect {
        effect: Some(effect), ..
    } = command.as_mut()
    else {
        panic!()
    };
    effect.snapshot = None;
    assert_ne!(replay(missing, &[3, 99, 409]), run.samples);
}

#[cfg(feature = "convolution")]
#[test]
fn command_capture_keeps_loaded_convolution_history_and_partial_partitions() {
    let config = AudioEffectConfig::ConvolutionReverb {
        ir: String::new(),
        mix: 1.0,
        gain_db: -6.0,
    };
    let impulse = streams::pcm(321, 1);
    let (processor, error) = config
        .build_with_ir(
            64,
            2,
            48000,
            Some((&impulse, 1)),
            &acacia_audio_core::AudioMemory::default(),
        )
        .unwrap();
    assert!(error.is_none());
    let mut effect = PreparedEffect::configured(
        processor,
        &config,
        RenderLimits::new(64, 2),
        48000,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap()
    .with_impulse(&impulse, 1)
    .unwrap();
    effect.process(
        &mut streams::pcm(87, 2),
        ProcessBlock {
            frames: 87,
            channels: 2,
            sample_rate: 48000,
            dsp_sample: 0,
        },
        None,
        None,
    );
    let mut run = Run::new();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    run.audio
        .try_send(AudioCommand::SetBusEffect {
            bus: AudioBusId::MASTER,
            slot: 0,
            effect: Some(effect),
            bypass: false,
        })
        .unwrap();
    run.render(17);
    run.render(257);
    run.render(31);
    capture.stop();
    let log = capture.snapshot();
    assert_eq!(log.status.unavailable, 0);
    assert_eq!(log.status.missed_commands, 0);
    assert!(run.samples.iter().any(|sample| sample.abs() > 0.001));
    assert_eq!(replay(log.clone(), &[3, 99]), run.samples);
    let mut missing = log;
    let RecordedAudioCommand::Prepared { command } = &mut missing.commands[0].command else {
        panic!()
    };
    let RecordedPreparedCommand::SetEffect {
        effect: Some(effect), ..
    } = command.as_mut()
    else {
        panic!()
    };
    effect.snapshot = None;
    assert_ne!(replay(missing, &[3, 99]), run.samples);
}
