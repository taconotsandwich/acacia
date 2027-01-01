//! The modulator panel's rules that hold without an editor.

use acacia_audio::engine::RawId as _;
use acacia_audio::engine::Validate;
use acacia_audio::{
    AudioBusId, AudioEffectKind, AudioEventDefinition, AudioLfoWaveform, AudioModulationCombination,
    AudioModulationTarget, AudioModulator, AudioSendTap, EventCommand, Instrument, VoiceSend,
};
use acacia_audio_effects::{effects::Limiter, effects::MultibandDynamics};
use acacia_bindgen::audio_bus_gen::AudioBusEntry;

use super::modulator_form::{ModulatorForm, parse_target, target_text};
use super::modulators::{modulator_line, modulator_problems};
use super::tests::{EVENT, event, merged};
use acacia_audio_session_editor::document::Diagnostic;

const SEEDED: AudioModulator = AudioModulator::Random {
    min: 0.25,
    max: 1.0,
    rate_hz: 4.0,
    seed: 9,
    target: AudioModulationTarget::Volume,
    combination: AudioModulationCombination::Multiply,
};

fn buses() -> Vec<AudioBusEntry> {
    vec![
        AudioBusEntry {
            name: "Music".to_string(),
            id: 1,
        },
        AudioBusEntry {
            name: "Sound Effects".to_string(),
            id: 2,
        },
    ]
}

