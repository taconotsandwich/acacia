use super::*;
use acacia_audio_core::BusId;
use acacia_audio_device::AudioEventDefinition;
use acacia_audio_device::Instrument;
use acacia_audio_mixer::clock::Quantization;
use acacia_audio_mixer::event::automation::Automation;
use acacia_audio_mixer::event::automation::AutomationTarget;
use acacia_audio_mixer::event::parameter::ParameterDefinition;
use acacia_audio_mixer::event::parameter::ParameterFlags;
use acacia_audio_mixer::event::parameter::ParameterKind;
use acacia_audio_mixer::voice::modulation::LfoWaveform;
use acacia_audio_mixer::voice::modulation::Modulator;
use acacia_audio_mixer::voice::modulation::ModulatorSource;

#[path = "modulation/retrigger.rs"]
mod retrigger;

#[test]
fn event_modulator_handles_survive_stop_start_and_reject_replacement_and_release() {
    let mut h = Harness::new(8);
    h.clip("tone", 48_000);
    let id = h.events.create(Arc::new(event(vec![gain(0.5)]))).unwrap();
    let first = h.events.modulator_handle(id, 0).unwrap().unwrap();
    assert_eq!(
        first.owner(),
        acacia_audio_mixer::voice::modulation::ModulatorOwner::Event(id)
    );
    assert!(h.audio.modulator(first).is_err());
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    h.render(1);
    h.events.stop(id, Fade::NONE).unwrap();
    h.tick();
    h.render(1);
    h.tick();
    assert_eq!(h.events.modulator(first).unwrap(), gain(0.5));
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    h.render(1);
    assert_eq!(h.events.modulator_handle(id, 0).unwrap(), Some(first));
    let next = h
        .events
        .set_modulator(id, 0, Some(gain(0.5)))
        .unwrap()
        .unwrap();
    assert_ne!(first, next);
    assert!(h.events.remove_modulator(first).is_err());
    assert_eq!(h.events.modulator(next).unwrap(), gain(0.5));
    h.events.remove_modulator(next).unwrap();
    assert!(h.events.modulator(next).is_err());
    let last = h
        .events
        .set_modulator(id, 0, Some(gain(0.25)))
        .unwrap()
        .unwrap();
    h.events.release(id).unwrap();
    assert!(h.events.modulator(last).is_err());
    assert!(h.events.remove_modulator(last).is_err());
}

#[test]
fn identical_event_modulator_replacement_restarts_phase_after_queue_retry() {
    let mut h = Harness::new(1);
    h.clip("tone", 48_000);
    let lfo = Modulator::volume(ModulatorSource::Lfo {
        waveform: LfoWaveform::Saw,
        frequency_hz: 1000.0,
        phase: 0.0,
        min: 0.0,
        max: 1.0,
    });
    let id = h.events.create(Arc::new(event(vec![lfo]))).unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    h.render(12);
    let first = h.events.modulator_handle(id, 0).unwrap().unwrap();
    h.audio.set_paused(false).unwrap();
    let second = h.events.set_modulator(id, 0, Some(lfo)).unwrap().unwrap();
    h.tick();
    assert_ne!(first, second);
    assert!(h.events.modulator(first).is_err());
    assert_eq!(h.events.modulator(second).unwrap(), lfo);
    assert_level(&h.render(1), 0.25);
    h.tick();
    assert_level(&h.render(1), 0.0);
    h.tick();
    assert!(h.receiver.is_empty());
    assert_level(&h.render(1), 1.0 / 48.0);
}

fn gain(value: f32) -> Modulator {
    Modulator::volume(
        acacia_audio_mixer::voice::modulation::ModulatorSource::Random {
            min: value,
            max: value,
            rate_hz: 0.0,
            seed: 123,
        },
    )
}

fn envelope(attack: f32, release: f32) -> Modulator {
    Modulator::volume(
        acacia_audio_mixer::voice::modulation::ModulatorSource::Ahdsr {
            attack,
            hold: 0.0,
            decay: 0.0,
            sustain: 1.0,
            release,
        },
    )
}

fn event(modulators: Vec<Modulator>) -> AudioEventDefinition {
    let mut event = definition(Instrument::Single {
        clip: "tone".into(),
    });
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
        Modulator::send(
            acacia_audio_core::BusId(42),
            acacia_audio_mixer::config::SendTap::PreFader,
            gain(0.25).source,
        ),
        Modulator::playback_rate(envelope(0.01, 0.2).source),
        Modulator::volume(ModulatorSource::Sidechain {
            key_bus: BusId(42),
            attack: 0.01,
            release: 0.2,
            floor_db: -60.0,
            ceiling_db: 0.0,
            min: 0.2,
            max: 1.0,
            invert: true,
        }),
    ]);
    definition.sends = vec![acacia_audio_mixer::voice::routing::VoiceSend {
        bus: acacia_audio_core::BusId(42),
        level: 0.5,
        tap: acacia_audio_mixer::config::SendTap::PreFader,
    }];
    let decoded: AudioEventDefinition =
        toml::from_str(&toml::to_string(&definition).unwrap()).unwrap();
    assert_eq!(decoded, definition);
    assert_eq!(
        AudioEventDefinition::from_value(acacia_binary::to_value(&definition).unwrap()).unwrap(),
        definition
    );
    for invalid in [
        vec![gain(1.0); 9],
        vec![gain(-1.0)],
        vec![envelope(f32::NAN, 0.0)],
    ] {
        assert!(event(invalid).validate().is_err());
    }
}

