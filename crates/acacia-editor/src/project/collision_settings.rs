use super::{EditorProjectError, SettingsFileRewrite};
use crate::state::EditorState;
use acacia_app::SettingsProvider;

pub(super) fn edit_preset(
    state: &mut EditorState,
    field: &str,
    input: &str,
) -> Result<SettingsFileRewrite, EditorProjectError> {
    let invalid = |message: String| EditorProjectError::InvalidSettingsFieldValue {
        field: field.to_string(),
        message,
    };
    let (index, key) = field
        .strip_prefix("presets[")
        .and_then(|tail| tail.split_once("]."))
        .ok_or_else(|| invalid("invalid preset field".into()))?;
    let index = index
        .parse::<usize>()
        .map_err(|error| invalid(error.to_string()))?;
    let file = super::paths::open_project_dir_from_state(state)?
        .join("settings/project/collision.acaciadata");
    let before = match std::fs::read(&file) {
        Ok(bytes) => Some(bytes),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(error.into()),
    };
    let source = std::str::from_utf8(before.as_deref().unwrap_or_default())
        .map_err(|error| invalid(error.to_string()))?;
    let mut doc: toml_edit::DocumentMut = source
        .parse()
        .map_err(|error: toml_edit::TomlError| invalid(error.to_string()))?;
    if doc.get("presets").is_none() {
        doc["presets"] = toml_edit::Item::Table(toml_edit::Table::new());
    }
    let presets = doc["presets"]
        .as_table_like_mut()
        .ok_or_else(|| invalid("presets must be a table".into()))?;
    let names: Vec<_> = presets
        .iter()
        .map(|(key, _)| key.to_string())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    if index > names.len() {
        return Err(invalid("preset index is out of bounds".into()));
    }
    if key == "name" {
        let name = input.trim();
        if name == "Custom" {
            return Err(invalid(
                "Custom is reserved for filters that do not match a preset".into(),
            ));
        }
        if !name.is_empty()
            && presets.contains_key(name)
            && names.get(index).map(String::as_str) != Some(name)
        {
            return Err(invalid("preset already exists".into()));
        }
        let value = names
            .get(index)
            .and_then(|name| presets.remove(name))
            .unwrap_or_else(|| {
                let mut filter = toml_edit::Table::new();
                filter["membership"] = toml_edit::value(1);
                filter["mask"] = toml_edit::value(i64::from(u32::MAX));
                toml_edit::Item::Table(filter)
            });
        if !name.is_empty() {
            presets.insert(name, value);
        }
    } else if matches!(key, "membership" | "mask") {
        let name = names
            .get(index)
            .ok_or_else(|| invalid("preset is missing".into()))?;
        let bits = input
            .parse::<u32>()
            .map_err(|error| invalid(error.to_string()))?;
        presets
            .get_mut(name)
            .and_then(toml_edit::Item::as_table_like_mut)
            .ok_or_else(|| invalid("preset must be a filter table".into()))?
            .insert(key, toml_edit::value(i64::from(bits)));
    } else {
        return Err(invalid("unknown preset field".into()));
    }
    let table: acacia_binary::Table =
        toml::from_str(&doc.to_string()).map_err(|error| invalid(error.to_string()))?;
    acacia_app::CollisionSettings::from_settings_table(&table)
        .map_err(|error| invalid(error.to_string()))?;
    let after = doc.to_string().into_bytes();
    acacia_project::classification::apply_changes(
        &[acacia_project::classification::FileChange {
            path: file.clone(),
            before: before.clone(),
            after: Some(after.clone()),
        }],
        false,
    )
    .map_err(invalid)?;
    let label = "Edit collision preset".to_string();
    let transaction_id = if before.as_ref() == Some(&after) {
        crate::EditorTransactionId::new()
    } else {
        state.record_settings_edit(&label)
    };
    Ok(SettingsFileRewrite {
        transaction_id,
        label,
        file,
        created: before.is_none(),
        before_bytes: before.unwrap_or_default(),
        after_bytes: after,
        related: Vec::new(),
    })
}
