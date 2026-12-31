//! What the project holds at a target, and the edits that change it, reusing the
//! plans the mixer's own pages make. Each reads the file as it stands now.

use acacia_audio::{AudioEventDefinition, AudioEventParameterInfo, ParameterKind};
use acacia_audio_mixer::event::automation::MASTER_BUS;

use acacia_audio_mixer_editor::mixer::{
    ParamPlace, SendChoice, bus_chain, param_place, plan_add_send, plan_remove_window, plan_set_binding_parameter,
    plan_set_parameter, plan_set_send, plan_set_vca_volume, plan_set_volume, plan_set_window, window_of,
};
use acacia_audio_session_editor::catalog::load_mixer;
use acacia_audio_session_editor::document::FieldEdit;

use super::error::RemoteMixError;
use super::mapping::{RemoteTarget, RemoteValue, number};

/// What `text`, the file of `target`, holds there. `None` means it has no value
/// of its own there yet; an error means the place itself is gone.
pub fn authored(target: &RemoteTarget, text: &str) -> Result<Option<RemoteValue>, RemoteMixError> {
    let held = |value: f32| Ok(Some(RemoteValue::Number(number(value))));
    match target {
        RemoteTarget::BusVolume { bus } => {
            let config = load_mixer(text)?;
            if bus == MASTER_BUS {
                return held(config.master.volume_db);
            }
            let declared = config.buses.iter().find(|held| held.name == *bus);
            let declared = declared.ok_or_else(|| RemoteMixError::MissingBus { bus: bus.clone() })?;
            held(declared.volume_db)
        }
        RemoteTarget::VcaVolume { vca } => {
            let config = load_mixer(text)?;
            let declared = config.vcas.iter().find(|held| held.name == *vca);
            let declared = declared.ok_or_else(|| RemoteMixError::MissingVca { vca: vca.clone() })?;
            held(declared.volume_db)
        }
        RemoteTarget::Send { source, target, tap } => {
            let config = load_mixer(text)?;
            Ok(config
                .sends
                .iter()
                .find(|send| send.source == *source && send.target == *target && send.tap == *tap)
                .map(|send| RemoteValue::Number(number(send.level))))
        }
        RemoteTarget::EffectParameter {
            bus,
            chain,
            position,
            name,
        } => effect_value(bus, chain, *position, name, text),
        RemoteTarget::BusWindow { bus } => {
            let window = window_of(&load_mixer(text)?, bus)?;
            Ok(Some(RemoteValue::Window(window)))
        }
        RemoteTarget::SecondaryVolume { name } => {
            let config = load_mixer(text)?;
            let row = config.secondary_outputs.iter().find(|row| row.name == *name);
            let row = row.ok_or_else(|| RemoteMixError::MissingSecondaryOutput { name: name.clone() })?;
            held(row.volume_db)
        }
        RemoteTarget::EventParameter { parameter, .. } => {
            let event: AudioEventDefinition = toml::from_str(text)?;
            let declared = event.parameters.iter().find(|held| held.name == *parameter);
            let declared = declared.ok_or_else(|| RemoteMixError::MissingEventParameter {
                parameter: parameter.clone(),
            })?;
            Ok(Some(RemoteValue::Number(match &declared.kind {
                ParameterKind::Continuous { default, .. } => number(*default),
                ParameterKind::Discrete { default, .. } => f64::from(*default),
                ParameterKind::Labeled { default, .. } => f64::from(*default),
            })))
        }
        RemoteTarget::GlobalParameter { name } => {
            let (_, default) = global_parameter(text, name)?;
            held(default)
        }
    }
}

fn effect_value(
    bus: &str,
    chain: &[acacia_audio::AudioEffectKind],
    position: usize,
    name: &str,
    text: &str,
) -> Result<Option<RemoteValue>, RemoteMixError> {
    let held = bus_chain(text, bus)?;
    let same_shape = held
        .effects
        .iter()
        .map(|effect| effect.get("type").and_then(toml::Value::as_str).unwrap_or(""))
        .eq(chain.iter().map(|kind| acacia_audio::engine::effect_name(*kind)));
    if !same_shape {
        return Err(RemoteMixError::ChainMismatch { bus: bus.to_owned() });
    }
    let effect = &held.effects[position];
    let value = match param_place(chain[position], name) {
        ParamPlace::Key(key) => effect.get(&key),
        ParamPlace::Band(band, key) => effect
            .get("bands")
            .and_then(|bands| bands.get(band))
            .and_then(|band| band.get(&key)),
        ParamPlace::TopBand(key) => effect.get("top_band").and_then(|band| band.get(&key)),
        ParamPlace::NotStored => return Err(RemoteMixError::UnstoredParameter { name: name.to_owned() }),
    };
    Ok(value.and_then(toml_number).map(RemoteValue::Number))
}