#[test]
fn authored_modulation_starts_atomically_and_multiplies_parameter_automation() {
    let mut h = Harness::new(1);
    h.clip("tone", 48_000);
    let mut definition = event(vec![gain(0.5)]);
    definition.parameters.push(ParameterDefinition {
        name: "gain".into(),
        kind: ParameterKind::Continuous {
            min: 0.0,
            max: 1.0,
            default: 1.0,
        },
        flags: ParameterFlags::empty(),
    });
    definition.automation.push(
        Automation::new(
            "gain",
            AutomationTarget::Volume,
            vec![(0.0, 0.0), (1.0, 1.0)],
        )
        .unwrap(),
    );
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
fn event_pitch_modulation_reaches_new_and_existing_voices() {
    let mut h = Harness::new(1);
    h.clip("tone", 48_000);
    let playback_rate = Modulator::playback_rate(gain(2.0).source);
    let id = h
        .events
        .create(Arc::new(event(vec![playback_rate])))
        .unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    assert_level(&h.render(48), 1.0);
    h.tick();
    assert!((h.events.timeline_position(id) - 96.0 / 48_000.0).abs() < 1e-8);
    h.events
        .set_modulator(id, 0, Some(Modulator::playback_rate(gain(0.5).source)))
        .unwrap();
    h.tick();
    h.render(48);
    h.tick();
    assert!((h.events.timeline_position(id) - 120.0 / 48_000.0).abs() < 1e-8);
    assert_eq!(h.events.instance(id).unwrap().playback_rate(), 1.0);
}

#[test]
fn cleared_slots_keep_later_indices_on_live_voices_and_after_restart() {
    let mut h = Harness::new(8);
    h.clip("tone", 48_000);
    let id = h
        .events
        .create(Arc::new(event(vec![gain(0.5), gain(0.25)])))
        .unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    assert_level(&h.render(1), 0.125);
    h.events.set_modulator(id, 0, None).unwrap();
    h.tick();
    assert_level(&h.render(1), 0.25);
    h.events.stop(id, Fade::NONE).unwrap();
    h.tick();
    h.render(1);
    h.tick();
    assert_eq!(h.events.state(id), EventState::Stopped);
    assert_eq!(
        h.events
            .modulator_handle(id, 0)
            .unwrap()
            .map(|handle| h.events.modulator(handle).unwrap()),
        None
    );
    assert_eq!(
        h.events
            .modulator_handle(id, 1)
            .unwrap()
            .map(|handle| h.events.modulator(handle).unwrap()),
        Some(gain(0.25))
    );
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    assert_level(&h.render(1), 0.25);
    h.events.set_modulator(id, 1, Some(gain(0.75))).unwrap();
    h.tick();
    assert_level(&h.render(1), 0.75);
    h.events.release(id).unwrap();
    assert!(h.events.modulator_handle(id, 0).is_err());
    assert!(h.events.set_modulator(id, 0, None).is_err());
}

#[test]
fn queue_pressure_retries_each_voice_and_each_slot_without_restarting_accepted_slots() {
    let mut h = Harness::new(1);
    h.clip("tone", 48_000);
    let mut definition = event(vec![gain(0.5), gain(0.5)]);
    definition.instrument = Instrument::Scatterer {
        clips: vec!["tone".into()],
        interval_seconds: (0.0, 0.0),
        spread: 0.0,
        count: 2,
    };
    let id = h.events.create(Arc::new(definition)).unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    assert_level(&h.render(1), 0.25);
    h.tick();
    assert_level(&h.render(1), 0.5);
    h.events.set_modulator(id, 0, Some(gain(0.25))).unwrap();
    h.events.set_modulator(id, 1, None).unwrap();
    for expected in [0.375, 0.5, 0.375, 0.5] {
        h.tick();
        assert_eq!(h.receiver.len(), 1);
        assert_level(&h.render(1), expected);
    }
    h.tick();
    assert!(h.receiver.is_empty());
    assert!(h.events.instance(id).unwrap().error().is_none());
}

#[test]
fn modulation_phase_freezes_on_pause_and_is_not_reset_by_event_ticks() {
    let mut h = Harness::new(8);
    h.clip("tone", 48_000);
    let lfo = Modulator::volume(
        acacia_audio_mixer::voice::modulation::ModulatorSource::Lfo {
            waveform: LfoWaveform::Saw,
            frequency_hz: 1000.0,
            phase: 0.0,
            min: 0.0,
            max: 1.0,
        },
    );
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
    assert!(h.events.set_modulator(id, 8, None).is_err());
    assert!(h.events.set_modulator(id, 0, Some(gain(f32::NAN))).is_err());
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
    let id = h
        .events
        .create(Arc::new(event(vec![envelope(0.1, 0.1)])))
        .unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.events.key_off(id).unwrap();
    h.tick();
    assert_eq!(h.receiver.len(), 1);
    assert_level(&h.render(480), 0.0);
    h.tick();
    assert!(h.receiver.is_empty());
    h.events
        .set_modulator(id, 0, Some(envelope(0.2, 0.1)))
        .unwrap();
    h.tick();
    assert_level(&h.render(480), 0.0);
}

#[test]
fn key_off_releases_from_the_current_level_and_replacement_keeps_the_gate_closed() {
    let mut h = Harness::new(1);
    h.clip("tone", 48_000);
    let id = h
        .events
        .create(Arc::new(event(vec![envelope(0.0, 0.01)])))
        .unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    assert_level(&h.render(8), 1.0);
    h.events.key_off(id).unwrap();
    h.tick();
    let output = h.render(241);
    assert_level(&output[..2], 1.0);
    assert_level(&output[480..], 0.5);
    h.events
        .set_modulator(id, 0, Some(envelope(0.1, 0.01)))
        .unwrap();
    h.tick();
    assert_level(&h.render(480), 0.0);
}
