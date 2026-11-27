//! The bus parameter bindings a mixer declares: game parameters that drive bus
//! state, and bus levels that feed parameters. A bus's state is shared by every
//! instance, so the table takes global parameters and nothing else.
//!
//! This page writes continuous parameters. A settings key has one number type,
//! which writes floats, and a discrete or labeled range reads integers, so those
//! are shown and stay as the file wrote them.

use acacia_audio_mixer::event::automation::MASTER_BUS;
use std::ops::RangeInclusive;

use acacia_audio::{
    AudioBusBindings, AudioBusMeter, AudioConfig, Automation, AutomationTarget, EnvelopeMode,
    EnvelopeOptions, ParameterDefinition, ParameterFlags, ParameterKind,
};
use acacia_audio_effects::CurveShape;

use acacia_audio_session_editor::document::FieldEdit;

use super::bus_bindings_view::target_text;
use super::plans::checked;
use super::rack::{bus_chain, editable_kind};
use acacia_audio_session_editor::catalog::load_mixer;

const SECTION: &str = "bus_bindings";

/// The flags a scope gives a parameter, or why a binding cannot read it.
pub fn parse_scope(text: &str) -> Result<ParameterFlags, String> {
    match text {
        "" | "global" => Ok(ParameterFlags::GLOBAL),
        "instance" | "owner" => Err(format!(
            "A bus binding must read a global parameter: bus state is shared by every \
             instance, so a parameter of each {text} has no one value to write."
        )),
        _ => Err(format!(
            "'{text}' is not a parameter scope: global, instance, or owner."
        )),
    }
}

/// A global continuous parameter, as a binding's curve reads it.
pub fn continuous_parameter(
    name: &str,
    scope: &str,
    min: f32,
    max: f32,
    default: f32,
) -> Result<ParameterDefinition, String> {
    if name.is_empty() {
        return Err("Name the parameter.".to_string());
    }
    Ok(ParameterDefinition {
        name: name.to_string(),
        kind: ParameterKind::Continuous { min, max, default },
        flags: parse_scope(scope)?,
    })
}

/// Edits that make room for one more element of `list`, and that element's path.
fn appended(text: &str, count: usize, list: &str) -> Result<(String, Vec<FieldEdit>), String> {
    let mut edits = Vec::new();
    let table = acacia_app::decode_authored_settings_table(text.as_bytes())?;
    if !table.contains_key(SECTION) {
        edits.push(FieldEdit::set(SECTION, "{}"));
    }
    let path = format!("{SECTION}.{list}");
    if count == 0 {
        edits.push(FieldEdit::set(path.clone(), "[]"));
    }
    edits.push(FieldEdit::Add { path: path.clone() });
    Ok((format!("{path}[{count}]"), edits))
}

/// Declare `parameter`, or give the one of that name its range.
pub fn plan_set_binding_parameter(
    text: &str,
    parameter: &ParameterDefinition,
) -> Result<Vec<FieldEdit>, String> {
    let ParameterKind::Continuous { min, max, default } = parameter.kind else {
        return Err("This page writes continuous parameters.".to_string());
    };
    let mut config = load_mixer(text)?;
    let table = &mut config.bus_bindings;
    let count = table.parameters.len();
    let existing = table
        .parameters
        .iter()
        .position(|declared| declared.name == parameter.name);
    let (path, mut edits) = match existing {
        Some(index) => {
            let declared = &mut table.parameters[index];
            if !matches!(declared.kind, ParameterKind::Continuous { .. }) {
                return Err(format!(
                    "Parameter '{}' is not continuous, so it stays as the file wrote it.",
                    parameter.name
                ));
            }
            declared.kind = parameter.kind.clone();
            (format!("{SECTION}.parameters[{index}]"), Vec::new())
        }
        None => {
            table.parameters.push(parameter.clone());
            appended(text, count, "parameters")?
        }
    };
    checked(&config)?;
    if existing.is_none() {
        edits.extend([
            FieldEdit::set(format!("{path}.name"), &*parameter.name),
            FieldEdit::set(format!("{path}.flags"), "GLOBAL"),
            FieldEdit::set(format!("{path}.kind.type"), "continuous"),
        ]);
    }
    edits.extend([
        FieldEdit::set(format!("{path}.kind.min"), min.to_string()),
        FieldEdit::set(format!("{path}.kind.max"), max.to_string()),
        FieldEdit::set(format!("{path}.kind.default"), default.to_string()),
    ]);
    Ok(edits)
}

