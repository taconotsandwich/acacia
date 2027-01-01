use super::*;
use acacia_audio_clock::AudioSendTap;
use acacia_audio_clock::Quantization;
use acacia_audio_core::AudioBusId;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_core::engine::Validate;
use acacia_audio_event_model::AudioEventDefinition;
use acacia_audio_event_model::Instrument;
use acacia_audio_mixer::event::automation::Automation;
use acacia_audio_mixer::event::automation::AutomationTarget;
use acacia_audio_mixer::event::parameter::AudioEventParameterFlags;
use acacia_audio_mixer::event::parameter::AudioEventParameterInfo;
use acacia_audio_mixer::event::parameter::ParameterKind;
use acacia_audio_voice::voice::modulation::AudioModulator;
use acacia_audio_voice::voice::modulation::control::ModulatorHandleInternal as _;
use acacia_audio_voice::voice::modulation::{AudioLfoWaveform, AudioModulationCombination, AudioModulationTarget};

#[path = "modulation/retrigger.rs"]
mod retrigger;

#[test]
fn event_modulator_handles_survive_stop_start_and_reject_release() {
    let mut h = Harness::new(8);
    h.clip("tone", 48_000);
    let id = h.events.create(Arc::new(event(vec![gain(0.5)]))).unwrap();
    let first = h.events.modulator_handle(id, 0).unwrap().unwrap();
    assert_eq!(
        (first.owner(), first.event()),
        (
            acacia_audio_voice::voice::modulation::AudioModulatorOwner::Event,
            Some(id)
        )
    );
    assert!(h.audio.modulator(first).is_err());
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    h.render(1);
    h.events.stop(id, AudioFade::IMMEDIATE).unwrap();
    h.tick();
    h.render(1);
    h.tick();
    assert_eq!(h.events.modulator(first).unwrap(), gain(0.5));
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    h.render(1);
    assert_eq!(h.events.modulator_handle(id, 0).unwrap(), Some(first));
    h.events.release(id).unwrap();
    assert!(h.events.modulator(first).is_err());
    assert!(h.events.modulator_handle(id, 0).is_err());
    assert!(h.events.restart_modulator(first).is_err());
}

fn gain(value: f32) -> AudioModulator {
    acacia_audio_voice::voice::modulation::AudioModulator::Random {
        min: value,
        max: value,
        rate_hz: 0.0,
        seed: 123,
        target: AudioModulationTarget::Volume,
        combination: AudioModulationCombination::Multiply,
    }
}

fn envelope(attack: f32, release: f32) -> AudioModulator {
    acacia_audio_voice::voice::modulation::AudioModulator::Ahdsr {
        attack_seconds: attack,
        hold_seconds: 0.0,
        decay_seconds: 0.0,
        sustain: 1.0,
        release_seconds: release,
        target: AudioModulationTarget::Volume,
        combination: AudioModulationCombination::Multiply,
    }
}

fn event(modulators: Vec<AudioModulator>) -> AudioEventDefinition {
    let mut event = definition(Instrument::Single { clip: "tone".into() });
    event.modulators = modulators;
    event
}

fn assert_level(output: &[f32], gain: f32) {
    let expected = 0.5 * std::f32::consts::FRAC_1_SQRT_2 * gain;
    assert!(
        output.iter().all(|sample| (sample - expected).abs() < 1e-5),
        "{output:?} != {expected}"
    );
}

#[test]
fn event_modulators_roundtrip_and_reject_invalid_definitions() {
    let mut definition = event(vec![
        gain(0.5),
        gain(0.25).with_target(AudioModulationTarget::SendLevel {
            bus: acacia_audio_core::AudioBusId::from_raw(42),
            tap: AudioSendTap::PreFader,
        }),
        envelope(0.01, 0.2).with_target(AudioModulationTarget::PlaybackRate),
        AudioModulator::Sidechain {
            key_bus: AudioBusId::from_raw(42),
            attack_seconds: 0.01,
            release_seconds: 0.2,
            floor_db: -60.0,
            ceiling_db: 0.0,
            min: 0.2,
            max: 1.0,
            inverted: true,
            target: AudioModulationTarget::Volume,
            combination: AudioModulationCombination::Multiply,
        },
    ]);
    definition.sends = vec![acacia_audio_voice::voice::routing::VoiceSend {
        bus: acacia_audio_core::AudioBusId::from_raw(42),
        level: 0.5,
        tap: acacia_audio_clock::AudioSendTap::PreFader,
    }];
    let decoded: AudioEventDefinition = toml::from_str(&toml::to_string(&definition).unwrap()).unwrap();
    assert_eq!(decoded, definition);
    assert_eq!(
        AudioEventDefinition::from_value(acacia_binary::to_value(&definition).unwrap()).unwrap(),
        definition
    );
    for invalid in [vec![gain(1.0); 9], vec![gain(-1.0)], vec![envelope(f32::NAN, 0.0)]] {
        assert!(event(invalid).validate().is_err());
    }
}

