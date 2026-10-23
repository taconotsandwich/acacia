use std::path::{Path, PathBuf};

use acacia_app::{PlayerConfig, SettingsProvider, SettingsScope};

use crate::settings_fields::{
    indexed_csv_len, normalize_scalar_value, parse_indexed_field_key, parse_qualified_field_key,
    NormalizedValue,
};
use crate::state::EditorState;

use super::paths::{open_project_dir_from_state, write_project_file_atomically};
use super::{EditorProjectError, SettingsFileRewrite};

/// The player settings file of the project at `project_dir`, or none for a
/// session without a project.
pub(crate) fn player_settings_file(project_dir: &Path) -> Option<PathBuf> {
    if project_dir.as_os_str().is_empty() {
        return None;
    }
    SettingsScope::Player.file(project_dir, None, PlayerConfig::KEY)
}

/// The window size the player settings `file` gives the built player, read
/// as the player reads it: without a file, a readable one, or a field in it,
/// the player's default stands.
pub(crate) fn player_window_size(file: Option<&Path>) -> (u32, u32) {
    let config = file
        .and_then(|path| std::fs::read(path).ok())
        .and_then(|bytes| acacia_app::decode_authored_settings_table(&bytes).ok())
        .and_then(|table| PlayerConfig::from_settings_table(&table).ok())
        .unwrap_or_default();
    (config.default_width, config.default_height)
}