/// Remove the parameter `name`, which nothing may read any more.
pub fn plan_remove_binding_parameter(text: &str, name: &str) -> Result<Vec<FieldEdit>, String> {
    let mut config = load_mixer(text)?;
    let table = &mut config.bus_bindings;
    let index = table
        .parameters
        .iter()
        .position(|declared| declared.name == name)
        .ok_or_else(|| format!("The table declares no parameter '{name}'."))?;
    if let Some(binding) = table.bindings.iter().find(|b| b.parameter == name) {
        return Err(format!(
            "Parameter '{name}' still drives the {}.",
            target_text(&binding.target)
        ));
    }
    if let Some(meter) = table.meters.iter().find(|m| m.parameter == name) {
        return Err(format!(
            "Parameter '{name}' is still fed by the meter on '{}'.",
            meter.bus
        ));
    }
    table.parameters.remove(index);
    checked(&config)?;
    Ok(vec![FieldEdit::Remove {
        path: format!("{SECTION}.parameters"),
        index,
    }])
}

/// What a binding writes, from the kinds this page offers.
pub fn parse_target(
    kind: &str,
    bus: &str,
    target_bus: &str,
    slot: &str,
    index: &str,
) -> Result<AutomationTarget, String> {
    let bus = bus.to_string();
    let number = |what: &str, text: &str| {
        text.parse::<u8>()
            .map_err(|_| format!("'{text}' is not {what}."))
    };
    match kind {
        "volume" => Ok(AutomationTarget::BusVolume { bus }),
        "send" => Ok(AutomationTarget::BusSendLevel {
            bus,
            target_bus: target_bus.to_string(),
        }),
        "effect" => Ok(AutomationTarget::BusEffectParam {
            bus,
            slot: number("an effect position", slot)?,
            index: number("a parameter position", index)?,
        }),
        _ => Err(format!(
            "'{kind}' is not something a binding writes: volume, send, or effect."
        )),
    }
}

/// `0=0, 1=1`, parameter value then the value written.
pub fn parse_points(text: &str) -> Result<Vec<(f32, f32)>, String> {
    text.split(',')
        .map(str::trim)
        .filter(|point| !point.is_empty())
        .map(|point| {
            let bad = || format!("'{point}' is not parameter=value.");
            let (at, value) = point.split_once('=').ok_or_else(bad)?;
            Ok((
                at.trim().parse().map_err(|_| bad())?,
                value.trim().parse().map_err(|_| bad())?,
            ))
        })
        .collect()
}

pub fn parse_shape(text: &str) -> Result<CurveShape, String> {
    if text.is_empty() {
        return Ok(CurveShape::default());
    }
    serde_json::from_value(serde_json::Value::String(text.to_string())).map_err(|_| {
        format!("'{text}' is not a curve: linear, log, exponential, s_curve, or constant.")
    })
}

pub(super) fn shape_text(shape: CurveShape) -> Result<String, String> {
    match serde_json::to_value(shape).map_err(|error| error.to_string())? {
        serde_json::Value::String(text) => Ok(text),
        other => Err(format!("A curve wrote {other}.")),
    }
}

pub(super) fn knows_bus(config: &AudioConfig, bus: &str) -> bool {
    bus == MASTER_BUS || config.buses.iter().any(|declared| declared.name == bus)
}

/// Why the mixer in `text` cannot run `target`, if it cannot.
pub(super) fn target_problem(
    text: &str,
    config: &AudioConfig,
    target: &AutomationTarget,
) -> Option<String> {
    let unknown = |bus: &str| format!("The mixer declares no bus '{bus}'.");
    match target {
        AutomationTarget::BusVolume { bus } if !knows_bus(config, bus) => Some(unknown(bus)),
        AutomationTarget::BusSendLevel { bus, target_bus } => [bus, target_bus]
            .into_iter()
            .find(|name| !knows_bus(config, name))
            .map(|name| unknown(name)),
        AutomationTarget::BusEffectParam { bus, slot, index } => {
            if !knows_bus(config, bus) {
                return Some(unknown(bus));
            }
            effect_problem(text, bus, usize::from(*slot), usize::from(*index)).err()
        }
        _ => None,
    }
}

fn effect_problem(text: &str, bus: &str, slot: usize, index: usize) -> Result<(), String> {
    let chain = bus_chain(text, bus)?;
    let effect = chain
        .effects
        .get(slot)
        .ok_or_else(|| format!("Bus '{bus}' has no effect at position {slot}."))?;
    let kind = editable_kind(effect, slot)?;
    if index >= kind.params().len() {
        return Err(format!(
            "{} at position {slot} of '{bus}' has no parameter {index}.",
            kind.name()
        ));
    }
    Ok(())
}

