//! Settings a package edits as tables of its own, such as the control schemes
//! of the input settings: the package names the rows and makes the edit, and
//! the editor reads, checks, writes and journals the settings file.
//!
//! The edit goes through `toml_edit`, so comments and every other key stay as
//! written.

use acacia_app::SettingsScope;
use toml_edit::DocumentMut;

use super::paths::open_project_dir_from_state;
use super::{EditorProjectError, SettingsFileRewrite};
use crate::state::{EditorState, InspectorField};

/// Boxed error returned by a package's [`SettingsTableEditor`] callbacks.
pub type SettingsTableError = Box<dyn std::error::Error + Send + Sync>;

/// A package's own editor for some tables of one settings category.
pub struct SettingsTableEditor {
    /// The settings category the tables sit in, such as `input`.
    pub category: &'static str,
    /// What the field keys of the tables start with, such as `schemes[`.
    pub field_prefix: &'static str,
    /// The rows of the tables the category's settings `source` declares.
    pub rows: fn(source: &str) -> Vec<InspectorField>,
    /// Apply the edit of `field` to `value` to the category's settings
    /// `document`, and name it.
    pub edit: fn(document: &mut DocumentMut, field: &str, value: &str) -> Result<String, SettingsTableError>,
    /// Check the category's settings once edited, as the package reads them.
    pub validate: fn(table: &acacia_binary::Table) -> Result<(), SettingsTableError>,
}

/// The editors of the tables of the settings category `category`.
pub(crate) fn table_editors(category: &str) -> impl Iterator<Item = &'static SettingsTableEditor> {
    acacia_editor_protocol::editor_registry()
        .entries::<SettingsTableEditor>()
        .iter()
        .filter(move |editor| editor.category == category)
}

/// The editor of the table the qualified settings field `field` of the
/// category `category` names, if a package edits it.
pub(super) fn table_editor(category: &str, field: &str) -> Option<&'static SettingsTableEditor> {
    table_editors(category).find(|editor| field.starts_with(editor.field_prefix))
}

/// Edit `field` of the settings tables `editor` edits to `input`.
pub(super) fn edit_table(
    state: &mut EditorState,
    editor: &SettingsTableEditor,
    field: &str,
    input: &str,
) -> Result<SettingsFileRewrite, EditorProjectError> {
    let invalid = |message: String| EditorProjectError::InvalidSettingsFieldValue {
        field: format!("{}/{field}", editor.category),
        message,
    };
    open_project_dir_from_state(state)?;
    let file = state
        .settings_file(SettingsScope::Project, editor.category)
        .ok_or_else(|| EditorProjectError::UserSettingsUnavailable(editor.category.into()))?;
    let before = match std::fs::read(&file) {
        Ok(bytes) => Some(bytes),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(error.into()),
    };
    let source =
        std::str::from_utf8(before.as_deref().unwrap_or_default()).map_err(|error| invalid(error.to_string()))?;
    let mut document: DocumentMut = source
        .parse()
        .map_err(|error: toml_edit::TomlError| invalid(error.to_string()))?;
    let label = (editor.edit)(&mut document, field, input).map_err(|error| invalid(error.to_string()))?;

    let mut after = document.to_string();
    if after == source {
        return Ok(SettingsFileRewrite {
            transaction_id: crate::EditorTransactionId::new(),
            label,
            file,
            created: false,
            before_bytes: after.clone().into_bytes(),
            after_bytes: after.into_bytes(),
            related: Vec::new(),
        });
    }
    let type_name = state
        .settings_categories()
        .iter()
        .find(|category| category.key == editor.category)
        .and_then(|category| category.type_name.clone());
    if let Some(type_name) = type_name.filter(|_| document.get("type").is_none()) {
        document["type"] = toml_edit::value(type_name);
        after = document.to_string();
    }
    let table =
        acacia_app::decode_authored_settings_table(after.as_bytes()).map_err(|error| invalid(error.to_string()))?;
    (editor.validate)(&table).map_err(|error| invalid(error.to_string()))?;

    let after = after.into_bytes();
    acacia_project::classification::apply_changes(
        &[acacia_project::classification::FileChange {
            path: file.clone(),
            before: before.clone(),
            after: Some(after.clone()),
        }],
        false,
    )
    .map_err(invalid)?;
    let transaction_id = state.record_settings_edit(&label);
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
