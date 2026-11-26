use std::path::{Path, PathBuf};

use acacia_app::{
    PlayerConfig, SettingsFieldDef, SettingsFieldType, SettingsProvider, SettingsScope,
};

use crate::settings_fields::{
    default_settings_value, indexed_csv_len, normalize_scalar_value, parse_qualified_field_key,
    settings_field_at,
};
use crate::state::{ComponentArrayOp, EditorState, FieldPathSeg, parse_field_path};

use super::document_edit::{DocumentEditOp, apply_document_edit, array_len};
use super::paths::{open_project_dir_from_state, write_project_file_atomically};
use super::{DataFieldEdit, EditorProjectError, SettingsFileRewrite};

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
/// `<category>/<path>`, such as `player/default_width`, or a path into a
/// list of records, such as `audio/buses[2].volume_db`. An indexed CSV field
/// takes a slot index instead (e.g. `layers/layer_names[3]`). The category
/// resolves its settings file (`settings/<scope>/<category>.acaciadata` in the
/// project, or for user scope in the user's settings directory) and the
/// schema; the schema's [`SettingsFieldDef`] drives validation and numeric
/// clamping. The TOML is rewritten in place via `toml_edit` so unrelated
/// keys, comments, and ordering survive, written atomically, and the file (and
/// scoped settings directory) is created if absent. The edit records a command
/// in the engine history with the same opaque transaction id as the returned
/// [`SettingsFileRewrite`] so `EditorSession::undo` reaches the file journal in
/// order.
pub fn set_project_setting_journaled(
    state: &mut EditorState,
    field_key: &str,
    value: &str,
) -> Result<SettingsFileRewrite, EditorProjectError> {
    let (category_key, field_part) = parse_qualified_field_key(field_key)
        .ok_or_else(|| EditorProjectError::InvalidSettingFieldKey(field_key.to_string()))?;

    if category_key == "collision" && field_part.starts_with("presets[") {
        return super::collision_settings::edit_preset(state, field_part, value);
    }
    if let Some(editor) = super::settings_tables::table_editor(category_key, field_part) {
        return super::settings_tables::edit_table(state, editor, field_part, value);
    }

    let segments = parse_field_path(field_part)
        .ok_or_else(|| EditorProjectError::InvalidSettingFieldKey(field_key.to_string()))?;
    let (root, rest) = split_root(&segments);
    let field_def = settings_field(state, category_key, root)?;

    if category_key == "tags" && root == "tags" {
        let [FieldPathSeg::Index(index)] = rest else {
            return Err(EditorProjectError::InvalidSettingFieldKey(
                field_key.to_string(),
            ));
        };
        return edit_tag(state, field_key, *index, value);
    }

    let planned = PlannedSettingEdit::set(category_key, &field_def, field_part, rest, value)?;
    edit_settings_document_journaled(
        state,
        category_key,
        SettingsEditScope::field(category_key, field_part),
        |document| planned.apply(document),
    )
}

/// Insert, remove or move an element of the settings list at `field_key`
/// (`<category>/<path>`), journaled like a field edit. An inserted element
/// holds the default of the list's element, and is appended; inserting into an
/// unset top-level list creates it.
pub fn edit_project_setting_list_journaled(
    state: &mut EditorState,
    field_key: &str,
    op: ComponentArrayOp,
) -> Result<SettingsFileRewrite, EditorProjectError> {
    let invalid_key = || EditorProjectError::InvalidSettingFieldKey(field_key.to_string());
    let (category_key, field_part) =
        parse_qualified_field_key(field_key).ok_or_else(invalid_key)?;
    let segments = parse_field_path(field_part).ok_or_else(invalid_key)?;
    let (root, rest) = split_root(&segments);
    let field_def = settings_field(state, category_key, root)?;
    let planned = PlannedSettingEdit::list(&field_def, field_part, rest, op)?;
    edit_settings_document_journaled(
        state,
        category_key,
        SettingsEditScope::field(category_key, field_part),
        |document| planned.apply(document),
    )
}

/// The revision of the settings source of `category_key`: the digest of the
/// file's bytes, or of no bytes while the file does not exist yet. Pass it back
/// to [`edit_project_settings_journaled`] so an edit made against what was read
/// cannot overwrite a change made since.
pub fn project_settings_revision(
    state: &EditorState,
    category_key: &str,
) -> Result<acacia_asset::Sha256Digest, EditorProjectError> {
    let (_, settings_path) = settings_source(state, category_key)?;
    let (bytes, _) = read_settings_source(&settings_path)?;
    Ok(acacia_asset::hash_bytes(&bytes))
}

