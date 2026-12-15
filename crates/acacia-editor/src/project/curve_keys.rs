//! Key editing shared by every keyed curve an editor document holds: a table
//! with `keyframes` and an optional `interpolation`, as timeline clips and
//! authored 3D clip lanes both store them.
//!
//! Curves carry no tangents at runtime. `CubicSpline` derives them from the
//! neighbouring keys, so editing a curve means editing key times, key values
//! and the interpolation mode.

use toml_edit::{Array, InlineTable, Item, TableLike, Value};

/// Two keys closer than this are one key.
const SAME_TIME: f64 = 1e-6;
const MODES: [&str; 3] = ["Step", "Linear", "CubicSpline"];

/// The value a curve must hold, when its owner declares one. A curve with no
/// declared kind holds what its first key holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CurveValueKind {
    Float,
    Vector(usize),
}

/// What an owner allows of its curve. Times are in the curve's own time,
/// `0..=limit`.
#[derive(Clone, Copy, Debug)]
pub struct CurveRules {
    pub kind: Option<CurveValueKind>,
    pub limit: f64,
    pub minimum: usize,
}

/// One edit of a curve. Indices count the keys in time order.
#[derive(Clone, Debug, PartialEq)]
pub enum CurveKeyEdit {
    /// A blank value copies the key before `time`, or the first key.
    Add {
        time: f64,
        value: String,
    },
    Move {
        index: usize,
        time: f64,
    },
    SetValue {
        index: usize,
        value: String,
    },
    Remove {
        index: usize,
    },
    Interpolation(String),
}

/// Failure editing a keyed curve table.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum CurveKeyEditError {
    #[error("A curve here needs at least {minimum} key.")]
    MinimumKeysRequired { minimum: usize },
    #[error("'{mode}' is not an interpolation mode.")]
    UnknownInterpolationMode { mode: String },
    #[error("A discrete value can only step.")]
    DiscreteValueMustStep,
    #[error("The curve has no key {index}.")]
    MissingKeyIndex { index: usize },
    #[error("A key time must be between 0 and {limit}.")]
    TimeOutOfRange { limit: f64 },
    #[error("A key already sits at {time}.")]
    DuplicateKeyTime { time: f64 },
    #[error("Type a value for the first key: the track does not say its type.")]
    MissingInitialKeyValue,
    #[error("'{value}' is not a number.")]
    InvalidNumber { value: String },
    #[error("'{value}' needs {expected} numbers, not {actual}.")]
    InvalidVectorLength {
        value: String,
        expected: usize,
        actual: usize,
    },
    #[error("'{value}' is not a whole number.")]
    InvalidInteger { value: String },
    #[error("'{value}' is not true or false.")]
    InvalidBoolean { value: String },
    #[error("The curve has a key without a time and a value.")]
    MalformedKey,
    #[error("'keyframes' is not a list.")]
    KeyframesNotAList,
}

/// Apply `edit` and rewrite the curve's keys in time order. Returns the index
/// of the key the edit left selected.
pub fn apply_key_edit(
    curve: &mut dyn TableLike,
    rules: &CurveRules,
    edit: &CurveKeyEdit,
) -> Result<usize, CurveKeyEditError> {
    let mut keys = read_keys(curve)?;
    let selected = match edit {
        CurveKeyEdit::Add { time, value } => {
            let time = checked_time(*time, rules, &keys, None)?;
            let value = if value.trim().is_empty() {
                nearest_value(&keys, time, rules)?
            } else {
                parse_value(value, rules, keys.first().map(|key| &key.1))?
            };
            let at = keys.partition_point(|key| key.0 < time);
            keys.insert(at, (time, value));
            at
        }
        CurveKeyEdit::Move { index, time } => {
            check_index(*index, &keys)?;
            let time = checked_time(*time, rules, &keys, Some(*index))?;
            let (_, value) = keys.remove(*index);
            let at = keys.partition_point(|key| key.0 < time);
            keys.insert(at, (time, value));
            at
        }
        CurveKeyEdit::SetValue { index, value } => {
            check_index(*index, &keys)?;
            let held = keys.first().map(|key| key.1.clone());
            keys[*index].1 = parse_value(value, rules, held.as_ref())?;
            *index
        }
        CurveKeyEdit::Remove { index } => {
            check_index(*index, &keys)?;
            if keys.len() <= rules.minimum {
                return Err(CurveKeyEditError::MinimumKeysRequired { minimum: rules.minimum });
            }
            keys.remove(*index);
            (*index).min(keys.len().saturating_sub(1))
        }
        CurveKeyEdit::Interpolation(mode) => {
            set_interpolation(curve, mode, &keys)?;
            return Ok(0);
        }
    };
    write_keys(curve, &keys);
    // A key of a discrete value can only step, and the runtime refuses any other mode.
    if keys.first().is_some_and(|key| is_discrete(&key.1))
        && curve.get("interpolation").and_then(Item::as_str) != Some("Step")
    {
        curve.remove("interpolation");
    }
    Ok(selected)
}

