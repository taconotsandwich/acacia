//! Effect racks in the mixer's file: what each effect's descriptors offer, and
//! the chain edits, planned as field edits like every mixer command.
//!
//! A chain is read raw, so an effect or a key this editor does not know is shown
//! and stays as written. Bypass has no key in the file: it acts on the game.

use acacia_audio::{
    AudioEffectConfig, AudioEffectKind, AudioEffectParameterInfo, AudioEffectParameterShape, AudioEffectParameterValue,
};
use acacia_audio_mixer::event::automation::MASTER_BUS;

use acacia_audio_session_editor::document::FieldEdit;

use super::bus_bindings::refuse_bound_slots;
use super::error::MixerPlanError;
use super::plans::{bus_index, checked};
use acacia_audio_session_editor::catalog::load_mixer;

/// Every effect a rack can add. `Custom` names a processor, which has no key.
pub fn effect_kinds() -> impl Iterator<Item = AudioEffectKind> {
    AudioEffectKind::ALL
        .iter()
        .copied()
        .filter(|kind| *kind != AudioEffectKind::Custom)
}

/// The effect called `name` in a file.
pub fn effect_kind(name: &str) -> Result<AudioEffectKind, MixerPlanError> {
    effect_kinds()
        .find(|kind| acacia_audio_effects::engine::effect_name(*kind) == name)
        .ok_or_else(|| MixerPlanError::UnknownEffectKind { name: name.to_owned() })
}

/// The names [`effect_kind`] takes.
pub fn kinds_text() -> String {
    effect_kinds()
        .map(acacia_audio_effects::engine::effect_name)
        .collect::<Vec<_>>()
        .join(", ")
}

/// Where the value of a descriptor sits in an effect's table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ParamPlace {
    Key(String),
    Band(usize, String),
    TopBand(String),
    /// A live control the file has no key for.
    NotStored,
}

/// Where `kind` keeps the descriptor `name`.
pub fn param_place(kind: AudioEffectKind, name: &str) -> ParamPlace {
    if kind != AudioEffectKind::MultibandDynamics {
        return ParamPlace::Key(name.to_string());
    }
    match name {
        "low_crossover_hz" | "high_crossover_hz" | "lookahead_ms" | "top_crossover_hz" => {
            ParamPlace::Key(name.to_string())
        }
        "top_mix" => ParamPlace::NotStored,
        _ => {
            for (index, prefix) in ["low_", "mid_", "high_"].into_iter().enumerate() {
                if let Some(key) = name.strip_prefix(prefix) {
                    return ParamPlace::Band(index, key.to_string());
                }
            }
            match name.strip_prefix("top_") {
                Some(key) => ParamPlace::TopBand(key.to_string()),
                None => ParamPlace::Key(name.to_string()),
            }
        }
    }
}

/// The descriptor `name` of `kind`.
pub(super) fn descriptor(
    kind: AudioEffectKind,
    name: &str,
) -> Result<&'static AudioEffectParameterInfo, MixerPlanError> {
    acacia_audio_effects::engine::effect_params(kind)
        .iter()
        .find(|param| param.name == name)
        .ok_or_else(|| {
            let available = acacia_audio_effects::engine::effect_params(kind)
                .iter()
                .map(|param| param.name.as_ref())
                .collect::<Vec<_>>()
                .join(", ");
            MixerPlanError::MissingParameter {
                kind: acacia_audio_effects::engine::effect_name(kind),
                name: name.to_owned(),
                available,
            }
        })
}