fn target_edits(path: &str, target: &AutomationTarget) -> Vec<FieldEdit> {
    let at = |key: &str| format!("{path}.target.{key}");
    match target {
        AutomationTarget::BusVolume { bus } => vec![
            FieldEdit::set(at("bus_volume"), "{}"),
            FieldEdit::set(at("bus_volume.bus"), &**bus),
        ],
        AutomationTarget::BusSendLevel { bus, target_bus } => vec![
            FieldEdit::set(at("bus_send_level"), "{}"),
            FieldEdit::set(at("bus_send_level.bus"), &**bus),
            FieldEdit::set(at("bus_send_level.target_bus"), &**target_bus),
        ],
        AutomationTarget::BusEffectParam { bus, slot, index } => vec![
            FieldEdit::set(at("bus_effect_param"), "{}"),
            FieldEdit::set(at("bus_effect_param.bus"), &**bus),
            FieldEdit::set(at("bus_effect_param.slot"), slot.to_string()),
            FieldEdit::set(at("bus_effect_param.index"), index.to_string()),
        ],
        _ => Vec::new(),
    }
}

/// Add `binding`, or give the one on its target a new curve.
pub fn plan_set_binding(text: &str, binding: &Automation) -> Result<Vec<FieldEdit>, String> {
    let mut config = load_mixer(text)?;
    if let Some(problem) = target_problem(text, &config, &binding.target) {
        return Err(problem);
    }
    let bindings = &mut config.bus_bindings.bindings;
    let count = bindings.len();
    let existing = bindings.iter().position(|b| b.target == binding.target);
    match existing {
        Some(index) => bindings[index] = binding.clone(),
        None => bindings.push(binding.clone()),
    }
    checked(&config)?;
    let (path, mut edits) = match existing {
        Some(index) => {
            let path = format!("{SECTION}.bindings[{index}]");
            let edits = vec![FieldEdit::set(format!("{path}.points"), "[]")];
            (path, edits)
        }
        None => {
            let (path, mut edits) = appended(text, count, "bindings")?;
            edits.extend(target_edits(&path, &binding.target));
            (path, edits)
        }
    };
    edits.push(FieldEdit::set(
        format!("{path}.parameter"),
        &*binding.parameter,
    ));
    for (index, (at, value)) in binding.points().iter().enumerate() {
        edits.push(FieldEdit::Add {
            path: format!("{path}.points"),
        });
        edits.push(FieldEdit::set(
            format!("{path}.points[{index}]"),
            format!("{at}, {value}"),
        ));
    }
    if binding.shape == CurveShape::default() {
        if existing.is_some() {
            edits.push(FieldEdit::set(format!("{path}.shape"), ""));
        }
    } else {
        edits.push(FieldEdit::set(
            format!("{path}.shape"),
            shape_text(binding.shape)?,
        ));
    }
    Ok(edits)
}

pub fn plan_remove_binding(text: &str, index: usize) -> Result<Vec<FieldEdit>, String> {
    let mut config = load_mixer(text)?;
    if index >= config.bus_bindings.bindings.len() {
        return Err(format!("The table has no binding {index}."));
    }
    config.bus_bindings.bindings.remove(index);
    checked(&config)?;
    Ok(vec![FieldEdit::Remove {
        path: format!("{SECTION}.bindings"),
        index,
    }])
}

/// Feed `parameter` from the level of `bus`, which takes one meter.
pub fn plan_set_meter(
    text: &str,
    bus: &str,
    parameter: &str,
    attack_ms: f32,
    release_ms: f32,
) -> Result<Vec<FieldEdit>, String> {
    let mut config = load_mixer(text)?;
    if !knows_bus(&config, bus) {
        return Err(format!("The mixer declares no bus '{bus}'."));
    }
    let envelope = EnvelopeOptions {
        attack_ms,
        release_ms,
        ..Default::default()
    };
    let meter = AudioBusMeter {
        bus: bus.to_string(),
        parameter: parameter.to_string(),
        envelope,
    };
    let meters = &mut config.bus_bindings.meters;
    let count = meters.len();
    let existing = meters.iter().position(|declared| declared.bus == bus);
    match existing {
        Some(index) => meters[index] = meter,
        None => meters.push(meter),
    }
    checked(&config)?;
    let (path, mut edits) = match existing {
        Some(index) => (format!("{SECTION}.meters[{index}]"), Vec::new()),
        None => appended(text, count, "meters")?,
    };
    let mode = match envelope.mode {
        EnvelopeMode::Peak => "Peak",
        EnvelopeMode::Rms => "Rms",
    };
    edits.extend([
        FieldEdit::set(format!("{path}.bus"), bus),
        FieldEdit::set(format!("{path}.parameter"), parameter),
        FieldEdit::set(format!("{path}.envelope"), "{}"),
        FieldEdit::set(format!("{path}.envelope.attack_ms"), attack_ms.to_string()),
        FieldEdit::set(
            format!("{path}.envelope.release_ms"),
            release_ms.to_string(),
        ),
        FieldEdit::set(
            format!("{path}.envelope.hop_size"),
            envelope.hop_size.to_string(),
        ),
        FieldEdit::set(format!("{path}.envelope.mode"), mode),
    ]);
    Ok(edits)
}

