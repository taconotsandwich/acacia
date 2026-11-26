//! Responses made comparable across machines and runs, for the snapshot tests
//! of this crate and of the crates that drive its host.

use std::collections::BTreeMap;
use std::path::Path;

use serde_json::Value;

/// `value` with the project folder written as `$PROJECT`, every uuid as a
/// `$UUID<n>` token numbered in order of first appearance, and the project's
/// main world left out of asset lists.
pub fn normalize_snapshot(mut value: Value, project_dir: Option<&Path>) -> Value {
    let project_dir = project_dir.map(|path| path.display().to_string());
    let mut ids = BTreeMap::new();
    normalize_value(&mut value, project_dir.as_deref(), &mut ids);
    value
}

fn normalize_value(
    value: &mut Value,
    project_dir: Option<&str>,
    ids: &mut BTreeMap<String, String>,
) {
    match value {
        Value::Array(items) => {
            for item in items {
                normalize_value(item, project_dir, ids);
            }
        }
        Value::Object(fields) => {
            if let Some(Value::Array(assets)) = fields.get_mut("assets") {
                assets.retain(|asset| {
                    asset
                        .get("path")
                        .and_then(Value::as_str)
                        .is_none_or(|path| !path.ends_with("/main.acacia"))
                });
            }
            for value in fields.values_mut() {
                normalize_value(value, project_dir, ids);
            }
        }
        Value::String(text) => {
            if let Some(project_dir) = project_dir {
                *text = text.replace(project_dir, "$PROJECT");
            }
            *text = replace_uuid_fragments(text, ids);
        }
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
}

fn replace_uuid_fragments(input: &str, ids: &mut BTreeMap<String, String>) -> String {
    let mut output = String::with_capacity(input.len());
    let mut cursor = 0;
    while cursor < input.len() {
        let rest = &input[cursor..];
        if rest.len() >= 36
            && let Some(candidate) = rest.get(..36)
            && uuid::Uuid::parse_str(candidate).is_ok()
        {
            output.push_str(&stable_uuid_token(candidate, ids));
            cursor += 36;
            continue;
        }
        let ch = rest.chars().next().expect("cursor is within input");
        output.push(ch);
        cursor += ch.len_utf8();
    }
    output
}

fn stable_uuid_token(uuid: &str, ids: &mut BTreeMap<String, String>) -> String {
    if let Some(token) = ids.get(uuid) {
        return token.clone();
    }
    let token = format!("$UUID{}", ids.len() + 1);
    ids.insert(uuid.to_string(), token.clone());
    token
}