#[test]
fn authored_modulation_starts_atomically_and_multiplies_parameter_automation() {
    let mut h = Harness::new(1);
    h.clip("tone", 48_000);
    let mut definition = event(vec![gain(0.5)]);
    definition.parameters.push(AudioEventParameterInfo {
        name: "gain".into(),
        kind: ParameterKind::Continuous {
            min: 0.0,
            max: 1.0,
            default: 1.0,
        },
        flags: AudioEventParameterFlags::empty(),
    });
    definition
        .automation
        .push(Automation::new("gain", AutomationTarget::Volume, vec![(0.0, 0.0), (1.0, 1.0)]).unwrap());
    let id = h.events.create(Arc::new(definition)).unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    assert_eq!(h.receiver.len(), 1);
    assert_level(&h.render(16), 0.5);
    h.events.set_parameter(id, "gain", 0.25).unwrap();
    h.tick();
    assert_level(&h.render(16), 0.125);
}

#[test]
fn event_pitch_modulation_reaches_voices_without_mutating_base_rate() {
    let mut h = Harness::new(1);
    h.clip("tone", 48_000);
    let playback_rate = gain(2.0).with_target(AudioModulationTarget::PlaybackRate);
    let id = h.events.create(Arc::new(event(vec![playback_rate]))).unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    assert_level(&h.render(48), 1.0);
    h.tick();
    assert!((h.events.timeline_position(id) - 96.0 / 48_000.0).abs() < 1e-8);
    assert_eq!(h.events.instance(id).unwrap().playback_rate(), 1.0);
}

#[test]
fn modulation_phase_freezes_on_pause_and_is_not_reset_by_event_ticks() {
    let mut h = Harness::new(8);
    h.clip("tone", 48_000);
    let lfo = acacia_audio_voice::voice::modulation::AudioModulator::Lfo {
        waveform: AudioLfoWaveform::Saw,
        frequency_hz: 1000.0,
        phase: 0.0,
        min: 0.0,
        max: 1.0,
        target: AudioModulationTarget::Volume,
        combination: AudioModulationCombination::Multiply,
    };
    let id = h.events.create(Arc::new(event(vec![lfo]))).unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    let first = h.render(12);
    assert_level(&first[..2], 0.0);
    h.tick();
    assert!(h.receiver.is_empty());
    h.events.pause(id).unwrap();
    h.tick();
    assert_level(&h.render(120), 0.0);
    h.events.resume(id).unwrap();
    h.tick();
    assert_level(&h.render(1), 0.25);
    assert!(h.events.modulator_handle(id, 8).is_err());
    assert_eq!(
        h.events
            .modulator_handle(id, 0)
            .unwrap()
            .map(|handle| h.events.modulator(handle).unwrap()),
        Some(lfo)
    );
}

#[test]
fn key_off_before_play_starts_in_release_even_with_a_single_command_queue() {
    let mut h = Harness::new(1);
    h.clip("tone", 48_000);
    let id = h.events.create(Arc::new(event(vec![envelope(0.1, 0.1)]))).unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.events.key_off(id).unwrap();
    h.tick();
    assert_eq!(h.receiver.len(), 1);
    assert_level(&h.render(480), 0.0);
    h.tick();
    assert!(h.receiver.is_empty());
}

#[test]
fn key_off_releases_from_the_current_level() {
    let mut h = Harness::new(1);
    h.clip("tone", 48_000);
    let id = h.events.create(Arc::new(event(vec![envelope(0.0, 0.01)]))).unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    assert_level(&h.render(8), 1.0);
    h.events.key_off(id).unwrap();
    h.tick();
    let output = h.render(241);
    assert_level(&output[..2], 1.0);
    assert_level(&output[480..], 0.5);
}
