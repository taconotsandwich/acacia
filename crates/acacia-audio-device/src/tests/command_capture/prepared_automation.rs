use super::*;
use crate::command_capture::AudioCommandReplay;
use crate::command_capture::RecordedAudioCommand;
use acacia_audio_capture::RecordedMixerCommand;
use acacia_audio_capture_api::FadeState;
use acacia_audio_clock::AudioAutomationPoint;
use acacia_audio_clock::AudioAutomationTarget;
use acacia_audio_clock::AudioEffect;
use acacia_audio_clock::AudioEffectInternal as _;
use acacia_audio_clock::AudioEffectTargetKind;
use acacia_audio_clock::AudioSendTap;
use acacia_audio_clock::AutomationCurve;
use acacia_audio_core::RenderLimits;
use acacia_audio_effects::CurveShape;
use acacia_audio_effects::effects::AudioEffectConfig;
use acacia_audio_mixer::config::AudioBusConfig;
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_audio_mixer::effects::chain::EffectChain;
use acacia_audio_mixer::event::AudioTransitionLatePolicy;
use acacia_audio_mixer::mixer::graph::BusGraph;
use acacia_audio_mixer::mixer::topology::GraphRoutingInternal;
use acacia_audio_mixer::state::options::AudioPlayOptions;
use acacia_audio_voice::voice::routing::VoiceSend;
use acacia_audio_voice::voice::time_stretch::AudioTimeStretchOptions;
use acacia_audio_voice::voice::time_stretch::AudioTimeStretchQuality;
use acacia_audio_voice::voice::time_stretch::processor::PreparedTimeStretchInternal;