/// Apply `edits` to the settings of `category_key` as one journaled rewrite
/// labelled `label`, so one undo step reverts them all. Paths are relative to
/// the category, such as `buses[2].volume_db`. Every edit is checked against
/// the schema before any is applied. With `expected`, the edits are refused
/// unless the file still holds that revision (see
/// [`project_settings_revision`]).
///
/// A registered tag, a collision preset field or a control scheme field rewrites
/// other state with it, so it stays a [`set_project_setting_journaled`] edit of
/// its own.
pub fn edit_project_settings_journaled(
    state: &mut EditorState,
    category_key: &str,
    expected: Option<&acacia_asset::Sha256Digest>,
    label: &str,
    edits: &[DataFieldEdit<'_>],
) -> Result<SettingsFileRewrite, EditorProjectError> {
    if edits.is_empty() {
        return Err(EditorProjectError::InvalidSettingsFieldValue {
            field: category_key.to_string(),
            message: "there is nothing to edit".to_string(),
        });
    }
    let planned = edits
        .iter()
        .map(|edit| PlannedSettingEdit::of(state, category_key, *edit))
        .collect::<Result<Vec<_>, _>>()?;
    let paths = edits
        .iter()
        .map(|edit| {
            let (DataFieldEdit::Set { path, .. } | DataFieldEdit::Array { path, .. }) = edit;
            *path
        })
        .collect::<Vec<_>>()
        .join(", ");
    edit_settings_document_journaled(
        state,
        category_key,
        SettingsEditScope {
            fields: &paths,
            label: label.to_string(),
            expected,
        },
        |document| {
            planned
                .into_iter()
                .try_for_each(|edit| edit.apply(document))
        },
    )
}

/// A settings edit checked against the schema, ready to apply.
enum PlannedSettingEdit<'a> {
    /// Splice `value` into slot `index` of the `len`-slot CSV field `key`.
    Slot {
        key: String,
        len: usize,
        index: usize,
        value: &'a str,
    },
    /// Set the value at `path`.
    Set {
        path: &'a str,
        value: acacia_binary::Value,
    },
    /// Edit the list at `path`, whose new elements hold `element`.
    List {
        path: &'a str,
        op: ComponentArrayOp,
        element: acacia_binary::Value,
        top_level: bool,
    },
}

impl<'a> PlannedSettingEdit<'a> {
    /// Check `edit` of a category, refusing what cannot join a batch.
    fn of(
        state: &EditorState,
        category_key: &str,
        edit: DataFieldEdit<'a>,
    ) -> Result<Self, EditorProjectError> {
        let (DataFieldEdit::Set { path, .. } | DataFieldEdit::Array { path, .. }) = edit;
        let segments = parse_field_path(path).ok_or_else(|| {
            EditorProjectError::InvalidSettingFieldKey(format!("{category_key}/{path}"))
        })?;
        let (root, rest) = split_root(&segments);
        let field_def = settings_field(state, category_key, root)?;
        match edit {
            DataFieldEdit::Set { value, .. } => {
                let rewrites_other_state = (category_key == "tags" && root == "tags")
                    || (category_key == "collision" && path.starts_with("presets["))
                    || (category_key == "input" && path.starts_with("schemes["));
                if rewrites_other_state {
                    return Err(EditorProjectError::InvalidSettingsFieldValue {
                        field: path.to_string(),
                        message: "the field rewrites other state, so it is edited alone"
                            .to_string(),
                    });
                }
                Self::set(category_key, &field_def, path, rest, value)
            }
            DataFieldEdit::Array { op, .. } => Self::list(&field_def, path, rest, op),
        }
    }

    /// Check setting the value at `path`, whose segments after the top-level
    /// field `field_def` are `rest`, from its inspector text.
    fn set(
        category_key: &str,
        field_def: &SettingsFieldDef,
        path: &'a str,
        rest: &[FieldPathSeg],
        value: &'a str,
    ) -> Result<Self, EditorProjectError> {
        if let (Some(len), [FieldPathSeg::Index(index)]) =
            (indexed_csv_len(category_key, &field_def.key), rest)
        {
            let index = *index;
            if index >= len {
                return Err(EditorProjectError::InvalidSettingsFieldValue {
                    field: path.to_string(),
                    message: format!("index {index} out of range (max {})", len - 1),
                });
            }
            return Ok(Self::Slot {
                key: field_def.key.clone(),
                len,
                index,
                value,
            });
        }
        let leaf = settings_field_at(field_def, rest).ok_or_else(|| {
            EditorProjectError::UnknownSettingsField {
                category: category_key.to_string(),
                field: path.to_string(),
            }
        })?;
        let value = normalize_scalar_value(leaf, value).map_err(|message| {
            EditorProjectError::InvalidSettingsFieldValue {
                field: path.to_string(),
                message,
            }
        })?;
        Ok(Self::Set { path, value })
    }