/// Edit one project-settings field and journal the file rewrite for undo/redo.
///
/// `field_key` is the qualified inspector key the settings rows report:
/// `<category>/<field>` (e.g. `player/default_width`), optionally suffixed `[i]`
/// for an indexed CSV slot (e.g. `layers/layer_names[3]`). The category resolves
/// its settings file (`settings/<scope>/<category>.acaciadata` in the project, or
/// for user scope in the user's settings directory) and the schema; the schema's
/// [`SettingsFieldDef`](acacia_app::SettingsFieldDef) drives validation and
/// numeric clamping. The TOML is rewritten in place via `toml_edit` so unrelated
/// keys, comments, and ordering survive, written atomically, and the file (and
/// scoped settings directory) is created if absent. The edit records a command in
/// the engine history with the same opaque transaction id as the returned
/// [`SettingsFileRewrite`] so `EditorSession::undo` reaches the file journal in
/// order.
pub fn set_project_setting_journaled(
    state: &mut EditorState,
    field_key: &str,
    value: &str,
) -> Result<SettingsFileRewrite, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;

    let (category_key, field_part) = parse_qualified_field_key(field_key)
        .ok_or_else(|| EditorProjectError::InvalidSettingFieldKey(field_key.to_string()))?;

    if category_key == "collision" && field_part.starts_with("presets[") {
        return super::collision_settings::edit_preset(state, field_part, value);
    }
    if category_key == "input" && field_part.starts_with("schemes[") {
        return super::input_settings::edit_control_scheme(state, field_part, value);
    }

    // Resolve the category schema from the injected list. Cloning the field def
    // releases the immutable borrow on `state` so the recorder can borrow it
    // mutably below.
    let category = state
        .settings_categories()
        .iter()
        .find(|category| category.key == category_key)
        .ok_or_else(|| EditorProjectError::UnknownSettingsCategory(category_key.to_string()))?;
    let category_type_name = category.type_name.clone();
    let category_scope = category.scope;

    // The base field key (without any `[i]` index) keys the schema lookup.
    let (base_field_key, slot_index) = match parse_indexed_field_key(field_part) {
        Some((base, index)) => (base.to_string(), Some(index)),
        None => (field_part.to_string(), None),
    };

    let field_def = category
        .schema
        .sections
        .iter()
        .flat_map(|section| &section.fields)
        .find(|field| field.key == base_field_key)
        .cloned()
        .ok_or_else(|| EditorProjectError::UnknownSettingsField {
            category: category_key.to_string(),
            field: base_field_key.clone(),
        })?;

    if category_key == "tags" && base_field_key == "tags" {
        let index = slot_index
            .ok_or_else(|| EditorProjectError::InvalidSettingFieldKey(field_key.to_string()))?;
        let (changes, old) = super::tag_settings::prepare_tag_edit(&project_dir, index, value)?;
        let transaction_id = crate::EditorTransactionId::new();
        let label = "Edit registered tag".to_string();
        let record =
            state.prepare_tag_setting_edit(transaction_id, &label, old.as_deref(), value.trim())?;
        acacia_project::classification::apply_changes(&changes, false).map_err(|message| {
            EditorProjectError::InvalidSettingsFieldValue {
                field: field_key.to_string(),
                message,
            }
        })?;
        if changes.iter().any(|change| change.before != change.after) {
            record(state);
        }
        let mut changes = changes.into_iter();
        let setting = changes.next().expect("tag settings rewrite");
        return Ok(SettingsFileRewrite {
            transaction_id,
            label,
            created: setting.before.is_none(),
            before_bytes: setting.before.unwrap_or_default(),
            after_bytes: setting.after.unwrap_or_default(),
            file: setting.path,
            related: changes.collect(),
        });
    }

    let category_key = category_key.to_string();
    let indexed_len = slot_index.and_then(|_| indexed_csv_len(&category_key, &base_field_key));

    let settings_path = state
        .settings_file(category_scope, &category_key)
        .ok_or_else(|| EditorProjectError::UserSettingsUnavailable(category_key.clone()))?;
    let (before_bytes, created) = match std::fs::read(&settings_path) {
        Ok(bytes) => (bytes, false),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => (Vec::new(), true),
        Err(err) => return Err(EditorProjectError::Io(err)),
    };
    let before_text = String::from_utf8(before_bytes.clone()).map_err(|_| {
        EditorProjectError::InvalidSettingsFieldValue {
            field: base_field_key.clone(),
            message: "existing settings file is not valid UTF-8".to_string(),
        }
    })?;
    let mut document = before_text
        .parse::<toml_edit::DocumentMut>()
        .map_err(|err| EditorProjectError::InvalidSettingsFieldValue {
            field: base_field_key.clone(),
            message: format!("existing settings file is not valid TOML: {err}"),
        })?;
    if let Some(type_name) = category_type_name {
        if document.get("type").is_none() {
            document["type"] = toml_edit::value(type_name);
        }
    }

    match (slot_index, indexed_len) {
        (Some(index), Some(len)) => {
            // Indexed CSV slot: read the current comma-separated value, splice the
            // new token into slot `index`, and rejoin into exactly `len` tokens so
            // the fixed-size array stays the right shape. Slot tokens are stored
            // verbatim (trimmed); they are not numeric/range-validated.
            if index >= len {
                return Err(EditorProjectError::InvalidSettingsFieldValue {
                    field: field_part.to_string(),
                    message: format!("index {index} out of range (max {})", len - 1),
                });
            }
            let current = document
                .get(&base_field_key)
                .and_then(toml_edit::Item::as_str)
                .unwrap_or_default();
            let mut slots: Vec<String> = if current.is_empty() {
                Vec::new()
            } else {
                current
                    .split(',')
                    .map(|part| part.trim().to_string())
                    .collect()
            };
            slots.resize_with(len, String::new);
            slots.truncate(len);
            slots[index] = value.trim().to_string();
            document[&base_field_key] = toml_edit::value(slots.join(","));
        }
        _ => {
            let normalized = normalize_scalar_value(&field_def, value).map_err(|message| {
                EditorProjectError::InvalidSettingsFieldValue {
                    field: base_field_key.clone(),
                    message,
                }
            })?;
            document[&base_field_key] = normalized_value_to_item(&normalized);
        }
    }

    if matches!(category_key.as_str(), "render_layers" | "collision") {
        use acacia_app::SettingsProvider;
        let table: acacia_binary::Table =
            toml::from_str(&document.to_string()).map_err(|error| {
                EditorProjectError::InvalidSettingsFieldValue {
                    field: field_key.to_string(),
                    message: error.to_string(),
                }
            })?;
        let result = if category_key == "render_layers" {
            acacia_app::RenderLayerSettings::from_settings_table(&table).map(|_| ())
        } else {
            acacia_app::CollisionSettings::from_settings_table(&table).map(|_| ())
        };
        result.map_err(|error| EditorProjectError::InvalidSettingsFieldValue {
            field: field_key.to_string(),
            message: error.to_string(),
        })?;
    }

    let after_bytes = document.to_string().into_bytes();
    let label = format!("Edit setting {category_key}/{field_part}");

    if after_bytes == before_bytes {
        // No-op: the file already holds this value (and was not freshly created,
        // since a created file starts empty and differs from any written bytes).
        return Ok(SettingsFileRewrite {
            related: Vec::new(),
            transaction_id: crate::EditorTransactionId::new(),
            label,
            file: settings_path,
            created: false,
            before_bytes: after_bytes.clone(),
            after_bytes,
        });
    }

    write_project_file_atomically(&settings_path, &after_bytes)?;
    let transaction_id = state.record_settings_edit(label.clone());
    state.report_info(
        format!("Edited setting {category_key}/{field_part}."),
        "settings",
    );

    Ok(SettingsFileRewrite {
        related: Vec::new(),
        transaction_id,
        label,
        file: settings_path,
        created,
        before_bytes,
        after_bytes,
    })
}

/// Convert a validated [`NormalizedValue`](crate::settings_fields::NormalizedValue)
/// into a `toml_edit` item for an in-place settings write. Float arrays (vec2/vec3)
/// become TOML float arrays.
fn normalized_value_to_item(value: &NormalizedValue) -> toml_edit::Item {
    match value {
        NormalizedValue::Bool(flag) => toml_edit::value(*flag),
        NormalizedValue::Int(number) => toml_edit::value(*number),
        NormalizedValue::Float(number) => toml_edit::value(*number),
        NormalizedValue::Str(text) => toml_edit::value(text.clone()),
        NormalizedValue::FloatArray(items) => {
            let mut array = toml_edit::Array::new();
            for item in items {
                array.push(*item);
            }
            toml_edit::value(array)
        }
    }
}
