//! What can be played on the game, listed from what it reports. A control's key
//! is a word for the moment: it is matched against the newest report and any
//! handle in it is taken from there, so none is ever kept.

use acacia_audio::engine::RawId as _;
use acacia_audio::{
    AudioBusId, AudioEffect, AudioEffectParameterShape, AudioEffectParameterValue, AudioEventId, AudioFade,
    AudioHdrConfig, AudioInspection, AudioLiveEdit, AudioSendTap, AudioVcaId, AudioVoiceId,
};
use acacia_audio_mixer::config::db_to_linear;

use super::error::RemoteMixError;
use crate::live::views::mix_edit;
use acacia_audio_mixer_editor::mixer::parse_release_mode;

/// A fader's gain in decibels, to a thousandth: the file need not say more, and a
/// value played as text reads back as that text. Silence is the fader's floor.
pub fn gain_db(gain: f32) -> f32 {
    if gain <= 0.0 {
        return -80.0;
    }
    ((20.0 * gain.log10() * 1000.0).round() / 1000.0).max(-80.0)
}

/// One thing to play on the game.
#[derive(Clone, Debug)]
pub struct Control {
    pub key: String,
    /// What it reads now, or what it takes.
    pub now: String,
    what: What,
}

#[derive(Clone, Debug)]
enum What {
    Bus(AudioBusId),
    Vca(AudioVcaId),
    Send {
        source: AudioBusId,
        target: AudioBusId,
        tap: AudioSendTap,
    },
    Effect {
        handle: AudioEffect,
        index: usize,
        shape: AudioEffectParameterShape,
    },
    Window(AudioBusId),
    Output(String),
    EventParameter {
        event: AudioEventId,
        name: String,
    },
    Global(String),
    Voice(AudioVoiceId),
}

/// Every control the snapshot `mix` offers.
pub fn controls(mix: &AudioInspection) -> Vec<Control> {
    let mut list = Vec::new();
    let mut add = |key: String, now: String, what: What| list.push(Control { key, now, what });
    for bus in &mix.buses {
        add(
            format!("bus {}", bus.path),
            format!("{} dB", gain_db(bus.volume)),
            What::Bus(bus.id),
        );
        add(
            format!("window {}", bus.path),
            "threshold_db ratio attack_seconds release_seconds release_mode, or off".to_owned(),
            What::Window(bus.id),
        );
        for send in &bus.sends {
            let target = mix.buses.iter().find(|held| held.id == send.bus);
            let Some(target) = target else { continue };
            add(
                format!("send {} > {} {:?}", bus.path, target.path, send.tap),
                send.level.to_string(),
                What::Send {
                    source: bus.id,
                    target: send.bus,
                    tap: send.tap,
                },
            );
        }
        for (position, effect) in bus.effects.iter().enumerate() {
            for (index, parameter) in effect.parameters.iter().enumerate() {
                let now = match parameter.value {
                    AudioEffectParameterValue::Float(value) => value.to_string(),
                    AudioEffectParameterValue::Integer(value) => value.to_string(),
                    AudioEffectParameterValue::Boolean(value) => u8::from(value).to_string(),
                    _ => continue,
                };
                add(
                    format!("effect {} {position} {}", bus.path, parameter.descriptor.name),
                    now,
                    What::Effect {
                        handle: effect.handle,
                        index,
                        shape: parameter.descriptor.shape.clone(),
                    },
                );
            }
        }
    }
    for vca in &mix.vcas {
        add(
            format!("vca {}", vca.name),
            format!("{} dB", gain_db(vca.volume)),
            What::Vca(vca.id),
        );
    }
    if let Some(output) = &mix.output {
        for row in &output.secondaries {
            add(
                format!("output {}", row.name),
                format!("{} dB", row.volume_db),
                What::Output(row.name.clone()),
            );
        }
    }
    if let Some(events) = &mix.events {
        for instance in &events.instances {
            for parameter in &instance.parameters {
                let name = &parameter.definition.name;
                add(
                    format!("event {} {} {name}", instance.name, instance.id.raw()),
                    parameter.value.to_string(),
                    What::EventParameter {
                        event: instance.id,
                        name: name.clone(),
                    },
                );
            }
        }
        for global in &events.globals {
            let name = &global.definition.name;
            add(
                format!("global {name}"),
                global.value.to_string(),
                What::Global(name.clone()),
            );
        }
    }
    for voice in &mix.voices {
        add(
            format!("voice {}", voice.id.raw()),
            format!("{} (this run only)", voice.volume),
            What::Voice(voice.id),
        );
    }
    list
}