    /// Check editing the list at `path`, whose segments after the top-level
    /// field `field_def` are `rest`.
    fn list(
        field_def: &SettingsFieldDef,
        path: &'a str,
        rest: &[FieldPathSeg],
        op: ComponentArrayOp,
    ) -> Result<Self, EditorProjectError> {
        let Some(SettingsFieldType::List { element }) =
            settings_field_at(field_def, rest).map(|field| &field.field_type)
        else {
            return Err(EditorProjectError::InvalidSettingsFieldValue {
                field: path.to_string(),
                message: "the field is not a list".to_string(),
            });
        };
        Ok(Self::List {
            path,
            op,
            element: default_settings_value(element),
            top_level: rest.is_empty(),
        })
    }

    fn apply(self, document: &mut toml_edit::DocumentMut) -> Result<(), EditorProjectError> {
        match self {
            Self::Slot {
                key,
                len,
                index,
                value,
            } => {
                splice_csv_slot(document, &key, len, index, value);
                Ok(())
            }
            Self::Set { path, value } => {
                apply_settings_edit(document, path, &DocumentEditOp::Set(value))
            }
            Self::List {
                path,
                op,
                element,
                top_level,
            } => {
                let edit = match (op, array_len(document, path)) {
                    (ComponentArrayOp::Insert, Some(len)) => DocumentEditOp::Insert {
                        index: len,
                        value: element,
                    },
                    (ComponentArrayOp::Insert, None) if top_level => {
                        DocumentEditOp::Set(acacia_binary::Value::Array(vec![element]))
                    }
                    (ComponentArrayOp::Remove(index), Some(_)) => DocumentEditOp::Remove { index },
                    (ComponentArrayOp::Move { from, to }, Some(_)) => {
                        DocumentEditOp::Move { from, to }
                    }
                    _ => {
                        return Err(EditorProjectError::InvalidSettingsFieldValue {
                            field: path.to_string(),
                            message: "the settings hold no list there".to_string(),
                        });
                    }
                };
                apply_settings_edit(document, path, &edit)
            }
        }
    }
}

/// What a settings rewrite names and records: the fields it edits, its undo
/// label, and the revision of the file it was made against.
struct SettingsEditScope<'a> {
    fields: &'a str,
    label: String,
    expected: Option<&'a acacia_asset::Sha256Digest>,
}

impl<'a> SettingsEditScope<'a> {
    /// An edit of one field, whatever the file holds now.
    fn field(category_key: &str, field_part: &'a str) -> Self {
        Self {
            fields: field_part,
            label: format!("Edit setting {category_key}/{field_part}"),
            expected: None,
        }
    }
}

/// The top-level field a parsed settings path starts with, and the rest.
fn split_root(segments: &[FieldPathSeg]) -> (&str, &[FieldPathSeg]) {
    match segments.split_first() {
        Some((FieldPathSeg::Key(root), rest)) => (root, rest),
        _ => unreachable!("a parsed field path starts with a field name"),
    }
}

/// The definition of the top-level field `key` of the settings category
/// `category_key`.
fn settings_field(
    state: &EditorState,
    category_key: &str,
    key: &str,
) -> Result<SettingsFieldDef, EditorProjectError> {
    let category = state
        .settings_categories()
        .iter()
        .find(|category| category.key == category_key)
        .ok_or_else(|| EditorProjectError::UnknownSettingsCategory(category_key.to_string()))?;
    category
        .schema
        .sections
        .iter()
        .flat_map(|section| &section.fields)
        .find(|field| field.key == key)
        .cloned()
        .ok_or_else(|| EditorProjectError::UnknownSettingsField {
            category: category_key.to_string(),
            field: key.to_string(),
        })
}

