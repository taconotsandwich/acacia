//! Renames in input action map assets that keep ids.
//!
//! Every input id is the hash of a key. A map's key is its `id` when set,
//! else its name; an action's key is its `id` when set, else
//! `"<map key>/<action name>"`. Renaming a map or action that has no `id`
//! would change its key, so the rename first writes the old key as its
//! `id`. Ids, and the saved binding overrides that name them, survive the
//! rename. The edit goes through `toml_edit`, so comments, order and every
//! other key stay as written.

use acacia_asset::ProjectImportStore;
use acacia_import::ProjectImportService;
use toml_edit::{DocumentMut, Item, Key, TableLike};

use crate::state::EditorState;

use super::paths::{
    open_project_dir_from_state, parse_asset_id, resolve_asset_source_file,
    source_path_from_registry_path,
};
use super::{AssetFilesystemOperation, EditorProjectError, write_project_asset_bytes_journaled};

const INPUT_ACTION_MAP_ASSET_TYPE: &str = "InputActionMapAsset";

/// The map, or the action of a map, an input rename applies to, by the
/// names the asset gives them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputRenameTarget<'a> {
    Map(&'a str),
    Action { map: &'a str, action: &'a str },
}

/// Rename `target` in the input action map asset `asset_id` to `new_name`,
/// as one undo step. A map or action with no `id` gets its old key as its
/// `id`, so its id does not change. Renaming to the current name changes
/// nothing; a name that is empty, holds `/` or is taken by a sibling is
/// refused.
pub fn rename_input_journaled(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
    target: InputRenameTarget<'_>,
    new_name: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let id = parse_asset_id(asset_id)?;
    let source_path = {
        let store = ProjectImportStore::open(&project_dir)?;
        let entry = store
            .registry()
            .lookup(id)
            .ok_or_else(|| EditorProjectError::AssetNotFound(asset_id.to_string()))?;
        source_path_from_registry_path(entry.path())
    };
    let source_file = resolve_asset_source_file(&project_dir, &source_path)?
        .ok_or_else(|| EditorProjectError::AssetNotFound(asset_id.to_string()))?;

    let not_input_asset = || EditorProjectError::NotEditableInputAsset(asset_id.to_string());
    let text = String::from_utf8(std::fs::read(&source_file)?).map_err(|_| not_input_asset())?;
    let mut document = text.parse::<DocumentMut>().map_err(|_| not_input_asset())?;
    if document.get("type").and_then(Item::as_str) != Some(INPUT_ACTION_MAP_ASSET_TYPE) {
        return Err(not_input_asset());
    }

    let new_name = new_name.trim();
    rename_input(&mut document, target, new_name)
        .map_err(EditorProjectError::InvalidInputRename)?;
    let label = match target {
        InputRenameTarget::Map(map) => format!("Rename input map {map} to {new_name}"),
        InputRenameTarget::Action { map, action } => {
            format!("Rename input action {map}/{action} to {new_name}")
        }
    };
    let (operation, _) = write_project_asset_bytes_journaled(
        service,
        state,
        &source_path,
        document.to_string().as_bytes(),
        &label,
    )?;
    Ok(operation)
}

fn rename_input(
    document: &mut DocumentMut,
    target: InputRenameTarget<'_>,
    new_name: &str,
) -> Result<(), String> {
    if new_name.is_empty() {
        return Err("the new name is empty".to_string());
    }
    if new_name.contains('/') {
        return Err(format!(
            "'{new_name}' holds '/', which separates a map key from an action name"
        ));
    }
    let maps = child_table(document.as_table_mut(), "maps", "maps table")?;
    match target {
        InputRenameTarget::Map(map) => {
            let table = child_table(maps, map, "map")?;
            if map == new_name {
                return Ok(());
            }
            keep_key(table, map);
            rename_entry(maps, map, new_name, "map")
        }
        InputRenameTarget::Action { map, action } => {
            let map_table = child_table(maps, map, "map")?;
            let map_key = map_table
                .get("id")
                .and_then(Item::as_str)
                .unwrap_or(map)
                .to_string();
            let actions = child_table(map_table, "actions", "actions table")?;
            let table = child_table(actions, action, "action")?;
            if action == new_name {
                return Ok(());
            }
            keep_key(table, &format!("{map_key}/{action}"));
            rename_entry(actions, action, new_name, "action")
        }
    }
}

fn child_table<'t>(
    parent: &'t mut dyn TableLike,
    name: &str,
    what: &str,
) -> Result<&'t mut dyn TableLike, String> {
    parent
        .get_mut(name)
        .and_then(Item::as_table_like_mut)
        .ok_or_else(|| format!("no input {what} named '{name}'"))
}

/// Write `key` as the table's `id` unless it already has one.
fn keep_key(table: &mut dyn TableLike, key: &str) {
    if !table.contains_key("id") {
        table.insert("id", toml_edit::value(key));
    }
}

/// Rename the entry `old` of `table` to `new`, keeping the entries' order
/// and every other key's formatting.
fn rename_entry(table: &mut dyn TableLike, old: &str, new: &str, what: &str) -> Result<(), String> {
    if table.contains_key(new) {
        return Err(format!("an input {what} named '{new}' already exists"));
    }
    let names = table
        .iter()
        .map(|(name, _)| name.to_string())
        .collect::<Vec<_>>();
    let mut entries = Vec::with_capacity(names.len());
    for name in names {
        let key = match table.key(&name) {
            Some(key) if key.get() == old => Key::new(new),
            Some(key) => key.clone(),
            None => continue,
        };
        if let Some(item) = table.remove(&name) {
            entries.push((key, item));
        }
    }
    for (key, item) in entries {
        table.entry_format(&key).or_insert(item);
    }
    Ok(())
}