fn toml_number(value: &toml::Value) -> Option<f64> {
    match value {
        toml::Value::Float(value) => Some(*value),
        toml::Value::Integer(value) => Some(*value as f64),
        toml::Value::Boolean(value) => Some(f64::from(u8::from(*value))),
        _ => None,
    }
}

fn global_parameter(text: &str, name: &str) -> Result<(AudioEventParameterInfo, f32), RemoteMixError> {
    let config = load_mixer(text)?;
    let declared = config
        .bus_bindings
        .parameters
        .iter()
        .find(|held| held.name == name)
        .ok_or_else(|| RemoteMixError::MissingGlobalParameter { name: name.to_owned() })?;
    let ParameterKind::Continuous { default, .. } = declared.kind else {
        return Err(RemoteMixError::NonContinuousParameter { name: name.to_owned() });
    };
    Ok((declared.clone(), default))
}

/// The edits that put `value` at `target` in the mixer file `text`.
pub(super) fn plan_mixer(target: &RemoteTarget, value: &RemoteValue, text: &str) -> Result<Vec<FieldEdit>, String> {
    let number = match value {
        RemoteValue::Number(number) => *number,
        RemoteValue::Window(window) => {
            let RemoteTarget::BusWindow { bus } = target else {
                return Err(format!("{} holds no window.", target.text()));
            };
            return match window {
                Some(window) => plan_set_window(text, bus, window).map_err(|error| error.to_string()),
                None => plan_remove_window(text, bus).map_err(|error| error.to_string()),
            };
        }
    };
    match target {
        RemoteTarget::BusVolume { bus } => plan_set_volume(text, bus, number as f32).map_err(|error| error.to_string()),
        RemoteTarget::VcaVolume { vca } => {
            plan_set_vca_volume(text, vca, number as f32).map_err(|error| error.to_string())
        }
        RemoteTarget::Send { source, target, tap } => {
            let config = load_mixer(text).map_err(|error| error.to_string())?;
            let choice = SendChoice {
                source: source.clone(),
                target: target.clone(),
                level: number as f32,
                tap: *tap,
            };
            let row = config
                .sends
                .iter()
                .position(|send| send.source == *source && send.target == *target && send.tap == *tap);
            match row {
                Some(index) => plan_set_send(text, index, &choice).map_err(|error| error.to_string()),
                None => plan_add_send(text, &choice).map_err(|error| error.to_string()),
            }
        }
        RemoteTarget::EffectParameter {
            bus, position, name, ..
        } => plan_set_parameter(text, bus, *position, name, number).map_err(|error| error.to_string()),
        RemoteTarget::SecondaryVolume { name } => {
            let config = load_mixer(text).map_err(|error| error.to_string())?;
            let index = config
                .secondary_outputs
                .iter()
                .position(|row| row.name == *name)
                .ok_or_else(|| format!("The mixer has no output '{name}'."))?;
            Ok(vec![FieldEdit::set(
                format!("secondary_outputs[{index}].volume_db"),
                number.to_string(),
            )])
        }
        RemoteTarget::GlobalParameter { name } => {
            let (declared, _) = global_parameter(text, name).map_err(|error| error.to_string())?;
            let ParameterKind::Continuous { min, max, .. } = declared.kind else {
                return Err(format!("Parameter '{name}' is not continuous."));
            };
            plan_set_binding_parameter(
                text,
                &AudioEventParameterInfo {
                    kind: ParameterKind::Continuous {
                        min,
                        max,
                        default: number as f32,
                    },
                    ..declared
                },
            )
            .map_err(|error| error.to_string())
        }
        RemoteTarget::BusWindow { .. } | RemoteTarget::EventParameter { .. } => {
            Err(format!("{} is not a number in the mixer.", target.text()))
        }
    }
}

/// Put `value` in as the default of `parameter`.
pub(super) fn set_event_default(event: &mut AudioEventDefinition, parameter: &str, value: f64) {
    let Some(declared) = event.parameters.iter_mut().find(|held| held.name == parameter) else {
        return;
    };
    match &mut declared.kind {
        ParameterKind::Continuous { default, .. } => *default = value as f32,
        ParameterKind::Discrete { default, .. } => *default = value as i32,
        ParameterKind::Labeled { default, .. } => *default = value as u32,
    }
}
