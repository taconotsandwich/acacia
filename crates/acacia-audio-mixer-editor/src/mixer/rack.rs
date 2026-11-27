//! Effect racks in the mixer's file: what each effect's descriptors offer, and
//! the chain edits, planned as field edits like every mixer command.
//!
//! A chain is read raw, so an effect or a key this editor does not know is shown
//! and stays as written. Bypass has no key in the file: it acts on the game.

use acacia_audio::{DspEffectConfig, DspEffectKind, DspParam, DspParamKind, DspValue};
use acacia_audio_mixer::event::automation::MASTER_BUS;

use acacia_audio_session_editor::document::{FieldEdit, MIXER_SETTINGS_PATH};

use super::bus_bindings::refuse_bound_slots;
use super::plans::{bus_index, checked};
use acacia_audio_session_editor::catalog::load_mixer;

/// Every effect a rack can add. `Custom` names a processor, which has no key.
pub fn effect_kinds() -> impl Iterator<Item = DspEffectKind> {
    DspEffectKind::ALL
        .into_iter()
        .filter(|kind| *kind != DspEffectKind::Custom)
}

/// The effect called `name` in a file.
pub fn effect_kind(name: &str) -> Result<DspEffectKind, String> {
    effect_kinds()
        .find(|kind| kind.name() == name)
        .ok_or_else(|| format!("No effect is called '{name}'."))
}

