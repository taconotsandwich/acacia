//! The fields of one modulator as text, and the spelling of its target: what the
//! panel shows and what it reads back, held to what the runtime accepts.

use acacia_audio::engine::RawId as _;
use acacia_audio_mixer::event::automation::MASTER_BUS;
use std::collections::BTreeMap;

use acacia_audio::engine::ModulatorInternal as _;
use acacia_audio::{
    AudioBusId, AudioEffectKind, AudioEffectParameterId, AudioLfoWaveform, AudioModulationCombination,
    AudioModulationTarget, AudioModulator, AudioSendTap, MAX_MODULATORS,
};
use acacia_audio_effects::AudioEffectParameterIdInternal as _;
use acacia_bindgen::audio_bus_gen::AudioBusEntry;

use acacia_audio_session_editor::document::MIXER_SETTINGS_PATH;

use super::parameters::number;

pub(super) const WAVEFORM: &str = "sync-modulator-waveform";
pub(super) const FREQUENCY: &str = "sync-modulator-frequency";
pub(super) const PHASE: &str = "sync-modulator-phase";
pub(super) const MIN: &str = "sync-modulator-min";
pub(super) const MAX: &str = "sync-modulator-max";
pub(super) const ATTACK: &str = "sync-modulator-attack";
pub(super) const HOLD: &str = "sync-modulator-hold";
pub(super) const DECAY: &str = "sync-modulator-decay";
pub(super) const SUSTAIN: &str = "sync-modulator-sustain";
pub(super) const RELEASE: &str = "sync-modulator-release";
pub(super) const RATE: &str = "sync-modulator-rate";
pub(super) const SEED: &str = "sync-modulator-seed";
pub(super) const KEY_BUS: &str = "sync-modulator-key-bus";
pub(super) const FLOOR: &str = "sync-modulator-floor";
pub(super) const CEILING: &str = "sync-modulator-ceiling";
pub(super) const INVERT: &str = "sync-modulator-invert";

/// Every setting, with the text a new modulator starts from.
pub(super) const SETTINGS: [(&str, &str); 16] = [
    (WAVEFORM, "sine"),
    (FREQUENCY, "1"),
    (PHASE, "0"),
    (MIN, "0"),
    (MAX, "1"),
    (ATTACK, "0.01"),
    (HOLD, "0"),
    (DECAY, "0.1"),
    (SUSTAIN, "1"),
    (RELEASE, "0.1"),
    (RATE, "1"),
    (SEED, "0"),
    (KEY_BUS, MASTER_BUS),
    (FLOOR, "-60"),
    (CEILING, "0"),
    (INVERT, "false"),
];

/// Each source, the settings it takes, and the limits the runtime holds them to.
pub(super) const SOURCES: [(&str, &[&str], &str); 4] = [
    (
        "lfo",
        &[WAVEFORM, FREQUENCY, PHASE, MIN, MAX],
        "LFO: frequency above 0 up to 1000 Hz, phase from 0 up to but not 1, min and max within -16 to 16.",
    ),
    (
        "ahdsr",
        &[ATTACK, HOLD, DECAY, SUSTAIN, RELEASE],
        "Envelope: times from 0 to 86400 seconds, sustain from 0 to 1.",
    ),
    (
        "random",
        &[MIN, MAX, RATE, SEED],
        "Random: rate from 0 to 1000 Hz, where 0 keeps one value; min and max within -16 to 16.",
    ),
    (
        "sidechain",
        &[KEY_BUS, ATTACK, RELEASE, FLOOR, CEILING, MIN, MAX, INVERT],
        "Sidechain: times from 0 to 86400 seconds, floor from -120 dB up to the ceiling, ceiling up to 24 dB, min and max within -16 to 16.",
    ),
];

pub(super) const WAVEFORMS: [(&str, AudioLfoWaveform); 4] = [
    ("sine", AudioLfoWaveform::Sine),
    ("triangle", AudioLfoWaveform::Triangle),
    ("saw", AudioLfoWaveform::Saw),
    ("square", AudioLfoWaveform::Square),
];

pub(super) const COMBINATIONS: [(&str, AudioModulationCombination); 3] = [
    ("multiply", AudioModulationCombination::Multiply),
    ("add", AudioModulationCombination::Add),
    ("replace", AudioModulationCombination::Replace),
];