fn form(source: &str, settings: &[(&'static str, &str)]) -> ModulatorForm {
    let mut form = ModulatorForm::fresh();
    form.source = source.to_string();
    for (id, text) in settings {
        form.settings.insert(id, text.to_string());
    }
    form
}

fn holds(source: &str, settings: &[(&'static str, &str)]) -> bool {
    form(source, settings).modulator(&buses()).is_ok()
}

const FREQUENCY: &str = "sync-modulator-frequency";
const PHASE: &str = "sync-modulator-phase";
const MIN: &str = "sync-modulator-min";
const MAX: &str = "sync-modulator-max";
const ATTACK: &str = "sync-modulator-attack";
const SUSTAIN: &str = "sync-modulator-sustain";
const RATE: &str = "sync-modulator-rate";
const SEED: &str = "sync-modulator-seed";
const KEY_BUS: &str = "sync-modulator-key-bus";
const FLOOR: &str = "sync-modulator-floor";
const CEILING: &str = "sync-modulator-ceiling";
const INVERT: &str = "sync-modulator-invert";
const WAVEFORM: &str = "sync-modulator-waveform";

#[test]
fn every_target_round_trips_through_its_text() {
    let buses = buses();
    for target in [
        AudioModulationTarget::Volume,
        AudioModulationTarget::PlaybackRate,
        AudioModulationTarget::Pan,
        AudioModulationTarget::Transposition { amount: -12.5 },
        AudioModulationTarget::EffectParameter {
            slot: 7,
            effect: AudioEffectKind::LowPass,
            parameter: 0,
            amount: 0.5,
        },
        AudioModulationTarget::SendLevel {
            bus: AudioBusId::from_raw(2),
            pre_fader: true,
        },
        AudioModulationTarget::SendLevel {
            bus: AudioBusId::MASTER,
            pre_fader: false,
        },
        // A bus the project does not declare keeps its number.
        AudioModulationTarget::SendLevel {
            bus: AudioBusId::from_raw(9),
            pre_fader: false,
        },
    ] {
        assert_eq!(
            parse_target(&target_text(&target, &buses), &buses),
            Ok(target),
            "{target:?}"
        );
    }
    assert_eq!(
        target_text(
            &AudioModulationTarget::SendLevel {
                bus: AudioBusId::from_raw(2),
                pre_fader: true
            },
            &buses
        ),
        "send_level Sound Effects pre_fader"
    );
}

#[test]
fn a_target_no_event_can_drive_is_refused() {
    let limiter = format!("effect_param 0 Limiter {} 1", Limiter::LOOKAHEAD_MS);
    let multiband = format!("effect_param 0 MultibandDynamics {} 1", MultibandDynamics::LOOKAHEAD_MS);
    for (target, reason) in [
        ("pitch", "not a target"),
        ("bus_volume Music", "not a target"),
        ("transposition", "not a target"),
        ("effect_param 0 LowPass 0", "not a target"),
        ("effect_param 0 Nothing 0 1", "not an effect"),
        ("effect_param 8 LowPass 0 1", "slot 0..8"),
        ("effect_param 0 LowPass 99 1", "parameter index"),
        ("effect_param 0 LowPass 0 inf", "finite amount"),
        ("transposition NaN", "finite"),
        (limiter.as_str(), "lookahead"),
        (multiband.as_str(), "lookahead"),
        ("send_level Nowhere post_fader", "no bus 'Nowhere'"),
        ("send_level Music sideways", "not a send tap"),
        ("send_level post_fader", "not a target"),
    ] {
        let mut form = ModulatorForm::fresh();
        form.target = target.to_string();
        let refusal = form.modulator(&buses()).unwrap_err();
        assert!(refusal.contains(reason), "{target}: {refusal}");
    }
}

#[test]
fn a_custom_effect_target_needs_its_effect_in_the_event() {
    let mut form = ModulatorForm::fresh();
    form.target = "effect_param 0 Custom 0 1".to_string();
    let modulator = form.modulator(&buses()).unwrap();
    let mut event = event();
    event.modulators.push(modulator);
    let refusal = event.validate().unwrap_err().to_string();
    assert!(refusal.contains("registered effect"), "{refusal}");
}

#[test]
fn a_multiplier_cannot_go_negative_but_an_addition_can() {
    let negative = [(MIN, "-1"), (MAX, "1")];
    let mut multiplied = form("lfo", &negative);
    assert!(multiplied.modulator(&buses()).is_err());
    multiplied.combination = "replace".to_string();
    assert!(multiplied.modulator(&buses()).is_err());
    multiplied.combination = "add".to_string();
    assert!(multiplied.modulator(&buses()).is_ok());
    multiplied.combination = "divide".to_string();
    let refusal = multiplied.modulator(&buses()).unwrap_err();
    assert!(refusal.contains("multiply, add, replace"), "{refusal}");
    // A pan or transposition swings both ways whatever combines it.
    let mut panned = form("lfo", &negative);
    panned.target = "pan".to_string();
    assert!(panned.modulator(&buses()).is_ok());
}

#[test]
fn the_runtime_limits_hold_at_their_boundaries() {
    assert!(holds("lfo", &[(FREQUENCY, "1000"), (PHASE, "0.999")]));
    assert!(holds("lfo", &[(MIN, "16"), (MAX, "16")]));
    assert!(!holds("lfo", &[(FREQUENCY, "0")]));
    assert!(!holds("lfo", &[(FREQUENCY, "1000.5")]));
    assert!(!holds("lfo", &[(PHASE, "1")]));
    assert!(!holds("lfo", &[(MIN, "0"), (MAX, "16.5")]));
    assert!(!holds("lfo", &[(MIN, "2"), (MAX, "1")]));
    assert!(!holds("lfo", &[(WAVEFORM, "noise")]));

    assert!(holds("ahdsr", &[(ATTACK, "86400"), (SUSTAIN, "1")]));
    assert!(holds("ahdsr", &[(ATTACK, "0"), (SUSTAIN, "0")]));
    assert!(!holds("ahdsr", &[(ATTACK, "86401")]));
    assert!(!holds("ahdsr", &[(ATTACK, "-1")]));
    assert!(!holds("ahdsr", &[(SUSTAIN, "1.5")]));

    assert!(holds("random", &[(RATE, "0")]));
    assert!(holds("random", &[(RATE, "1000")]));
    assert!(holds("random", &[(SEED, "9223372036854775807")]));
    assert!(!holds("random", &[(RATE, "1001")]));
    assert!(!holds("random", &[(SEED, "9223372036854775808")]));
    assert!(!holds("random", &[(SEED, "-1")]));

    let sidechain = |floor, ceiling| holds("sidechain", &[(FLOOR, floor), (CEILING, ceiling)]);
    assert!(sidechain("-120", "24"));
    assert!(!sidechain("-121", "0"));
    assert!(!sidechain("0", "25"));
    assert!(!sidechain("0", "0"));
    assert!(!holds("sidechain", &[(INVERT, "maybe")]));
    assert!(!holds("sidechain", &[(KEY_BUS, "Nowhere")]));

    assert!(!holds("clock", &[]));
}

#[test]
fn every_source_round_trips_through_its_fields() {
    let buses = buses();
    for source in [
        AudioModulator::Lfo {
            waveform: AudioLfoWaveform::Saw,
            frequency_hz: 2.5,
            phase: 0.25,
            min: 0.5,
            max: 1.5,
            target: AudioModulationTarget::Volume,
            combination: AudioModulationCombination::Multiply,
        },
        AudioModulator::Ahdsr {
            attack: 0.01,
            hold: 0.5,
            decay: 0.25,
            sustain: 0.75,
            release: 2.0,
            target: AudioModulationTarget::Volume,
            combination: AudioModulationCombination::Multiply,
        },
        SEEDED,
        AudioModulator::Sidechain {
            key_bus: AudioBusId::from_raw(1),
            attack: 0.1,
            release: 0.2,
            floor_db: -48.0,
            ceiling_db: -6.0,
            min: 0.25,
            max: 1.0,
            inverted: true,
            target: AudioModulationTarget::Volume,
            combination: AudioModulationCombination::Multiply,
        },
    ] {
        let modulator = source.with_combination(AudioModulationCombination::Replace);
        let form = ModulatorForm::of(&modulator, &buses);
        assert_eq!(form.modulator(&buses), Ok(modulator), "{form:?}");
    }
}

#[test]
fn a_seed_makes_the_same_modulator_every_time() {
    let seeded = form("random", &[(SEED, "9")]);
    assert_eq!(seeded.modulator(&buses()), seeded.modulator(&buses()));
    let other = form("random", &[(SEED, "10")]);
    assert_ne!(seeded.modulator(&buses()), other.modulator(&buses()));
}

fn warnings(modulator: AudioModulator) -> Vec<Diagnostic> {
    let mut event = event();
    event.modulators.push(modulator);
    let problems = modulator_problems(&event, &buses());
    assert!(problems.iter().all(|problem| !problem.is_error()));
    problems
}

fn sidechain(key_bus: AudioBusId) -> AudioModulator {
    AudioModulator::Sidechain {
        key_bus,
        attack: 0.1,
        release: 0.2,
        floor_db: -48.0,
        ceiling_db: -6.0,
        min: 0.25,
        max: 1.0,
        inverted: true,
        target: AudioModulationTarget::Volume,
        combination: AudioModulationCombination::Multiply,
    }
}

#[test]
fn a_missing_sidechain_is_reported_and_still_saves() {
    assert!(warnings(sidechain(AudioBusId::from_raw(1))).is_empty());
    assert!(warnings(sidechain(AudioBusId::MASTER)).is_empty());
    let missing = warnings(sidechain(AudioBusId::from_raw(7)));
    assert_eq!(missing.len(), 1);
    assert_eq!(missing[0].field.as_deref(), Some("modulators[0].key_bus"));
    assert!(missing[0].message.contains("Key bus 7"), "{missing:?}");
    assert!(missing[0].message.contains("silence"), "{missing:?}");

    let mut form = ModulatorForm::fresh();
    form.source = "sidechain".to_string();
    form.settings.insert(KEY_BUS, "7".to_string());
    let saved = form.modulator(&buses()).unwrap();
    assert_eq!(saved, ModulatorForm::of(&saved, &buses()).modulator(&buses()).unwrap());
    let mut event = event();
    event.modulators.push(saved);
    assert!(event.validate().is_ok());
}

#[test]
fn a_target_with_nothing_to_bind_is_reported() {
    let send = |bus, tap| {
        warnings(SEEDED.with_target(AudioModulationTarget::SendLevel {
            bus,
            pre_fader: tap == AudioSendTap::PreFader,
        }))
    };
    let undeclared = send(AudioBusId::from_raw(7), AudioSendTap::PostFader);
    assert!(undeclared[0].message.contains("Send bus 7"), "{undeclared:?}");
    let unsent = send(AudioBusId::from_raw(1), AudioSendTap::PreFader);
    assert!(unsent[0].message.contains("no pre_fader send to Music"), "{unsent:?}");
    let unbound = warnings(
        SEEDED
            .with_target(AudioModulationTarget::EffectParameter {
                slot: 3,
                effect: AudioEffectKind::LowPass,
                parameter: 0,
                amount: 1.0,
            })
            .with_combination(AudioModulationCombination::Add),
    );
    assert!(unbound[0].message.contains("slot 3 holds no LowPass"), "{unbound:?}");

    let mut sent = event();
    sent.sends.push(VoiceSend {
        bus: AudioBusId::from_raw(1),
        level: 1.0,
        tap: AudioSendTap::PreFader,
    });
    sent.modulators
        .push(SEEDED.with_target(AudioModulationTarget::SendLevel {
            bus: AudioBusId::from_raw(1),
            pre_fader: true,
        }));
    assert!(modulator_problems(&sent, &buses()).is_empty());
}

#[test]
fn an_event_holds_eight_modulators_and_only_on_a_voice_instrument() {
    let mut event = event();
    event.modulators = vec![SEEDED; 8];
    assert!(event.validate().is_ok());
    event.modulators.push(SEEDED);
    let refusal = event.validate().unwrap_err().to_string();
    assert!(refusal.contains("at most eight"), "{refusal}");

    event.modulators.truncate(1);
    event.instrument = Instrument::Command {
        command: EventCommand::SetGlobalParameter {
            parameter: "tension".to_string(),
            value: 1.0,
        },
    };
    let refusal = event.validate().unwrap_err().to_string();
    assert!(refusal.contains("voice presets"), "{refusal}");
}

#[test]
fn the_form_lists_the_limits_and_an_effects_parameters() {
    let mut form = ModulatorForm::fresh();
    assert!(form.limits().contains("At most 8 modulators"));
    assert!(form.limits().contains("frequency above 0"));
    form.source = "ahdsr".to_string();
    assert!(form.limits().contains("sustain from 0 to 1"));
    form.target = "effect_param 0 Limiter".to_string();
    let limits = form.limits();
    assert!(limits.contains("Limiter:"), "{limits}");
    assert!(limits.contains("1 = lookahead_ms"), "{limits}");
}

#[test]
fn a_line_names_the_source_and_where_it_goes() {
    let buses = buses();
    assert_eq!(
        modulator_line(
            1,
            &SEEDED.with_target(AudioModulationTarget::SendLevel {
                bus: AudioBusId::from_raw(1),
                pre_fader: false
            }),
            &buses
        ),
        "1: random 4 Hz, 0.25 to 1, seed 9 -> send_level Music post_fader, multiply"
    );
    assert_eq!(
        modulator_line(0, &sidechain(AudioBusId::from_raw(7)), &buses),
        "0: sidechain from 7, 0.25 to 1 -> volume, multiply"
    );
}

#[test]
fn modulators_round_trip_through_the_document() {
    let modulators = vec![
        SEEDED
            .with_target(AudioModulationTarget::EffectParameter {
                slot: 1,
                effect: AudioEffectKind::LowPass,
                parameter: 0,
                amount: 0.5,
            })
            .with_combination(AudioModulationCombination::Add),
        AudioModulator::Lfo {
            waveform: AudioLfoWaveform::Triangle,
            frequency_hz: 0.5,
            phase: 0.25,
            min: -1.0,
            max: 1.0,
            target: AudioModulationTarget::Transposition { amount: 2.0 },
            combination: AudioModulationCombination::Add,
        },
        SEEDED.with_target(AudioModulationTarget::SendLevel {
            bus: AudioBusId::from_raw(2),
            pre_fader: true,
        }),
        AudioModulator::Ahdsr {
            attack: 0.5,
            hold: 0.0,
            decay: 0.25,
            sustain: 0.5,
            release: 1.0,
            target: AudioModulationTarget::Pan,
            combination: AudioModulationCombination::Add,
        },
        sidechain(AudioBusId::from_raw(7)),
    ];
    let written = merged(EVENT, |event| event.modulators = modulators.clone());
    assert!(written.starts_with("# Footsteps on every surface."), "{written}");
    let read: AudioEventDefinition = toml::from_str(&written).unwrap();
    assert_eq!(read.modulators, modulators);
    assert!(read.validate().is_ok());
}
