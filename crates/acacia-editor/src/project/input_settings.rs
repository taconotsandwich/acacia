//! Control scheme edits in the input project settings.
//!
//! The schemes are the `[input.schemes.<name>]` tables of
//! `settings/project/input.acaciadata`, in declaration order, and exactly one
//! is `default = true` once any is declared. The `ControlSchemes` generator
//! reads the same table headers in the same order, so a scheme is always
//! written as a table of its own and a move reorders the tables in the file.
//! The edit goes through `toml_edit`, so comments and every other key stay
//! as written.

use acacia_app::{SettingsProvider, SettingsScope};
use acacia_input::InputSettings;
use toml_edit::{Array, DocumentMut, Item, Table, TableLike};

use super::paths::open_project_dir_from_state;
use super::{EditorProjectError, SettingsFileRewrite};
use crate::state::EditorState;

/// A control scheme as the input project settings declare it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DeclaredControlScheme {
    pub name: String,
    pub requires: Vec<String>,
    pub default: bool,
}

/// The control schemes the input settings `source` declares, in
/// declaration order; none when it is not TOML or declares none.
pub(crate) fn declared_control_schemes(source: &str) -> Vec<DeclaredControlScheme> {
    let Ok(document) = source.parse::<DocumentMut>() else {
        return Vec::new();
    };
    let Some(schemes) = document
        .get("input")
        .and_then(|input| input.get("schemes"))
        .and_then(Item::as_table_like)
    else {
        return Vec::new();
    };
    schemes
        .iter()
        .map(|(name, scheme)| DeclaredControlScheme {
            name: name.to_string(),
            requires: scheme
                .get("requires")
                .and_then(Item::as_array)
                .into_iter()
                .flatten()
                .filter_map(|layout| layout.as_str().map(str::to_string))
                .collect(),
            default: scheme
                .get("default")
                .and_then(Item::as_bool)
                .unwrap_or(false),
        })
        .collect()
}