pub fn plan_remove_meter(text: &str, index: usize) -> Result<Vec<FieldEdit>, String> {
    let mut config = load_mixer(text)?;
    if index >= config.bus_bindings.meters.len() {
        return Err(format!("The table has no meter {index}."));
    }
    config.bus_bindings.meters.remove(index);
    checked(&config)?;
    Ok(vec![FieldEdit::Remove {
        path: format!("{SECTION}.meters"),
        index,
    }])
}

/// What renaming `bus` to `name` changes in the table.
pub(super) fn rename_in_bindings(
    config: &mut AudioConfig,
    bus: &str,
    name: &str,
) -> Vec<FieldEdit> {
    let mut edits = Vec::new();
    let table = &mut config.bus_bindings;
    for (index, binding) in table.bindings.iter_mut().enumerate() {
        let path = format!("{SECTION}.bindings[{index}].target");
        match &mut binding.target {
            AutomationTarget::BusVolume { bus: named } if named == bus => {
                *named = name.to_string();
                edits.push(FieldEdit::set(format!("{path}.bus_volume.bus"), name));
            }
            AutomationTarget::BusSendLevel {
                bus: source,
                target_bus,
            } => {
                if source == bus {
                    *source = name.to_string();
                    edits.push(FieldEdit::set(format!("{path}.bus_send_level.bus"), name));
                }
                if target_bus == bus {
                    *target_bus = name.to_string();
                    edits.push(FieldEdit::set(
                        format!("{path}.bus_send_level.target_bus"),
                        name,
                    ));
                }
            }
            AutomationTarget::BusEffectParam { bus: named, .. } if named == bus => {
                *named = name.to_string();
                edits.push(FieldEdit::set(format!("{path}.bus_effect_param.bus"), name));
            }
            _ => {}
        }
    }
    for (index, meter) in table.meters.iter_mut().enumerate() {
        if meter.bus == bus {
            meter.bus = name.to_string();
            edits.push(FieldEdit::set(
                format!("{SECTION}.meters[{index}].bus"),
                name,
            ));
        }
    }
    edits
}

/// What in the table still names `bus`, each as a phrase.
pub(super) fn names_in_bindings(config: &AudioConfig, bus: &str) -> Vec<String> {
    let table = &config.bus_bindings;
    let binding = table.bindings.iter().filter_map(|binding| {
        let names = match &binding.target {
            AutomationTarget::BusVolume { bus: named }
            | AutomationTarget::BusEffectParam { bus: named, .. } => named == bus,
            AutomationTarget::BusSendLevel {
                bus: source,
                target_bus,
            } => source == bus || target_bus == bus,
            _ => false,
        };
        names.then(|| format!("a binding on the {}", target_text(&binding.target)))
    });
    let meter = table
        .meters
        .iter()
        .filter(|meter| meter.bus == bus)
        .map(|meter| format!("the meter feeding '{}'", meter.parameter));
    binding.chain(meter).collect()
}

/// Refuse moving the effects at `slots` of `bus` while a binding writes one: it
/// names an effect by position, and would come to write another. A rack works on
/// files whose effects the runtime does not know, so this reads the table alone.
pub(super) fn refuse_bound_slots(
    text: &str,
    bus: &str,
    slots: RangeInclusive<usize>,
) -> Result<(), String> {
    let file: toml::Table = toml::from_str(text).map_err(|error| error.to_string())?;
    let Some(section) = file.get(SECTION) else {
        return Ok(());
    };
    let table: AudioBusBindings = section
        .clone()
        .try_into()
        .map_err(|error: toml::de::Error| error.to_string())?;
    for binding in &table.bindings {
        if let AutomationTarget::BusEffectParam {
            bus: named, slot, ..
        } = &binding.target
            && named == bus
            && slots.contains(&usize::from(*slot))
        {
            return Err(format!(
                "A bus binding from '{}' writes effect {slot} of '{bus}', which this would \
                 move. Remove the binding first.",
                binding.parameter
            ));
        }
    }
    Ok(())
}