/// Whether a value can only step: anything but a number or a vector.
pub(crate) fn is_discrete(value: &Value) -> bool {
    matches!(value, Value::Boolean(_) | Value::Integer(_) | Value::String(_))
}

/// The shortest text of a number an editor shows, to six places.
pub fn trim_float(value: f64) -> String {
    let mut text = format!("{value:.6}");
    while text.contains('.') && text.ends_with('0') {
        text.pop();
    }
    if text.ends_with('.') {
        text.pop();
    }
    if text == "-0" { "0".to_string() } else { text }
}

/// A key's value as the panels show it, and as [`apply_key_edit`] reads it back.
pub fn key_value_text(value: Option<&acacia_binary::Value>) -> String {
    let scalar = |value: &acacia_binary::Value| match value {
        acacia_binary::Value::Float(value) => trim_float(*value),
        acacia_binary::Value::Integer(value) => value.to_string(),
        acacia_binary::Value::String(value) => value.clone(),
        acacia_binary::Value::Boolean(value) => value.to_string(),
        _ => String::new(),
    };
    match value {
        Some(acacia_binary::Value::Array(items)) => {
            let values = items.iter().map(scalar).collect::<Vec<_>>();
            format!("[{}]", values.join(", "))
        }
        Some(value) => scalar(value),
        None => String::new(),
    }
}

fn set_interpolation(curve: &mut dyn TableLike, mode: &str, keys: &[(f64, Value)]) -> Result<(), CurveKeyEditError> {
    let mode = mode.trim();
    if mode.is_empty() {
        curve.remove("interpolation");
        return Ok(());
    }
    if !MODES.contains(&mode) {
        return Err(CurveKeyEditError::UnknownInterpolationMode { mode: mode.to_owned() });
    }
    if mode != "Step" && keys.first().is_some_and(|key| is_discrete(&key.1)) {
        return Err(CurveKeyEditError::DiscreteValueMustStep);
    }
    curve.insert("interpolation", toml_edit::value(mode));
    Ok(())
}

fn check_index(index: usize, keys: &[(f64, Value)]) -> Result<(), CurveKeyEditError> {
    if index < keys.len() {
        Ok(())
    } else {
        Err(CurveKeyEditError::MissingKeyIndex { index })
    }
}

fn checked_time(
    time: f64,
    rules: &CurveRules,
    keys: &[(f64, Value)],
    moving: Option<usize>,
) -> Result<f64, CurveKeyEditError> {
    if !time.is_finite() || time < 0.0 || time > rules.limit + SAME_TIME {
        return Err(CurveKeyEditError::TimeOutOfRange { limit: rules.limit });
    }
    let time = time.min(rules.limit);
    let taken = keys
        .iter()
        .enumerate()
        .any(|(index, key)| Some(index) != moving && (key.0 - time).abs() < SAME_TIME);
    if taken {
        return Err(CurveKeyEditError::DuplicateKeyTime { time });
    }
    Ok(time)
}

fn nearest_value(keys: &[(f64, Value)], time: f64, rules: &CurveRules) -> Result<Value, CurveKeyEditError> {
    let earlier = keys.iter().rev().find(|key| key.0 <= time);
    if let Some(key) = earlier.or(keys.first()) {
        return Ok(key.1.clone());
    }
    match rules.kind {
        Some(CurveValueKind::Float) => Ok(Value::from(0.0)),
        Some(CurveValueKind::Vector(len)) => Ok(vector(&vec![0.0; len])),
        None => Err(CurveKeyEditError::MissingInitialKeyValue),
    }
}

fn vector(components: &[f64]) -> Value {
    let mut array = Array::new();
    for component in components {
        array.push(*component);
    }
    Value::Array(array)
}

fn parse_components(text: &str) -> Result<Vec<f64>, CurveKeyEditError> {
    let inner = text.trim().trim_start_matches('[').trim_end_matches(']');
    inner
        .split([',', ' '])
        .filter(|part| !part.trim().is_empty())
        .map(|part| {
            part.trim()
                .parse::<f64>()
                .ok()
                .filter(|value| value.is_finite())
                .ok_or_else(|| CurveKeyEditError::InvalidNumber {
                    value: part.trim().to_owned(),
                })
        })
        .collect()
}

fn parse_vector(text: &str, len: usize) -> Result<Value, CurveKeyEditError> {
    let components = parse_components(text)?;
    if components.len() != len {
        return Err(CurveKeyEditError::InvalidVectorLength {
            value: text.trim().to_owned(),
            expected: len,
            actual: components.len(),
        });
    }
    Ok(vector(&components))
}

fn parse_float(text: &str) -> Result<Value, CurveKeyEditError> {
    let value = text
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite())
        .ok_or_else(|| CurveKeyEditError::InvalidNumber {
            value: text.trim().to_owned(),
        })?;
    Ok(Value::from(value))
}