fn parsed<T: std::str::FromStr>(text: &str) -> Result<T, RemoteMixError> {
    text.trim().parse().map_err(|_| RemoteMixError::InvalidControlValue {
        value: text.trim().to_owned(),
    })
}

fn window_edit(bus: AudioBusId, text: &str) -> Result<AudioLiveEdit, RemoteMixError> {
    let words: Vec<&str> = text.split_whitespace().collect();
    let window = match words.as_slice() {
        ["off"] => None,
        [threshold_db, ratio, attack_seconds, release_seconds, release_mode] => Some(
            AudioHdrConfig::default()
                .with_threshold_db(parsed(threshold_db)?)
                .with_ratio(parsed(ratio)?)
                .with_attack_seconds(parsed(attack_seconds)?)
                .with_release_seconds(parsed(release_seconds)?)
                .with_release_mode(parse_release_mode(release_mode)?),
        ),
        _ => return Err(RemoteMixError::InvalidWindowSpec),
    };
    Ok(mix_edit(serde_json::json!({
        "operation": "bus_hdr",
        "bus": bus,
        "config": window
    }))?)
}

impl Control {
    /// The edit that plays `value` on this control.
    pub fn edit(&self, value: &str) -> Result<AudioLiveEdit, RemoteMixError> {
        match &self.what {
            What::Bus(bus) => Ok(AudioLiveEdit::BusVolume {
                bus: *bus,
                volume: db_to_linear(parsed(value)?),
                fade: AudioFade::IMMEDIATE,
            }),
            What::Vca(vca) => Ok(AudioLiveEdit::VcaVolume {
                vca: *vca,
                volume: db_to_linear(parsed(value)?),
                fade: AudioFade::IMMEDIATE,
            }),
            What::Send { source, target, tap } => Ok(AudioLiveEdit::BusSend {
                source: *source,
                target: *target,
                level: parsed(value)?,
                tap: *tap,
            }),
            What::Effect { handle, index, shape } => Ok(AudioLiveEdit::EffectParameter {
                effect: *handle,
                index: *index,
                value: match shape {
                    AudioEffectParameterShape::Float { .. } => AudioEffectParameterValue::Float(parsed(value)?),
                    AudioEffectParameterShape::Integer { .. } => AudioEffectParameterValue::Integer(parsed(value)?),
                    AudioEffectParameterShape::Boolean { .. } => {
                        AudioEffectParameterValue::Boolean(value.trim() == "1")
                    }
                    _ => return Err(RemoteMixError::UnsupportedDataControl),
                },
            }),
            What::Window(bus) => window_edit(*bus, value),
            What::Output(name) => Ok(serde_json::from_value(serde_json::json!({
                "operation": "output",
                "edit": {
                    "operation": "secondary_volume",
                    "name": name,
                    "volume_db": parsed::<f32>(value)?,
                },
            }))?),
            What::EventParameter { event, name } => Ok(AudioLiveEdit::EventParameter {
                event: *event,
                name: name.clone(),
                value: parsed(value)?,
            }),
            What::Global(name) => Ok(AudioLiveEdit::GlobalParameter {
                name: name.clone(),
                value: parsed(value)?,
            }),
            What::Voice(voice) => Ok(AudioLiveEdit::VoiceVolume {
                voice: *voice,
                volume: parsed(value)?,
                fade: AudioFade::IMMEDIATE,
            }),
        }
    }
}