/// `value` as the parameter `param` takes it, when its range allows it.
pub(super) fn parameter_value(
    param: &AudioEffectParameterInfo,
    value: f64,
) -> Result<AudioEffectParameterValue<'static>, MixerPlanError> {
    let name = &param.name;
    let outside = |min: String, max: String| MixerPlanError::ParameterOutOfRange {
        name: name.to_string(),
        min,
        max,
        value,
    };
    match &param.shape {
        AudioEffectParameterShape::Float { min, max, .. } => {
            let number = value as f32;
            if !(*min..=*max).contains(&number) {
                return Err(outside(min.to_string(), max.to_string()));
            }
            Ok(AudioEffectParameterValue::Float(number))
        }
        AudioEffectParameterShape::Integer { min, max, .. } => {
            let number = value as i32;
            if f64::from(number) != value || !(*min..=*max).contains(&number) {
                return Err(outside(min.to_string(), max.to_string()));
            }
            Ok(AudioEffectParameterValue::Integer(number))
        }
        AudioEffectParameterShape::Boolean { .. } => {
            if value == 0.0 || value == 1.0 {
                Ok(AudioEffectParameterValue::Boolean(value == 1.0))
            } else {
                Err(MixerPlanError::InvalidBooleanParameter {
                    name: name.to_string(),
                    value,
                })
            }
        }
        AudioEffectParameterShape::Data { .. } => {
            Err(MixerPlanError::DataParameterUnsupported { name: name.to_string() })
        }
    }
}

/// One descriptor's control range, for the page.
pub(super) fn descriptor_text(param: &AudioEffectParameterInfo) -> String {
    let name = &param.name;
    match &param.shape {
        AudioEffectParameterShape::Float { min, max, default } => {
            format!("{name}: {min} to {max}, default {default}")
        }
        AudioEffectParameterShape::Integer { min, max, default } => {
            format!("{name}: whole {min} to {max}, default {default}")
        }
        AudioEffectParameterShape::Boolean { default } => format!("{name}: 1 or 0, default {default}"),
        AudioEffectParameterShape::Data { max_bytes, .. } => format!("{name}: data up to {max_bytes} bytes"),
    }
}

/// The controls `kind` offers, for the page.
pub fn descriptors_text(kind: AudioEffectKind) -> String {
    if kind == AudioEffectKind::ConvolutionReverb && acacia_audio_effects::engine::effect_params(kind).is_empty() {
        return "ConvolutionReverb is not built into this editor.".to_string();
    }
    let mut lines = vec![format!("{}:", acacia_audio_effects::engine::effect_name(kind))];
    for param in acacia_audio_effects::engine::effect_params(kind) {
        let line = descriptor_text(param);
        lines.push(match param_place(kind, &param.name) {
            ParamPlace::NotStored => format!("  {line} (live only)"),
            _ => format!("  {line}"),
        });
    }
    lines.join("\n")
}

/// Whether the file's `key` means something to an effect of `kind`.
pub(super) fn holds_key(kind: AudioEffectKind, key: &str) -> bool {
    key == "type"
        || match kind {
            AudioEffectKind::MultibandDynamics => {
                matches!(
                    key,
                    "low_crossover_hz"
                        | "high_crossover_hz"
                        | "lookahead_ms"
                        | "top_crossover_hz"
                        | "bands"
                        | "top_band"
                        | "sidechain"
                )
            }
            AudioEffectKind::ConvolutionReverb => matches!(key, "ir" | "mix" | "gain_db"),
            _ => acacia_audio_effects::engine::effect_params(kind)
                .iter()
                .any(|param| param.name == key),
        }
}