fn curve(first: f32, last: f32) -> AutomationCurve {
    AutomationCurve::new(
        &[
            AudioAutomationPoint {
                dsp_sample: 17,
                value: first,
                shape: CurveShape::SCurve,
            },
            AudioAutomationPoint {
                dsp_sample: 417,
                value: last,
                shape: CurveShape::Linear,
            },
        ],
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap()
}

fn clear(run: &Run, target: AudioAutomationTarget) {
    run.audio
        .try_send(AudioCommand::SetAutomation {
            target,
            curve: Default::default(),
            prepared: None,
        })
        .unwrap();
}

fn effect_target(target: AudioEffectTargetKind) -> AudioAutomationTarget {
    AudioAutomationTarget::EffectParameter {
        effect: AudioEffect::from_parts(target, 0, 1),
        parameter: acacia_audio_effects::effects::params::AudioGainParam::GainDb.into(),
    }
}

fn effects() -> EffectChain {
    let mut effects = EffectChain::from_config(
        &[AudioEffectConfig::Gain { gain_db: -3.0 }],
        RenderLimits::new(64, 2),
        48000,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let effect = effects.slots[0].as_mut().unwrap();
    effect.replace_automation(0, &mut curve(-39.0, -9.0));
    assert!(effect.set_param(0, (-15.0).into()));
    assert_eq!(
        acacia_audio_effects::engine::float_value(&effect.effect().param(0).unwrap()),
        Some(-3.0)
    );
    effects
}

#[test]
fn command_capture_replays_embedded_effect_curves_and_the_base_revealed_by_cancellation() {
    let mut run = Run::new();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let voice_id = AudioVoiceId::from_raw(72);
    run.audio
        .try_send(AudioCommand::PlayOscillator {
            voice_id,
            oscillator: Default::default(),
            start: VoiceStart {
                effects: effects(),
                ..Default::default()
            },
        })
        .unwrap();
    run.render(129);
    clear(&run, effect_target(AudioEffectTargetKind::Voice(voice_id)));
    run.render(127);
    run.audio
        .try_send(AudioCommand::SetVoicePreset {
            voice_id,
            effects: effects(),
            sends: Default::default(),
            modulators: Default::default(),
            time_stretch: None,
        })
        .unwrap();
    run.audio
        .try_send(AudioCommand::SetBusEffect {
            bus: AudioBusId::MASTER,
            slot: 0,
            effect: effects().slots[0].take(),
            bypass: true,
        })
        .unwrap();
    run.render(13);
    run.audio
        .try_send(AudioCommand::SetBusEffectBypass {
            bus: AudioBusId::MASTER,
            slot: 0,
            bypass: false,
        })
        .unwrap();
    run.render(59);
    clear(&run, effect_target(AudioEffectTargetKind::Voice(voice_id)));
    clear(&run, effect_target(AudioEffectTargetKind::Bus(AudioBusId::MASTER)));
    run.render(97);
    assert_eq!(
        acacia_audio_effects::engine::float_value(
            &run.mixer.graph.buses[0].effects.slots[0]
                .as_ref()
                .unwrap()
                .effect()
                .param(0)
                .unwrap()
        ),
        Some(-15.0)
    );
    let log = streams::finish(run, capture);
    for fault in 0..5 {
        let mut malformed = log.clone();
        let RecordedAudioCommand::Playback { playback } = &mut malformed.commands[0].command else {
            panic!()
        };
        let effect = playback.start.effects.slots[0].as_mut().unwrap();
        match fault {
            0 => effect.controls.clear(),
            1 => effect.controls[0].base = f32::NAN,
            2 => effect.controls[0].automation[1].dsp_sample = 0,
            3 => effect.controls[0].automation[0].value = f32::INFINITY,
            4 => {
                effect.controls[0].automation = vec![
                    AudioAutomationPoint {
                        dsp_sample: 0,
                        value: 0.0,
                        shape: CurveShape::Linear,
                    };
                    AutomationCurve::MAX_POINTS + 1
                ]
            }
            _ => unreachable!(),
        }
        assert!(
            AudioCommandReplay::new(malformed, &acacia_audio_core::AudioMemory::default()).is_err(),
            "fault {fault}"
        );
    }
}

fn config() -> AudioMixerSettings {
    AudioMixerSettings {
        buffer_size: 64,
        physical_voices: 4,
        virtual_voices: 4,
        buses: vec![AudioBusConfig {
            name: "Return".into(),
            id: Some(9),
            ..Default::default()
        }],
        ..Default::default()
    }
}

#[test]
fn command_capture_replays_embedded_bus_gain_and_send_curves_after_graph_replacement() {
    let mut config = config();
    config.buses.push(AudioBusConfig {
        name: "Dry".into(),
        id: Some(41),
        ..Default::default()
    });
    config.sends.push(acacia_audio_mixer::config::AudioSendConfig {
        source: "Dry".into(),
        target: "Return".into(),
        level: 0.7,
        tap: AudioSendTap::PreFader,
    });
    let mut run = Run::configured(config.clone());
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let mut graph = BusGraph::from_config(
        &config,
        &RenderLimits::new(64, 2),
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    graph.find_bus_mut(AudioBusId::from_raw(41)).unwrap().gain_automation = curve(0.03, 0.8);
    let slot = graph
        .layout
        .send_index(
            AudioBusId::from_raw(41),
            AudioBusId::from_raw(9),
            AudioSendTap::PreFader,
        )
        .unwrap();
    graph.send_automation[slot] = curve(0.1, 1.5);
    graph.buses[0].effects = effects();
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
    run.render(93);
    run.audio
        .try_send(AudioCommand::SetBusPause {
            bus_id: AudioBusId::from_raw(41),
            paused: true,
        })
        .unwrap();
    run.render(131);
    run.audio
        .try_send(AudioCommand::SetBusPause {
            bus_id: AudioBusId::from_raw(41),
            paused: false,
        })
        .unwrap();
    run.render(73);
    clear(&run, AudioAutomationTarget::BusGain(AudioBusId::from_raw(41)));
    clear(
        &run,
        AudioAutomationTarget::BusSend {
            source: AudioBusId::from_raw(41),
            destination: AudioBusId::from_raw(9),
            tap: AudioSendTap::PreFader,
        },
    );
    clear(&run, effect_target(AudioEffectTargetKind::Bus(AudioBusId::MASTER)));
    run.render(187);
    let log = streams::finish(run, capture);
    for fault in 0..4 {
        let mut malformed = log.clone();
        let RecordedAudioCommand::Mixer { command } = &mut malformed.commands[0].command else {
            panic!()
        };
        let RecordedMixerCommand::SetBusGraph { graph } = command.as_mut() else {
            panic!()
        };
        match fault {
            0 => graph.send_automation.clear(),
            1 => graph.send_automation[slot][0].value = -1.0,
            2 => graph.buses[2].gain_automation[1].dsp_sample = 0,
            3 => graph.buses[2].gain_automation[0].value = -1.0,
            _ => unreachable!(),
        }
        assert!(
            AudioCommandReplay::new(malformed, &acacia_audio_core::AudioMemory::default()).is_err(),
            "fault {fault}"
        );
    }
}

#[test]
fn command_capture_replays_prepared_transition_curves_ramps_and_independent_clock_pauses() {
    let mut run = Run::configured(config());
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let old = transitions::old_voice(&mut run);
    run.render(31);
    let (mut transition, ready, _) = transitions::waiting(old, 53, true, AudioTransitionLatePolicy::WaitForReady);
    ready.store(true, std::sync::atomic::Ordering::Release);
    let voice = transition.voices[0].as_mut().unwrap();
    voice.sample_source = acacia_audio_mixer::mixer::state::VoiceSampleSource::Buffer(streams::pcm(2048, 1).into());
    voice.effects = effects();
    voice.volume = 0.7;
    voice.pan = 0.4;
    voice.volume_fade = FadeState::new_transition(0.05, 0.7, 217, CurveShape::Linear);
    voice.tape = FadeState::new_transition(0.2, 1.0, 169, CurveShape::SCurve);
    voice.seek_ramp = FadeState::new_transition(0.1, 1.0, 71, CurveShape::Linear);
    voice.gain_automation = curve(0.07, 0.9);
    voice.pan_automation = curve(-0.8, 0.2);
    voice.transpose_automation = curve(-4.0, 7.0);
    voice.time_stretch = Some(
        acacia_audio_voice::voice::time_stretch::PreparedTimeStretch::new(
            AudioTimeStretchOptions {
                quality: AudioTimeStretchQuality::LowLatency,
                ..Default::default()
            },
            1,
            48000,
            &acacia_audio_core::AudioMemory::default(),
        )
        .unwrap(),
    );
    voice.sends[2] = Some(VoiceSend {
        bus: AudioBusId::from_raw(9),
        level: 0.7,
        tap: AudioSendTap::PostFader,
    });
    voice.send_automation[2] = curve(1.5, 0.03);
    run.audio.try_send(AudioCommand::TransitionGroup(transition)).unwrap();
    run.render(111);
    run.audio
        .try_send(AudioCommand::PauseVoice {
            voice_id: AudioVoiceId::from_raw(90),
        })
        .unwrap();
    run.render(67);
    run.audio
        .try_send(AudioCommand::ResumeVoice {
            voice_id: AudioVoiceId::from_raw(90),
        })
        .unwrap();
    run.render(3073);
    for target in [
        AudioAutomationTarget::VoiceGain(AudioVoiceId::from_raw(90)),
        AudioAutomationTarget::VoicePan(AudioVoiceId::from_raw(90)),
        AudioAutomationTarget::VoiceTransposition(AudioVoiceId::from_raw(90)),
        AudioAutomationTarget::VoiceSend {
            voice: AudioVoiceId::from_raw(90),
            bus: AudioBusId::from_raw(9),
            tap: AudioSendTap::PostFader,
        },
        effect_target(AudioEffectTargetKind::Voice(AudioVoiceId::from_raw(90))),
    ] {
        clear(&run, target);
    }
    run.render(4111);
    let log = streams::finish(run, capture);
    for fault in 0..7 {
        let mut malformed = log.clone();
        let RecordedAudioCommand::Transition { transition } = &mut malformed.commands[1].command else {
            panic!()
        };
        let voice = &mut transition.voices[0];
        match fault {
            0 => voice.gain_automation[0].value = -1.0,
            1 => voice.pan_automation[0].value = 2.0,
            2 => voice.transpose_automation[0].value = 25.0,
            3 => voice.send_automation[2][1].dsp_sample = 0,
            4 => voice.volume_fade.target = f32::NAN,
            5 => voice.tape.current = f32::INFINITY,
            6 => voice.seek_ramp.target = f32::NEG_INFINITY,
            _ => unreachable!(),
        }
        assert!(
            AudioCommandReplay::new(malformed, &acacia_audio_core::AudioMemory::default()).is_err(),
            "fault {fault}"
        );
    }
}
