//! The effect chain an event gives each voice, edited as the document's text.
//! Everything an edit does not name stays as written, a processor that is not
//! registered and keys this editor does not know among them.

use acacia_audio::{AudioEffectParameterValue, AudioProcessorsInspection};

use acacia_audio_session_editor::document::merge_document;

use super::error::MixerDocumentError;
use super::rack::{
    ParamPlace, TOP_MIX_LIVE, descriptor, editable_kind, effect_kind, effect_text, param_place, parameter_value,
};

/// The most effects a chain can run.
const CHAIN_LIMIT: usize = 8;

fn file(text: &str) -> Result<toml::Table, MixerDocumentError> {
    Ok(toml::from_str(text)?)
}

fn chain_of(table: &toml::Table) -> Vec<toml::Value> {
    table
        .get("effects")
        .and_then(toml::Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// The document with `change` made to its chain.
fn rewrite(
    text: &str,
    change: impl FnOnce(&mut Vec<toml::Value>) -> Result<(), MixerDocumentError>,
) -> Result<String, MixerDocumentError> {
    let before = file(text)?;
    let mut after = before.clone();
    let mut chain = chain_of(&before);
    change(&mut chain)?;
    if chain.is_empty() {
        after.remove("effects");
    } else {
        after.insert("effects".to_string(), toml::Value::Array(chain));
    }
    Ok(merge_document(text, &before, &after)?)
}

fn slot(chain: &mut [toml::Value], index: usize) -> Result<&mut toml::Table, MixerDocumentError> {
    chain
        .get_mut(index)
        .and_then(toml::Value::as_table_mut)
        .ok_or(MixerDocumentError::MissingVoiceEffect { index })
}

fn appended(chain: &mut Vec<toml::Value>, effect: toml::Table) -> Result<(), MixerDocumentError> {
    if chain.len() >= CHAIN_LIMIT {
        return Err(MixerDocumentError::VoiceChainLimitReached { limit: CHAIN_LIMIT });
    }
    let mut entry = toml::Table::new();
    entry.insert("effect".to_string(), toml::Value::Table(effect));
    chain.push(toml::Value::Table(entry));
    Ok(())
}

/// Add a built-in effect at its defaults. `impulse` as for a mixer's chain.
pub fn voice_add_builtin(text: &str, kind: &str, impulse: &str) -> Result<String, MixerDocumentError> {
    let kind = effect_kind(kind)?;
    let mut effect = toml::Table::new();
    effect.insert(
        "type".to_string(),
        acacia_audio_effects::engine::effect_name(kind).into(),
    );
    if !impulse.is_empty() {
        effect.insert("ir".to_string(), impulse.into());
    }
    rewrite(text, |chain| appended(chain, effect))
}

/// Add the registered processor `processor`, by the name the game knows it by.
pub fn voice_add_registered(text: &str, processor: &str) -> Result<String, MixerDocumentError> {
    if processor.is_empty() {
        return Err(MixerDocumentError::EmptyProcessorName);
    }
    let mut effect = toml::Table::new();
    effect.insert("processor".to_string(), processor.into());
    rewrite(text, |chain| appended(chain, effect))
}

pub fn voice_remove(text: &str, index: usize) -> Result<String, MixerDocumentError> {
    rewrite(text, |chain| {
        slot(chain, index)?;
        chain.remove(index);
        Ok(())
    })
}

pub fn voice_move(text: &str, index: usize, to: usize) -> Result<String, MixerDocumentError> {
    rewrite(text, |chain| {
        slot(chain, index)?;
        slot(chain, to)?;
        let effect = chain.remove(index);
        chain.insert(to, effect);
        Ok(())
    })
}

pub fn voice_set_bypass(text: &str, index: usize, bypass: bool) -> Result<String, MixerDocumentError> {
    rewrite(text, |chain| {
        let entry = slot(chain, index)?;
        if bypass {
            entry.insert("bypass".to_string(), true.into());
        } else {
            entry.remove("bypass");
        }
        Ok(())
    })
}

fn set_builtin(effect: &mut toml::Table, index: usize, name: &str, value: f64) -> Result<(), MixerDocumentError> {
    let kind = editable_kind(effect, index)?;
    let number = match parameter_value(descriptor(kind, name)?, value)? {
        AudioEffectParameterValue::Float(number) => toml::Value::Float(f64::from(number)),
        _ => {
            return Err(MixerDocumentError::NonNumericVoiceParameter { name: name.to_owned() });
        }
    };
    let band = |key: &str, band: &mut toml::Table| {
        band.insert(key.to_string(), number.clone());
    };
    match param_place(kind, name) {
        ParamPlace::Key(key) => {
            effect.insert(key, number.clone());
        }
        ParamPlace::Band(which, key) => {
            let bands = effect
                .entry("bands")
                .or_insert_with(|| toml::Value::Array(vec![toml::Value::Table(toml::Table::new()); 3]));
            let table = bands
                .get_mut(which)
                .and_then(toml::Value::as_table_mut)
                .ok_or(MixerDocumentError::MissingEffectBand { index, band: which })?;
            band(&key, table);
        }
        ParamPlace::TopBand(key) => {
            let table = effect
                .entry("top_band")
                .or_insert_with(|| toml::Value::Table(toml::Table::new()))
                .as_table_mut()
                .ok_or(MixerDocumentError::InvalidTopBand { index })?;
            band(&key, table);
        }
        ParamPlace::NotStored => {
            return Err(super::error::MixerPlanError::LiveOnlyParameter { message: TOP_MIX_LIVE }.into());
        }
    }
    Ok(())
}

/// One authored value of a registered processor.
fn dsp_value_toml(value: &AudioEffectParameterValue<'_>) -> Result<toml::Value, MixerDocumentError> {
    let mut row = toml::Table::new();
    match value {
        AudioEffectParameterValue::Float(number) => {
            row.insert("Float".to_string(), toml::Value::Float(f64::from(*number)));
        }
        AudioEffectParameterValue::Integer(number) => {
            row.insert("Integer".to_string(), toml::Value::Integer(i64::from(*number)));
        }
        AudioEffectParameterValue::Boolean(on) => {
            row.insert("Boolean".to_string(), toml::Value::Boolean(*on));
        }
        AudioEffectParameterValue::Data(_) => return Err(MixerDocumentError::DataNotNumeric),
    }
    Ok(toml::Value::Table(row))
}

fn set_registered(
    entry: &mut toml::Table,
    processor: &str,
    name: &str,
    value: f64,
    processors: Option<&AudioProcessorsInspection>,
) -> Result<(), MixerDocumentError> {
    let processors = processors.ok_or_else(|| MixerDocumentError::ProcessorUnchecked {
        processor: processor.to_owned(),
    })?;
    let factory = processors
        .factories
        .iter()
        .find(|factory| factory.name == processor)
        .ok_or_else(|| MixerDocumentError::ProcessorMissing {
            processor: processor.to_owned(),
        })?;
    let position = factory
        .parameters
        .iter()
        .position(|param| param.name == name)
        .ok_or_else(|| MixerDocumentError::MissingProcessorParameter {
            processor: processor.to_owned(),
            name: name.to_owned(),
        })?;
    let value = dsp_value_toml(&parameter_value(&factory.parameters[position], value)?)?;
    let row = toml::Value::Array(vec![toml::Value::Integer(position as i64), value]);
    let rows = entry
        .entry("parameters")
        .or_insert_with(|| toml::Value::Array(Vec::new()))
        .as_array_mut()
        .ok_or(MixerDocumentError::InvalidParametersList)?;
    match rows
        .iter_mut()
        .find(|existing| existing.get(0).and_then(toml::Value::as_integer) == Some(position as i64))
    {
        Some(existing) => *existing = row,
        None => rows.push(row),
    }
    Ok(())
}

/// Set the parameter `name` of effect `index`: a built-in effect in its table, a
/// registered one by the index the game gives that name.
pub fn voice_set_parameter(
    text: &str,
    index: usize,
    name: &str,
    value: f64,
    processors: Option<&AudioProcessorsInspection>,
) -> Result<String, MixerDocumentError> {
    rewrite(text, |chain| {
        let entry = slot(chain, index)?;
        let processor = entry
            .get("effect")
            .and_then(|effect| effect.get("processor"))
            .and_then(toml::Value::as_str)
            .map(str::to_string);
        if let Some(processor) = processor {
            return set_registered(entry, &processor, name, value, processors);
        }
        let effect = entry
            .get_mut("effect")
            .and_then(toml::Value::as_table_mut)
            .ok_or(MixerDocumentError::MissingVoiceEffectTable { index })?;
        set_builtin(effect, index, name, value)
    })
}

/// A registered processor against what the game has.
fn availability(processor: &str, processors: Option<&AudioProcessorsInspection>) -> String {
    let Some(processors) = processors else {
        return "not checked: no game answered".to_string();
    };
    match processors.factories.iter().find(|factory| factory.name == processor) {
        Some(factory) => format!(
            "available, live {}, faults {}",
            factory.live_instances, factory.fault_count
        ),
        None => "missing: no processor of that name is registered; its values stay as written".to_string(),
    }
}

/// The chain, with what the game has of each registered processor.
pub fn voice_chain_text(
    text: &str,
    processors: Option<&AudioProcessorsInspection>,
) -> Result<String, MixerDocumentError> {
    let chain = chain_of(&file(text)?);
    if chain.is_empty() {
        return Ok("No effects on this event's voices.".to_string());
    }
    let mut lines = Vec::with_capacity(chain.len());
    for (index, entry) in chain.iter().enumerate() {
        let Some(entry) = entry.as_table() else {
            lines.push(format!("{index}: not a table, kept as written: {entry}"));
            continue;
        };
        let effect = entry.get("effect").and_then(toml::Value::as_table);
        let processor = effect
            .and_then(|effect| effect.get("processor"))
            .and_then(toml::Value::as_str);
        let mut line = match (processor, effect) {
            (Some(processor), _) => {
                format!("{processor} [{}]", availability(processor, processors))
            }
            (None, Some(effect)) => effect_text(effect),
            (None, None) => "no effect table, kept as written".to_string(),
        };
        if entry.get("bypass").and_then(toml::Value::as_bool) == Some(true) {
            line.push_str(", bypassed");
        }
        if let Some(parameters) = entry.get("parameters") {
            line.push_str(&format!(", parameters = {parameters}"));
        }
        let kept: Vec<String> = entry
            .iter()
            .filter(|(key, _)| !matches!(key.as_str(), "effect" | "parameters" | "bypass"))
            .map(|(key, value)| format!("{key} = {value}"))
            .collect();
        if !kept.is_empty() {
            line.push_str(&format!("; kept as written: {}", kept.join(", ")));
        }
        lines.push(format!("{index}: {line}"));
    }
    Ok(lines.join("\n"))
}