/// Rename the registered tag at `index`, rewriting the references to it in
/// the project's other files.
fn edit_tag(
    state: &mut EditorState,
    field_key: &str,
    index: usize,
    value: &str,
) -> Result<SettingsFileRewrite, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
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
    Ok(SettingsFileRewrite {
        transaction_id,
        label,
        created: setting.before.is_none(),
        before_bytes: setting.before.unwrap_or_default(),
        after_bytes: setting.after.unwrap_or_default(),
        file: setting.path,
        related: changes.collect(),
    })
}

/// Splice `value` into slot `index` of the fixed-size CSV field `key`,
/// rejoining exactly `len` tokens so the list keeps its shape. Slot tokens are
/// stored verbatim (trimmed); they are not numeric/range-validated.
fn splice_csv_slot(
    document: &mut toml_edit::DocumentMut,
    key: &str,
    len: usize,
    index: usize,
    value: &str,
) {
    let current = document
        .get(key)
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
    document[key] = toml_edit::value(slots.join(","));
}

fn apply_settings_edit(
    document: &mut toml_edit::DocumentMut,
    field_part: &str,
    edit: &DocumentEditOp,
) -> Result<(), EditorProjectError> {
    apply_document_edit(document, field_part, edit).map_err(|message| {
        EditorProjectError::InvalidSettingsFieldValue {
            field: field_part.to_string(),
            message,
        }
    })
}

/// The type header and the source file of the settings of `category_key`.
fn settings_source(
    state: &EditorState,
    category_key: &str,
) -> Result<(Option<String>, PathBuf), EditorProjectError> {
    let category = state
        .settings_categories()
        .iter()
        .find(|category| category.key == category_key)
        .ok_or_else(|| EditorProjectError::UnknownSettingsCategory(category_key.to_string()))?;
    let settings_path = state
        .settings_file(category.scope, category_key)
        .ok_or_else(|| EditorProjectError::UserSettingsUnavailable(category_key.to_string()))?;
    Ok((category.type_name.clone(), settings_path))
}

/// The bytes of a settings file and whether it is yet to be created.
fn read_settings_source(settings_path: &Path) -> Result<(Vec<u8>, bool), EditorProjectError> {
    match std::fs::read(settings_path) {
        Ok(bytes) => Ok((bytes, false)),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok((Vec::new(), true)),
        Err(err) => Err(EditorProjectError::Io(err)),
    }
}

/// Journal what `mutate` does to the settings file of `category_key`: read
/// it (or start it empty), refuse it if it no longer holds the revision the
/// edit expects, give it the category's type header, check the categories whose
/// loaders validate, write it atomically, and record the edit in the engine
/// history.
fn edit_settings_document_journaled(
    state: &mut EditorState,
    category_key: &str,
    scope: SettingsEditScope<'_>,
    mutate: impl FnOnce(&mut toml_edit::DocumentMut) -> Result<(), EditorProjectError>,
) -> Result<SettingsFileRewrite, EditorProjectError> {
    let SettingsEditScope {
        fields,
        label,
        expected,
    } = scope;
    let (category_type_name, settings_path) = settings_source(state, category_key)?;
    let (before_bytes, created) = read_settings_source(&settings_path)?;
    if expected.is_some_and(|revision| *revision != acacia_asset::hash_bytes(&before_bytes)) {
        return Err(EditorProjectError::ExternalAssetChange(
            settings_path.display().to_string(),
        ));
    }
    let invalid = |message: String| EditorProjectError::InvalidSettingsFieldValue {
        field: fields.to_string(),
        message,
    };
    let before_text = std::str::from_utf8(&before_bytes)
        .map_err(|_| invalid("existing settings file is not valid UTF-8".to_string()))?;
    let mut document = before_text
        .parse::<toml_edit::DocumentMut>()
        .map_err(|err| invalid(format!("existing settings file is not valid TOML: {err}")))?;
    if let Some(type_name) = category_type_name
        && document.get("type").is_none()
    {
        document["type"] = toml_edit::value(type_name);
    }

    mutate(&mut document)?;

    if matches!(category_key, "render_layers" | "collision") {
        let table: acacia_binary::Table =
            toml::from_str(&document.to_string()).map_err(|error| invalid(error.to_string()))?;
        let result = if category_key == "render_layers" {
            acacia_app::RenderLayerSettings::from_settings_table(&table).map(|_| ())
        } else {
            acacia_app::CollisionSettings::from_settings_table(&table).map(|_| ())
        };
        result.map_err(|error| invalid(error.to_string()))?;
    }

    let after_bytes = document.to_string().into_bytes();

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
        format!("Edited setting {category_key}/{fields}."),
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
