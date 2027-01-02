use std::collections::BTreeMap;

use acacia_core::Vector2;

use crate::rebind::parts;
use crate::rebind::processor_overrides::InputProcessorOverrides;

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct InputOverrideIssue {
    pub key: String,
    pub reason: String,
}

/// What an override document holds: binding paths by slot key, sorted, and
/// processor overrides by action key, and what was wrong with it.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Decoded {
    pub(crate) paths: Vec<(String, String)>,
    pub(crate) processors: BTreeMap<String, InputProcessorOverrides>,
    pub(crate) issues: Vec<InputOverrideIssue>,
}

pub(crate) fn decode(source: &str) -> Decoded {
    let mut decoded = Decoded::default();
    let parsed = match toml::from_str::<toml::Value>(source) {
        Ok(parsed) => parsed,
        Err(error) => {
            decoded.issues.push(issue("", error.to_string()));
            return decoded;
        }
    };
    let toml::Value::Table(mut root) = parsed else {
        decoded.issues.push(issue("", "override document must be a table"));
        return decoded;
    };

    let overrides = root.remove("overrides");
    let processors = root.remove("processors");
    decoded.issues = root
        .keys()
        .map(|key| issue(key, "unexpected root entry; expected [overrides] or [processors]"))
        .collect();
    let table = match overrides {
        Some(toml::Value::Table(table)) => table,
        Some(_) => {
            decoded.issues.push(issue("overrides", "overrides must be a table"));
            return decoded;
        }
        None => {
            decoded.issues.push(issue("overrides", "missing [overrides] table"));
            return decoded;
        }
    };

    for (key, value) in table {
        if let Err(reason) = validate_key(&key) {
            decoded.issues.push(issue(&key, reason));
            continue;
        }
        let toml::Value::String(path) = value else {
            decoded.issues.push(issue(&key, "override path must be a string"));
            continue;
        };
        if !valid_path(&path) {
            decoded
                .issues
                .push(issue(&key, "override path must contain nonempty layout/control parts"));
            continue;
        }
        decoded.paths.push((key, path));
    }
    match processors {
        None => {}
        Some(toml::Value::Table(table)) => {
            for (action, value) in table {
                match decode_processors(&action, value) {
                    Ok(overrides) => {
                        decoded.processors.insert(action, overrides);
                    }
                    Err(reason) => decoded.issues.push(issue(&action, reason)),
                }
            }
        }
        Some(_) => decoded.issues.push(issue("processors", "processors must be a table")),
    }
    decoded.paths.sort();
    decoded
        .issues
        .sort_by(|left, right| left.key.cmp(&right.key).then(left.reason.cmp(&right.reason)));
    decoded
}

/// One action's processor overrides: any of `scale` as two numbers,
/// `invert_x` and `invert_y` as booleans and `deadzone` as a number, the
/// rest at their defaults.
fn decode_processors(action: &str, value: toml::Value) -> Result<InputProcessorOverrides, &'static str> {
    if action.trim().is_empty() {
        return Err("processor override action key must not be empty");
    }
    let toml::Value::Table(table) = value else {
        return Err("processor overrides must be a table");
    };
    let mut overrides = InputProcessorOverrides::default();
    for (field, value) in table {
        match (field.as_str(), value) {
            ("scale", toml::Value::Array(scale)) => {
                let [x, y] = scale.as_slice() else {
                    return Err("processor override scale must be two numbers");
                };
                overrides.scale = Vector2::new(
                    number(x).ok_or("processor override scale must be two numbers")?,
                    number(y).ok_or("processor override scale must be two numbers")?,
                );
            }
            ("invert_x", toml::Value::Boolean(invert)) => overrides.invert_x = invert,
            ("invert_y", toml::Value::Boolean(invert)) => overrides.invert_y = invert,
            ("deadzone", value) => {
                overrides.deadzone = Some(number(&value).ok_or("processor override deadzone must be a number")?);
            }
            ("scale", _) => return Err("processor override scale must be two numbers"),
            ("invert_x" | "invert_y", _) => return Err("processor override inverts must be booleans"),
            _ => return Err("unknown processor override field"),
        }
    }
    if !overrides.fits() {
        return Err("processor override scales must be above zero and a deadzone within 0..1");
    }
    Ok(overrides)
}

fn number(value: &toml::Value) -> Option<f32> {
    match value {
        toml::Value::Float(value) => Some(*value as f32),
        toml::Value::Integer(value) => Some(*value as f32),
        _ => None,
    }
}

pub(crate) fn encode(
    paths: &BTreeMap<String, String>,
    processors: &BTreeMap<String, InputProcessorOverrides>,
) -> String {
    let mut encoded = String::from("[overrides]\n");
    for (key, path) in paths {
        quoted(key, &mut encoded);
        encoded.push_str(" = ");
        quoted(path, &mut encoded);
        encoded.push('\n');
    }
    for (action, overrides) in processors {
        encoded.push_str("\n[processors.");
        quoted(action, &mut encoded);
        encoded.push_str("]\n");
        let InputProcessorOverrides {
            scale,
            invert_x,
            invert_y,
            deadzone,
        } = *overrides;
        encoded.push_str(&format!("scale = [{:?}, {:?}]\n", scale.x, scale.y));
        encoded.push_str(&format!("invert_x = {invert_x}\ninvert_y = {invert_y}\n"));
        if let Some(deadzone) = deadzone {
            encoded.push_str(&format!("deadzone = {deadzone:?}\n"));
        }
    }
    encoded
}

fn issue(key: &str, reason: impl Into<String>) -> InputOverrideIssue {
    InputOverrideIssue {
        key: key.to_owned(),
        reason: reason.into(),
    }
}

fn validate_key(key: &str) -> Result<(), &'static str> {
    let (prefix, binding) = key
        .rsplit_once('#')
        .ok_or("override key must have action@scheme#binding form")?;
    let (action, _) = prefix
        .rsplit_once('@')
        .ok_or("override key must have action@scheme#binding form")?;
    if action.trim().is_empty() {
        return Err("override action key must not be empty");
    }

    let binding = match binding.split_once('.') {
        Some((binding, part)) => {
            if parts::parse_part(part).and_then(parts::part_name).is_none() {
                return Err("override key has an unknown composite part");
            }
            binding
        }
        None => binding,
    };
    let named = binding.chars().next().is_some_and(char::is_alphabetic) && !binding.contains(['@', '#', '.']);
    let indexed = !binding.is_empty()
        && binding.bytes().all(|character| character.is_ascii_digit())
        && binding.parse::<u32>().is_ok();
    if !named && !indexed {
        return Err("binding must be an id starting with a letter or a valid binding index");
    }
    Ok(())
}

fn valid_path(path: &str) -> bool {
    let Some((layout, control)) = path.split_once('/') else {
        return false;
    };
    !layout.trim().is_empty() && control.split('/').all(|part| !part.trim().is_empty())
}

fn quoted(value: &str, output: &mut String) {
    output.push('"');
    for character in value.chars() {
        match character {
            '"' => output.push_str("\\\""),
            '\\' => output.push_str("\\\\"),
            '\u{0008}' => output.push_str("\\b"),
            '\t' => output.push_str("\\t"),
            '\n' => output.push_str("\\n"),
            '\u{000c}' => output.push_str("\\f"),
            '\r' => output.push_str("\\r"),
            character if character.is_control() => {
                output.push_str(&format!("\\u{:04X}", u32::from(character)));
            }
            character => output.push(character),
        }
    }
    output.push('"');
}

#[cfg(test)]
#[path = "../tests/rebind/codec.rs"]
mod tests;