/// The names [`effect_kind`] takes.
pub fn kinds_text() -> String {
    effect_kinds()
        .map(DspEffectKind::name)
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
pub fn param_place(kind: DspEffectKind, name: &str) -> ParamPlace {
    if kind != DspEffectKind::MultibandDynamics {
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
pub(super) fn descriptor(kind: DspEffectKind, name: &str) -> Result<&'static DspParam, String> {
    kind.params()
        .iter()
        .find(|param| param.name == name)
        .ok_or_else(|| {
            let names = kind
                .params()
                .iter()
                .map(|param| param.name.as_ref())
                .collect::<Vec<_>>()
                .join(", ");
            format!(
                "{} has no parameter '{name}'. It has: {names}.",
                kind.name()
            )
        })
}

/// `value` as the parameter `param` takes it, when its range allows it.
pub(super) fn parameter_value(param: &DspParam, value: f64) -> Result<DspValue<'static>, String> {
    let name = &param.name;
    let outside = |min: String, max: String| {
        format!("{name} runs from {min} to {max}, and {value} is outside it.")
    };
    match &param.kind {
        DspParamKind::Float { min, max, .. } => {
            let number = value as f32;
            if !(*min..=*max).contains(&number) {
                return Err(outside(min.to_string(), max.to_string()));
            }
            Ok(DspValue::Float(number))
        }
        DspParamKind::Integer { min, max, .. } => {
            let number = value as i32;
            if f64::from(number) != value || !(*min..=*max).contains(&number) {
                return Err(outside(min.to_string(), max.to_string()));
            }
            Ok(DspValue::Integer(number))
        }
        DspParamKind::Boolean { .. } => {
            if value == 0.0 || value == 1.0 {
                Ok(DspValue::Boolean(value == 1.0))
            } else {
                Err(format!("{name} is on or off: 1 or 0, not {value}."))
            }
        }
        DspParamKind::Data { .. } => Err(format!("{name} holds data no control here writes.")),
    }
}

/// One descriptor's control range, for the page.
pub(super) fn descriptor_text(param: &DspParam) -> String {
    let name = &param.name;
    match &param.kind {
        DspParamKind::Float { min, max, default } => {
            format!("{name}: {min} to {max}, default {default}")
        }
        DspParamKind::Integer { min, max, default } => {
            format!("{name}: whole {min} to {max}, default {default}")
        }
        DspParamKind::Boolean { default } => format!("{name}: 1 or 0, default {default}"),
        DspParamKind::Data { max_bytes, .. } => format!("{name}: data up to {max_bytes} bytes"),
    }
}

/// The controls `kind` offers, for the page.
pub fn descriptors_text(kind: DspEffectKind) -> String {
    if kind == DspEffectKind::ConvolutionReverb && kind.params().is_empty() {
        return "ConvolutionReverb is not built into this editor.".to_string();
    }
    let mut lines = vec![format!("{}:", kind.name())];
    for param in kind.params() {
        let line = descriptor_text(param);
        lines.push(match param_place(kind, &param.name) {
            ParamPlace::NotStored => format!("  {line} (live only)"),
            _ => format!("  {line}"),
        });
    }
    lines.join("\n")
}

/// Whether the file's `key` means something to an effect of `kind`.
pub(super) fn holds_key(kind: DspEffectKind, key: &str) -> bool {
    key == "type"
        || match kind {
            DspEffectKind::MultibandDynamics => {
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
            DspEffectKind::ConvolutionReverb => matches!(key, "ir" | "mix" | "gain_db"),
            _ => kind.params().iter().any(|param| param.name == key),
        }
}

/// An effect's table, one line, its unknown keys named as kept.
pub(super) fn effect_text(effect: &toml::Table) -> String {
    let values = |known: bool, kind: Option<DspEffectKind>| {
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

    fn effect(&self, index: usize) -> Result<&toml::Table, String> {
        self.effects
            .get(index)
            .ok_or_else(|| format!("This chain has no effect {index}."))
    }
}

/// The chain of `bus` in the file `text`.
pub fn bus_chain(text: &str, bus: &str) -> Result<BusChain, String> {
    let file: toml::Table = toml::from_str(text).map_err(|error| error.to_string())?;
    let (path, owner) = if bus == MASTER_BUS {
        let master = file
            .get("master")
            .and_then(toml::Value::as_table)
            .ok_or_else(|| {
                format!(
                    "{MIXER_SETTINGS_PATH} declares no [master] table. Declare one there to edit its effects."
                )
            })?;
        ("master.effects".to_string(), master)
    } else {
        let buses = file
            .get("buses")
            .and_then(toml::Value::as_array)
            .ok_or_else(|| {
                format!(
                    "{MIXER_SETTINGS_PATH} declares no [[buses]]. Declare one there to edit the mixer."
                )
            })?;
        let index = buses
            .iter()
            .position(|declared| declared.get("name").and_then(toml::Value::as_str) == Some(bus))
            .ok_or_else(|| format!("The mixer declares no bus '{bus}'."))?;
        let owner = buses[index]
            .as_table()
            .ok_or_else(|| format!("Bus '{bus}' is not a table."))?;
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
fn check_chain(
    text: &str,
    bus: &str,
    change: impl FnOnce(&mut Vec<DspEffectConfig>),
) -> Result<(), String> {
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
pub fn plan_add_effect(
    text: &str,
    bus: &str,
    kind: &str,
    impulse: &str,
) -> Result<Vec<FieldEdit>, String> {
    let kind = effect_kind(kind)?;
    let chain = bus_chain(text, bus)?;
    let mut effect = toml::Table::new();
    effect.insert("type".to_string(), kind.name().into());
    if !impulse.is_empty() {
        effect.insert("ir".to_string(), impulse.into());
    }
    let config: DspEffectConfig = toml::Value::Table(effect)
        .try_into()
        .map_err(|error| format!("{} cannot start empty: {error}", kind.name()))?;
    check_chain(text, bus, |effects| effects.push(config))?;
    let path = &chain.path;
    let index = chain.effects.len();
    let mut edits = Vec::new();
    if !chain.exists {
        edits.push(FieldEdit::set(path, "[]"));
    }
    edits.push(FieldEdit::Add { path: path.clone() });
    edits.push(FieldEdit::set(format!("{path}[{index}].type"), kind.name()));
    if !impulse.is_empty() {
        edits.push(FieldEdit::set(format!("{path}[{index}].ir"), impulse));
    }
    Ok(edits)
}

/// Take effect `index` out of the chain of `bus`.
pub fn plan_remove_effect(text: &str, bus: &str, index: usize) -> Result<Vec<FieldEdit>, String> {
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
pub fn plan_move_effect(
    text: &str,
    bus: &str,
    index: usize,
    to: usize,
) -> Result<Vec<FieldEdit>, String> {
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
pub(super) fn editable_kind(effect: &toml::Table, index: usize) -> Result<DspEffectKind, String> {
    let name = effect
        .get("type")
        .and_then(toml::Value::as_str)
        .unwrap_or_default();
    effect_kind(name).map_err(|_| {
        format!("Effect {index} is '{name}', which this editor does not know. Its values stay as written.")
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
) -> Result<Vec<FieldEdit>, String> {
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
                edits.extend((0..3).map(|_| FieldEdit::Add {
                    path: bands.clone(),
                }));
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
        ParamPlace::NotStored => return Err(TOP_MIX_LIVE.to_string()),
    };
    edits.push(FieldEdit::set(path, value.to_string()));
    Ok(edits)
}