/// A send level target's tap.
pub(super) const TAPS: [(&str, AudioSendTap); 2] = [
    ("pre_fader", AudioSendTap::PreFader),
    ("post_fader", AudioSendTap::PostFader),
];

/// The implicit root every project has, which the mixer settings do not list.
pub(super) const MASTER_ID: AudioBusId = AudioBusId::MASTER;

/// The name a table gives `value`.
pub(super) fn name_of<T: PartialEq + Copy>(table: &[(&'static str, T)], value: T) -> &'static str {
    table
        .iter()
        .find(|(_, known)| *known == value)
        .map_or("", |(name, _)| name)
}

/// The value of the name `text`, or a reason that lists the names.
pub(super) fn named<T: Copy>(table: &[(&str, T)], what: &str, text: &str) -> Result<T, String> {
    let text = text.trim();
    table
        .iter()
        .find(|(name, _)| *name == text)
        .map(|(_, value)| *value)
        .ok_or_else(|| {
            let names: Vec<&str> = table.iter().map(|(name, _)| *name).collect();
            format!("'{text}' is not {what}: use {}.", names.join(", "))
        })
}

pub(super) fn bus_text(bus: AudioBusId, buses: &[AudioBusEntry]) -> String {
    if bus == MASTER_ID {
        return MASTER_BUS.to_string();
    }
    buses
        .iter()
        .find(|known| known.id == bus.raw())
        .map_or_else(|| bus.raw().to_string(), |known| known.name.clone())
}

/// A bus by name, or by number for one the project does not declare yet.
fn parse_bus(text: &str, buses: &[AudioBusEntry]) -> Result<AudioBusId, String> {
    let text = text.trim();
    if text == MASTER_BUS {
        return Ok(MASTER_ID);
    }
    if let Some(known) = buses.iter().find(|known| known.name == text) {
        return Ok(AudioBusId::from_raw(known.id));
    }
    text.parse()
        .map(AudioBusId::from_raw)
        .map_err(|_| format!("There is no bus '{text}' in {MIXER_SETTINGS_PATH}."))
}

/// A target as the panel's field spells it.
pub(super) fn target_text(target: &AudioModulationTarget, buses: &[AudioBusEntry]) -> String {
    match *target {
        AudioModulationTarget::Volume => "volume".into(),
        AudioModulationTarget::PlaybackRate => "playback_rate".into(),
        AudioModulationTarget::Pan => "pan".into(),
        AudioModulationTarget::Transposition { amount } => format!("transposition {amount}"),
        AudioModulationTarget::EffectParameter {
            slot,
            parameter,
            amount,
        } => format!(
            "effect_param {slot} {} {} {amount}",
            acacia_audio_effects::engine::effect_name(parameter.kind()),
            parameter_text(parameter)
        ),
        AudioModulationTarget::SendLevel { bus, tap } => {
            format!("send_level {} {}", bus_text(bus, buses), name_of(&TAPS, tap))
        }
        _ => String::new(),
    }
}

/// The target the panel's field spells.
pub(super) fn parse_target(text: &str, buses: &[AudioBusEntry]) -> Result<AudioModulationTarget, String> {
    let words: Vec<&str> = text.split_whitespace().collect();
    match words.as_slice() {
        ["volume"] => Ok(AudioModulationTarget::Volume),
        ["playback_rate"] => Ok(AudioModulationTarget::PlaybackRate),
        ["pan"] => Ok(AudioModulationTarget::Pan),
        ["transposition", amount] => Ok(AudioModulationTarget::Transposition {
            amount: number("Amount", amount)?,
        }),
        ["effect_param", slot, kind, parameter, amount] => Ok(AudioModulationTarget::EffectParameter {
            slot: number("Slot", slot)?,
            parameter: parse_parameter(effect_kind(kind)?, parameter)?,
            amount: number("Amount", amount)?,
        }),
        ["send_level", bus @ .., tap] if !bus.is_empty() => Ok(AudioModulationTarget::SendLevel {
            bus: parse_bus(&bus.join(" "), buses)?,
            tap: named(&TAPS, "a send tap", tap)?,
        }),
        _ => Err(format!(
            "'{}' is not a target: use volume, playback_rate, pan, transposition <amount>, effect_param <slot> <effect> <parameter> <amount> or send_level <bus> <tap>.",
            text.trim()
        )),
    }
}

/// A parameter by name, or by its place for one of a custom effect.
fn parameter_text(parameter: AudioEffectParameterId) -> String {
    acacia_audio_effects::engine::effect_params(parameter.kind())
        .get(parameter.index())
        .map_or_else(|| parameter.index().to_string(), |known| known.name.to_string())
}

fn parse_parameter(kind: AudioEffectKind, text: &str) -> Result<AudioEffectParameterId, String> {
    let known = acacia_audio_effects::engine::effect_params(kind);
    let index = if kind == AudioEffectKind::Custom {
        number("Parameter", text)?
    } else {
        known
            .iter()
            .position(|parameter| parameter.name == text)
            .ok_or_else(|| {
                let names: Vec<&str> = known.iter().map(|parameter| parameter.name.as_ref()).collect();
                format!("'{text}' is not a parameter of it: use {}.", names.join(", "))
            })?
    };
    Ok(acacia_audio_effects::engine::effect_parameter(kind, index))
}

fn effect_kind(text: &str) -> Result<AudioEffectKind, String> {
    AudioEffectKind::ALL
        .iter()
        .copied()
        .find(|kind| acacia_audio_effects::engine::effect_name(*kind) == text)
        .ok_or_else(|| {
            let names: Vec<&str> = AudioEffectKind::ALL
                .iter()
                .map(|kind| acacia_audio_effects::engine::effect_name(*kind))
                .collect();
            format!("'{text}' is not an effect: use {}.", names.join(", "))
        })
}

/// One modulator as the panel's fields hold it: text, until it is set.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct ModulatorForm {
    pub(super) target: String,
    pub(super) combination: String,
    pub(super) source: String,
    /// Each setting by its element. A source reads the ones it takes, and the
    /// others wait in case the source changes back.
    pub(super) settings: BTreeMap<&'static str, String>,
}

impl ModulatorForm {
    pub(super) fn fresh() -> Self {
        Self {
            target: "volume".into(),
            combination: "multiply".into(),
            source: "lfo".into(),
            settings: SETTINGS.iter().map(|(id, text)| (*id, text.to_string())).collect(),
        }
    }

    pub(super) fn of(modulator: &AudioModulator, buses: &[AudioBusEntry]) -> Self {
        let (source, settings): (&str, Vec<(&'static str, String)>) = match *modulator {
            AudioModulator::Lfo {
                waveform,
                frequency_hz,
                phase,
                min,
                max,
                ..
            } => (
                "lfo",
                vec![
                    (WAVEFORM, name_of(&WAVEFORMS, waveform).to_string()),
                    (FREQUENCY, frequency_hz.to_string()),
                    (PHASE, phase.to_string()),
                    (MIN, min.to_string()),
                    (MAX, max.to_string()),
                ],
            ),
            AudioModulator::Ahdsr {
                attack_seconds: attack,
                hold_seconds: hold,
                decay_seconds: decay,
                sustain,
                release_seconds: release,
                ..
            } => (
                "ahdsr",
                vec![
                    (ATTACK, attack.to_string()),
                    (HOLD, hold.to_string()),
                    (DECAY, decay.to_string()),
                    (SUSTAIN, sustain.to_string()),
                    (RELEASE, release.to_string()),
                ],
            ),
            AudioModulator::Random {
                min,
                max,
                rate_hz,
                seed,
                ..
            } => (
                "random",
                vec![
                    (MIN, min.to_string()),
                    (MAX, max.to_string()),
                    (RATE, rate_hz.to_string()),
                    (SEED, seed.to_string()),
                ],
            ),
            AudioModulator::Sidechain {
                key_bus,
                floor_db,
                ceiling_db,
                attack_seconds: attack,
                release_seconds: release,
                min,
                max,
                inverted,
                ..
            } => (
                "sidechain",
                vec![
                    (KEY_BUS, bus_text(key_bus, buses)),
                    (ATTACK, attack.to_string()),
                    (RELEASE, release.to_string()),
                    (FLOOR, floor_db.to_string()),
                    (CEILING, ceiling_db.to_string()),
                    (MIN, min.to_string()),
                    (MAX, max.to_string()),
                    (INVERT, inverted.to_string()),
                ],
            ),
            _ => ("", Vec::new()),
        };
        let mut form = Self::fresh();
        form.target = target_text(&modulator.target(), buses);
        form.combination = name_of(&COMBINATIONS, modulator.combination()).to_string();
        form.source = source.to_string();
        form.settings.extend(settings);
        form
    }

    pub(super) fn text(&self, id: &str) -> &str {
        self.settings.get(id).map_or("", String::as_str)
    }

    /// The modulator the source and its settings describe, moving `target` and
    /// multiplying it until the combination is read.
    fn read_source(&self, buses: &[AudioBusEntry], target: AudioModulationTarget) -> Result<AudioModulator, String> {
        let combination = AudioModulationCombination::Multiply;
        match self.source.trim() {
            "lfo" => Ok(AudioModulator::Lfo {
                waveform: named(&WAVEFORMS, "a waveform", self.text(WAVEFORM))?,
                frequency_hz: number("Frequency", self.text(FREQUENCY))?,
                min: number("Minimum", self.text(MIN))?,
                max: number("Maximum", self.text(MAX))?,
                phase: number("Phase", self.text(PHASE))?,
                target,
                combination,
            }),
            "ahdsr" => Ok(AudioModulator::Ahdsr {
                attack_seconds: number("Attack", self.text(ATTACK))?,
                hold_seconds: number("Hold", self.text(HOLD))?,
                decay_seconds: number("Decay", self.text(DECAY))?,
                sustain: number("Sustain", self.text(SUSTAIN))?,
                release_seconds: number("Release", self.text(RELEASE))?,
                target,
                combination,
            }),
            "random" => {
                let seed: u64 = number("Seed", self.text(SEED))?;
                // A document holds integers as an i64.
                if i64::try_from(seed).is_err() {
                    return Err(format!("Seed {seed} is above {}.", i64::MAX));
                }
                Ok(AudioModulator::Random {
                    min: number("Minimum", self.text(MIN))?,
                    max: number("Maximum", self.text(MAX))?,
                    rate_hz: number("Rate", self.text(RATE))?,
                    seed,
                    target,
                    combination,
                })
            }
            "sidechain" => Ok(AudioModulator::Sidechain {
                key_bus: parse_bus(self.text(KEY_BUS), buses)?,
                attack_seconds: number("Attack", self.text(ATTACK))?,
                release_seconds: number("Release", self.text(RELEASE))?,
                floor_db: number("Floor", self.text(FLOOR))?,
                ceiling_db: number("Ceiling", self.text(CEILING))?,
                min: number("Minimum", self.text(MIN))?,
                max: number("Maximum", self.text(MAX))?,
                inverted: self
                    .text(INVERT)
                    .trim()
                    .parse()
                    .map_err(|_| format!("Invert '{}' is neither true nor false.", self.text(INVERT)))?,
                target,
                combination,
            }),
            other => Err(format!(
                "'{other}' is not a source: use lfo, ahdsr, random or sidechain."
            )),
        }
    }

    /// The modulator these fields describe, held to what the runtime accepts.
    pub(super) fn modulator(&self, buses: &[AudioBusEntry]) -> Result<AudioModulator, String> {
        let target = parse_target(&self.target, buses)?;
        let modulator = self.read_source(buses, target)?.with_combination(named(
            &COMBINATIONS,
            "a combination",
            &self.combination,
        )?);
        modulator.validate().map_err(|error| error.to_string())?;
        Ok(modulator)
    }

    /// The limits of what the fields hold, and the parameters of a named effect.
    pub(super) fn limits(&self) -> String {
        let mut lines = vec![format!("At most {MAX_MODULATORS} modulators on an event.")];
        if let Some((_, _, limits)) = SOURCES.iter().find(|(name, ..)| *name == self.source.trim()) {
            lines.push(limits.to_string());
        }
        let words: Vec<&str> = self.target.split_whitespace().collect();
        if let ["effect_param", _, kind, ..] = words.as_slice()
            && let Ok(kind) = effect_kind(kind)
        {
            let parameters: Vec<String> = acacia_audio_effects::engine::effect_params(kind)
                .iter()
                .map(|parameter| parameter.name.to_string())
                .collect();
            lines.push(format!(
                "{}: {}",
                acacia_audio_effects::engine::effect_name(kind),
                parameters.join(", ")
            ));
        }
        lines.join("\n")
    }
}