/// Edit `field`, `schemes[i].<key>`, of the input settings:
/// - `name`: at the index past the last scheme, add a scheme of that name
///   requiring nothing (the default when it is the first); an empty name
///   removes the scheme, and removing the default makes the first remaining
///   scheme the default. A scheme keeps its name, since its id and the
///   bindings and scripts that name it hang on it.
/// - `requires`: the layouts it requires, separated by commas.
/// - `default`: `true` makes it the default and clears the old default;
///   the default cannot be unmarked, only replaced.
/// - `position`: move it to that index.
pub(super) fn edit_control_scheme(
    state: &mut EditorState,
    field: &str,
    input: &str,
) -> Result<SettingsFileRewrite, EditorProjectError> {
    let invalid = |message: String| EditorProjectError::InvalidSettingsFieldValue {
        field: format!("{}/{field}", InputSettings::KEY),
        message,
    };
    let (index, key) = field
        .strip_prefix("schemes[")
        .and_then(|tail| tail.split_once("]."))
        .ok_or_else(|| invalid("invalid control scheme field".into()))?;
    let index = index
        .parse::<usize>()
        .map_err(|error| invalid(error.to_string()))?;
    open_project_dir_from_state(state)?;
    let file = state
        .settings_file(SettingsScope::Project, InputSettings::KEY)
        .ok_or_else(|| EditorProjectError::UserSettingsUnavailable(InputSettings::KEY.into()))?;
    let before = match std::fs::read(&file) {
        Ok(bytes) => Some(bytes),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(error.into()),
    };
    let source = std::str::from_utf8(before.as_deref().unwrap_or_default())
        .map_err(|error| invalid(error.to_string()))?;
    let mut document: DocumentMut = source
        .parse()
        .map_err(|error: toml_edit::TomlError| invalid(error.to_string()))?;
    let label = edit(&mut document, index, key, input).map_err(invalid)?;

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
        .find(|category| category.key == InputSettings::KEY)
        .and_then(|category| category.type_name.clone());
    if let Some(type_name) = type_name.filter(|_| document.get("type").is_none()) {
        document["type"] = toml_edit::value(type_name);
        after = document.to_string();
    }
    let table = acacia_app::decode_authored_settings_table(after.as_bytes()).map_err(invalid)?;
    InputSettings::from_settings_table(&table).map_err(|error| invalid(error.to_string()))?;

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

/// Apply the edit of `key` of scheme `index` to `document` and name it.
fn edit(
    document: &mut DocumentMut,
    index: usize,
    key: &str,
    input: &str,
) -> Result<String, String> {
    let schemes = schemes_mut(document)?;
    let names = schemes
        .iter()
        .map(|(name, _)| name.to_string())
        .collect::<Vec<_>>();
    let input = input.trim();
    let Some(name) = names.get(index) else {
        if index != names.len() || key != "name" {
            return Err(format!("no control scheme at index {index}"));
        }
        if input.is_empty() {
            return Ok("Add control scheme".to_string());
        }
        if names.iter().any(|name| name == input) {
            return Err(format!("a control scheme named '{input}' already exists"));
        }
        let mut scheme = Table::new();
        scheme["requires"] = toml_edit::value(Array::new());
        if names.is_empty() {
            scheme["default"] = toml_edit::value(true);
        }
        schemes.insert(input, Item::Table(scheme));
        return Ok(format!("Add control scheme {input}"));
    };
    let is_default = |item: &Item| item.get("default").and_then(Item::as_bool) == Some(true);
    match key {
        "name" if input.is_empty() => {
            let removed = schemes.remove(name).expect("listed scheme");
            if is_default(&removed) {
                if let Some(first) = names.iter().find(|other| *other != name) {
                    scheme(schemes, first)?.insert("default", toml_edit::value(true));
                }
            }
            Ok(format!("Remove control scheme {name}"))
        }
        "name" if input == name => Ok(format!("Rename control scheme {name}")),
        "name" => Err(format!(
            "control scheme '{name}' keeps its name, which its id and the bindings and \
             scripts that use it hang on; add '{input}' and remove '{name}' instead"
        )),
        "requires" => {
            let mut layouts = input
                .split(',')
                .map(str::trim)
                .filter(|layout| !layout.is_empty())
                .collect::<Array>();
            layouts.fmt();
            let table = scheme(schemes, name)?;
            let unchanged = table
                .get("requires")
                .and_then(Item::as_array)
                .is_some_and(|old| {
                    old.iter()
                        .map(|layout| layout.as_str())
                        .eq(layouts.iter().map(|layout| layout.as_str()))
                });
            if !unchanged {
                table.insert("requires", toml_edit::value(layouts));
            }
            Ok(format!("Edit control scheme {name} requires"))
        }
        "default" => match input {
            "true" => {
                for other in &names {
                    let table = scheme(schemes, other)?;
                    if other == name {
                        if !table
                            .get("default")
                            .and_then(Item::as_bool)
                            .unwrap_or(false)
                        {
                            table.insert("default", toml_edit::value(true));
                        }
                    } else {
                        table.remove("default");
                    }
                }
                Ok(format!("Make control scheme {name} the default"))
            }
            "false" if schemes.get(name).is_some_and(is_default) => Err(format!(
                "control scheme '{name}' is the default; mark another scheme default instead"
            )),
            "false" => Ok(format!("Edit control scheme {name} default")),
            _ => Err(format!("expected true or false, not '{input}'")),
        },
        "position" => {
            let to = input.parse::<usize>().map_err(|error| error.to_string())?;
            if to >= names.len() {
                return Err(format!(
                    "position {to} is past the last control scheme ({})",
                    names.len() - 1
                ));
            }
            if to != index {
                move_scheme(schemes, &names, index, to);
            }
            Ok(format!("Move control scheme {name}"))
        }
        _ => Err(format!("unknown control scheme field '{key}'")),
    }
}

/// The `input.schemes` table of `document`, made when absent.
fn schemes_mut(document: &mut DocumentMut) -> Result<&mut dyn TableLike, String> {
    let implicit = || {
        let mut table = Table::new();
        table.set_implicit(true);
        Item::Table(table)
    };
    document
        .entry("input")
        .or_insert_with(implicit)
        .as_table_like_mut()
        .ok_or_else(|| "input must be a table".to_string())?
        .entry("schemes")
        .or_insert_with(implicit)
        .as_table_like_mut()
        .ok_or_else(|| "input.schemes must be a table".to_string())
}

/// Move scheme `from` of `names` to index `to`. The scheme tables take
/// each other's places in the file, so a table keeps its comments and the
/// file's other tables stay where they are.
fn move_scheme(schemes: &mut dyn TableLike, names: &[String], from: usize, to: usize) {
    let mut entries = names
        .iter()
        .filter_map(|name| {
            let key = schemes.key(name)?.clone();
            schemes.remove(name).map(|item| (key, item))
        })
        .collect::<Vec<_>>();
    let mut places = entries
        .iter()
        .filter_map(|(_, item)| item.as_table().and_then(Table::position))
        .collect::<Vec<_>>();
    places.sort_unstable();
    let moved = entries.remove(from);
    entries.insert(to, moved);
    let mut places = places.into_iter();
    for (key, mut item) in entries {
        if let Some(table) = item.as_table_mut() {
            table.set_position(places.next());
        }
        schemes.entry_format(&key).or_insert(item);
    }
}

/// The table of scheme `name` in `schemes`.
fn scheme<'t>(schemes: &'t mut dyn TableLike, name: &str) -> Result<&'t mut dyn TableLike, String> {
    schemes
        .get_mut(name)
        .and_then(Item::as_table_like_mut)
        .ok_or_else(|| format!("control scheme '{name}' must be a table"))
}