/// A value's type comes from the owner's declaration, then from the keys
/// already there, then from how it reads: `1` is an integer and `1.0` a float.
fn parse_value(text: &str, rules: &CurveRules, sibling: Option<&Value>) -> Result<Value, CurveKeyEditError> {
    match rules.kind {
        Some(CurveValueKind::Float) => return parse_float(text),
        Some(CurveValueKind::Vector(len)) => return parse_vector(text, len),
        None => {}
    }
    let text = text.trim();
    match sibling {
        Some(Value::Array(array)) => parse_vector(text, array.len()),
        Some(Value::Float(_)) => parse_float(text),
        Some(Value::Integer(_)) => text
            .parse::<i64>()
            .map(Value::from)
            .map_err(|_| CurveKeyEditError::InvalidInteger { value: text.to_owned() }),
        Some(Value::Boolean(_)) => text
            .parse::<bool>()
            .map(Value::from)
            .map_err(|_| CurveKeyEditError::InvalidBoolean { value: text.to_owned() }),
        Some(_) => Ok(Value::from(text)),
        None => Ok(infer_value(text)),
    }
}

fn infer_value(text: &str) -> Value {
    if let Ok(flag) = text.parse::<bool>() {
        return Value::from(flag);
    }
    if let Ok(integer) = text.parse::<i64>() {
        return Value::from(integer);
    }
    if let Ok(float) = text.parse::<f64>() {
        return Value::from(float);
    }
    if (text.starts_with('[') || text.contains(','))
        && let Ok(components) = parse_components(text)
    {
        return vector(&components);
    }
    Value::from(text)
}

fn number(value: &Value) -> Option<f64> {
    value
        .as_float()
        .or_else(|| value.as_integer().map(|value| value as f64))
}

/// The curve's keys in time order, whatever order its document holds them in.
fn read_keys(curve: &dyn TableLike) -> Result<Vec<(f64, Value)>, CurveKeyEditError> {
    let mut keys: Vec<(f64, Value)> = match curve.get("keyframes") {
        None => Vec::new(),
        Some(Item::ArrayOfTables(keys)) => keys
            .iter()
            .map(|key| {
                let time = key
                    .get("time")
                    .and_then(Item::as_value)
                    .and_then(number)
                    .ok_or(CurveKeyEditError::MalformedKey)?;
                let value = key
                    .get("value")
                    .and_then(Item::as_value)
                    .ok_or(CurveKeyEditError::MalformedKey)?;
                Ok((time, value.clone()))
            })
            .collect::<Result<_, CurveKeyEditError>>()?,
        Some(item) => item
            .as_array()
            .ok_or(CurveKeyEditError::KeyframesNotAList)?
            .iter()
            .map(|key| {
                let key = key.as_inline_table().ok_or(CurveKeyEditError::MalformedKey)?;
                let time = key
                    .get("time")
                    .and_then(number)
                    .ok_or(CurveKeyEditError::MalformedKey)?;
                let value = key.get("value").ok_or(CurveKeyEditError::MalformedKey)?;
                Ok((time, value.clone()))
            })
            .collect::<Result<_, CurveKeyEditError>>()?,
    };
    keys.sort_by(|a, b| a.0.total_cmp(&b.0));
    Ok(keys)
}

/// Write the keys one to a line, so that an edit to one key is one changed line
/// in the project's history.
pub fn write_keys(curve: &mut dyn TableLike, keys: &[(f64, Value)]) {
    let mut array = Array::new();
    for (time, value) in keys {
        let mut key = InlineTable::new();
        key.insert("time", Value::from(*time));
        let mut value = value.clone();
        value.decor_mut().clear();
        key.insert("value", value);
        let mut key = Value::InlineTable(key);
        key.decor_mut().set_prefix("\n    ");
        array.push_formatted(key);
    }
    if !array.is_empty() {
        array.set_trailing("\n");
        array.set_trailing_comma(true);
    }
    curve.insert("keyframes", Item::Value(Value::Array(array)));
}

/// Decodes a numeric timeline or clip value stored as either a float or integer
/// in an `acacia_binary::Value`.
pub fn timeline_number_f64(value: Option<&acacia_binary::Value>) -> f64 {
    value
        .and_then(acacia_binary::Value::as_float)
        .or_else(|| value.and_then(acacia_binary::Value::as_integer).map(|v| v as f64))
        .unwrap_or(0.0)
}

/// `f32` view of [`timeline_number_f64`], for panel lane layouts where coordinates
/// are 32-bit floats while the inspector formats directly from the `f64`.
pub fn timeline_number(value: Option<&acacia_binary::Value>) -> f32 {
    timeline_number_f64(value) as f32
}

#[cfg(test)]
#[path = "../tests/project/curve_keys.rs"]
mod tests;
