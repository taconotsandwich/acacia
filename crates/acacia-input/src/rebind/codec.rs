use std::collections::BTreeMap;

use crate::rebind::parts;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputOverrideIssue {
    pub key: String,
    pub reason: String,
}

pub(crate) fn decode(source: &str) -> (Vec<(String, String)>, Vec<InputOverrideIssue>) {
    let parsed = match toml::from_str::<toml::Value>(source) {
        Ok(parsed) => parsed,
        Err(error) => return (Vec::new(), vec![issue("", error.to_string())]),
    };
    let toml::Value::Table(mut root) = parsed else {
        return (
            Vec::new(),
            vec![issue("", "override document must be a table")],
        );
    };

    let overrides = root.remove("overrides");
    let mut issues: Vec<_> = root
        .keys()
        .map(|key| issue(key, "unexpected root entry; expected [overrides]"))
        .collect();
    let table = match overrides {
        Some(toml::Value::Table(table)) => table,
        Some(_) => {
            issues.push(issue("overrides", "overrides must be a table"));
            return (Vec::new(), issues);
        }
        None => {
            issues.push(issue("overrides", "missing [overrides] table"));
            return (Vec::new(), issues);
        }
    };

    let mut entries = Vec::new();
    for (key, value) in table {
        if let Err(reason) = validate_key(&key) {
            issues.push(issue(&key, reason));
            continue;
        }
        let toml::Value::String(path) = value else {
            issues.push(issue(&key, "override path must be a string"));
            continue;
        };
        if !valid_path(&path) {
            issues.push(issue(
                &key,
                "override path must contain nonempty layout/control parts",
            ));
            continue;
        }
        entries.push((key, path));
    }
    entries.sort();
    issues.sort_by(|left, right| {
        left.key
            .cmp(&right.key)
            .then(left.reason.cmp(&right.reason))
    });
    (entries, issues)
}

pub(crate) fn encode(entries: &BTreeMap<String, String>) -> String {
    let mut encoded = String::from("[overrides]\n");
    for (key, path) in entries {
        quoted(key, &mut encoded);
        encoded.push_str(" = ");
        quoted(path, &mut encoded);
        encoded.push('\n');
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
    let named = binding.chars().next().is_some_and(char::is_alphabetic)
        && !binding.contains(['@', '#', '.']);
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