/// An effect's table, one line, its unknown keys named as kept.
pub(super) fn effect_text(effect: &toml::Table) -> String {
    let values = |known: bool, kind: Option<AudioEffectKind>| {
        effect
            .iter()
            .filter(|(key, _)| key.as_str() != "type")
            .filter(|(key, _)| kind.is_some_and(|kind| holds_key(kind, key)) == known)
            .map(|(key, value)| format!("{key} = {value}"))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let Some(name) = effect.get("type").and_then(toml::Value::as_str) else {
        return format!("no type, kept as written: {}", values(false, None));
    };
    let Ok(kind) = effect_kind(name) else {
        let kept = values(false, None);
        return format!("{name}, not known to this editor, kept as written: {kept}");
    };
    let mut line = name.to_string();
    let known = values(true, Some(kind));
    if !known.is_empty() {
        line.push(' ');
        line.push_str(&known);
    }
    let kept = values(false, Some(kind));
    if !kept.is_empty() {
        line.push_str("; kept as written: ");
        line.push_str(&kept);
    }
    line
}

/// A chain as the file holds it.
#[derive(Clone, Debug, PartialEq)]
pub struct BusChain {
    /// The field path of the list, which `exists` says the file has.
    pub path: String,
    pub exists: bool,
    pub effects: Vec<toml::Table>,
}

impl BusChain {
    pub fn text(&self) -> String {
        if self.effects.is_empty() {
            return "No effects.".to_string();
        }
        self.effects
            .iter()
            .enumerate()
            .map(|(index, effect)| format!("{index}: {}", effect_text(effect)))
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn effect(&self, index: usize) -> Result<&toml::Table, MixerPlanError> {
        self.effects.get(index).ok_or(MixerPlanError::MissingEffect { index })
    }
}

/// The chain of `bus` in the file `text`.
pub fn bus_chain(text: &str, bus: &str) -> Result<BusChain, MixerPlanError> {
    let file: toml::Table = toml::from_str(text)?;
    let (path, owner) = if bus == MASTER_BUS {
        let master = file
            .get("master")
            .and_then(toml::Value::as_table)
            .ok_or(MixerPlanError::NoMasterDeclared {
                action: "edit its effects",
            })?;
        ("master.effects".to_string(), master)
    } else {
        let buses = file
            .get("buses")
            .and_then(toml::Value::as_array)
            .ok_or(MixerPlanError::NoBusesDeclared)?;
        let index = buses
            .iter()
            .position(|declared| declared.get("name").and_then(toml::Value::as_str) == Some(bus))
            .ok_or_else(|| MixerPlanError::MissingBus { bus: bus.to_owned() })?;
        let owner = buses[index]
            .as_table()
            .ok_or_else(|| MixerPlanError::BusNotTable { bus: bus.to_owned() })?;
        (format!("buses[{index}].effects"), owner)
    };
    let list = owner.get("effects").and_then(toml::Value::as_array);
    let effects = list
        .into_iter()
        .flatten()
        .filter_map(|effect| effect.as_table().cloned())
        .collect();
    Ok(BusChain {
        path,
        exists: list.is_some(),
        effects,
    })
}

/// Check the mixer with `change` made to the chain of `bus`. A file the runtime
/// cannot read yet has nothing to check against, and keeps what it holds.
fn check_chain(text: &str, bus: &str, change: impl FnOnce(&mut Vec<AudioEffectConfig>)) -> Result<(), MixerPlanError> {
    let Ok(mut config) = load_mixer(text) else {
        return Ok(());
    };
    let chain = if bus == MASTER_BUS {
        &mut config.master.effects
    } else {
        let index = bus_index(&config, bus)?;
        &mut config.buses[index].effects
    };
    change(chain);
    checked(&config)
}

/// Append a `kind` effect to the chain of `bus`. `impulse` names the response a
/// convolution reverb needs, which is the one effect with no default for it.
pub fn plan_add_effect(text: &str, bus: &str, kind: &str, impulse: &str) -> Result<Vec<FieldEdit>, MixerPlanError> {
    let kind = effect_kind(kind)?;
    let chain = bus_chain(text, bus)?;
    let mut effect = toml::Table::new();
    effect.insert(
        "type".to_string(),
        acacia_audio_effects::engine::effect_name(kind).into(),
    );
    if !impulse.is_empty() {
        effect.insert("ir".to_string(), impulse.into());
    }
    let config: AudioEffectConfig =
        toml::Value::Table(effect)
            .try_into()
            .map_err(|source| MixerPlanError::EffectInitFailed {
                kind: acacia_audio_effects::engine::effect_name(kind),
                source,
            })?;
    check_chain(text, bus, |effects| effects.push(config))?;
    let path = &chain.path;
    let index = chain.effects.len();
    let mut edits = Vec::new();
    if !chain.exists {
        edits.push(FieldEdit::set(path, "[]"));
    }
    edits.push(FieldEdit::Add { path: path.clone() });
    edits.push(FieldEdit::set(
        format!("{path}[{index}].type"),
        acacia_audio_effects::engine::effect_name(kind),
    ));
    if !impulse.is_empty() {
        edits.push(FieldEdit::set(format!("{path}[{index}].ir"), impulse));
    }
    Ok(edits)
}

/// Take effect `index` out of the chain of `bus`.
pub fn plan_remove_effect(text: &str, bus: &str, index: usize) -> Result<Vec<FieldEdit>, MixerPlanError> {
    let chain = bus_chain(text, bus)?;
    chain.effect(index)?;
    refuse_bound_slots(text, bus, index..=usize::MAX)?;
    check_chain(text, bus, |effects| {
        effects.remove(index);
    })?;
    Ok(vec![FieldEdit::Remove {
        path: chain.path,
        index,
    }])
}

/// Move effect `index` of the chain of `bus` to position `to`.
pub fn plan_move_effect(text: &str, bus: &str, index: usize, to: usize) -> Result<Vec<FieldEdit>, MixerPlanError> {
    let chain = bus_chain(text, bus)?;
    chain.effect(index)?;
    chain.effect(to)?;
    refuse_bound_slots(text, bus, index.min(to)..=index.max(to))?;
    check_chain(text, bus, |effects| {
        let effect = effects.remove(index);
        effects.insert(to, effect);
    })?;
    Ok(vec![FieldEdit::Move {
        path: chain.path,
        index,
        to,
    }])
}

/// The kind of an authored effect, or why its values stay as they are.
pub(super) fn editable_kind(effect: &toml::Table, index: usize) -> Result<AudioEffectKind, MixerPlanError> {
    let name = effect.get("type").and_then(toml::Value::as_str).unwrap_or_default();
    effect_kind(name).map_err(|_| MixerPlanError::UnknownEditableEffect {
        index,
        name: name.to_owned(),
    })
}

/// Why `top_mix` has no key.
pub(super) const TOP_MIX_LIVE: &str =
    "top_mix is a live control: a written top band plays fully mixed in. Edit it on the game.";

/// Set the descriptor `name` of effect `index` of the chain of `bus`.
pub fn plan_set_parameter(
    text: &str,
    bus: &str,
    index: usize,
    name: &str,
    value: f64,
) -> Result<Vec<FieldEdit>, MixerPlanError> {
    let chain = bus_chain(text, bus)?;
    let effect = chain.effect(index)?;
    let kind = editable_kind(effect, index)?;
    parameter_value(descriptor(kind, name)?, value)?;
    let prefix = format!("{}[{index}]", chain.path);
    let mut edits = Vec::new();
    let path = match param_place(kind, name) {
        ParamPlace::Key(key) => format!("{prefix}.{key}"),
        ParamPlace::Band(band, key) => {
            let bands = format!("{prefix}.bands");
            if !effect.contains_key("bands") {
                edits.push(FieldEdit::set(&bands, "[]"));
                edits.extend((0..3).map(|_| FieldEdit::Add { path: bands.clone() }));
            }
            format!("{bands}[{band}].{key}")
        }
        ParamPlace::TopBand(key) => {
            let band = format!("{prefix}.top_band");
            if !effect.contains_key("top_band") {
                edits.push(FieldEdit::set(&band, "{}"));
            }
            format!("{band}.{key}")
        }
        ParamPlace::NotStored => return Err(MixerPlanError::LiveOnlyParameter { message: TOP_MIX_LIVE }),
    };
    edits.push(FieldEdit::set(path, value.to_string()));
    Ok(edits)
}
