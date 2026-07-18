use acacia_asset::{
    registry::{AssetRegistry, RegistryEntry, REGISTRY_SCHEMA_V1},
    AssetKey,
};
use acacia_core::AssetId;

use super::super::EditorProjectError;

pub(in crate::project) fn source_path_from_registry_path(path: &str) -> String {
    path.split_once('#')
        .map(|(source, _)| source.to_string())
        .unwrap_or_else(|| path.to_string())
}

fn retarget_same_source_asset_path(path: &str, source_path: &str, target_path: &str) -> String {
    if path == source_path {
        return target_path.to_string();
    }

    let suffix = path
        .strip_prefix(source_path)
        .and_then(|value| value.strip_prefix('#'))
        .expect("same-source asset path should start with the source path");
    format!("{target_path}#{suffix}")
}

pub(in crate::project) fn retarget_same_source_asset_entries(
    entries: &mut [RegistryEntry],
    source_path: &str,
    target_path: &str,
) -> Result<(), EditorProjectError> {
    let affected_indices = entries
        .iter()
        .enumerate()
        .filter_map(|(index, entry)| {
            (source_path_from_registry_path(&entry.path) == source_path).then_some(index)
        })
        .collect::<Vec<_>>();
    let updates = affected_indices
        .iter()
        .map(|index| {
            (
                *index,
                retarget_same_source_asset_path(&entries[*index].path, source_path, target_path),
            )
        })
        .collect::<Vec<_>>();

    for (position, (_, new_path)) in updates.iter().enumerate() {
        if updates[..position]
            .iter()
            .any(|(_, existing_path)| existing_path == new_path)
            || entries
                .iter()
                .enumerate()
                .any(|(index, entry)| !affected_indices.contains(&index) && entry.path == *new_path)
        {
            return Err(EditorProjectError::AssetPathExists(new_path.clone()));
        }
    }

    for (index, new_path) in updates {
        entries[index].path = new_path.clone();
        entries[index].key = AssetKey::project(&new_path).ok();
    }

    Ok(())
}

pub(in crate::project) fn remove_asset_entries_for_delete(
    entries: &mut Vec<RegistryEntry>,
    id: AssetId,
    asset_id: &str,
) -> Result<RegistryEntry, EditorProjectError> {
    let removed_entry = entries
        .iter()
        .find(|entry| entry.id == id)
        .cloned()
        .ok_or_else(|| EditorProjectError::AssetNotFound(asset_id.to_string()))?;
    let source_path = source_path_from_registry_path(&removed_entry.path);

    if removed_entry.path == source_path {
        entries.retain(|entry| source_path_from_registry_path(&entry.path) != source_path);
    } else {
        entries.retain(|entry| entry.id != id);
    }

    Ok(removed_entry)
}

#[derive(serde::Serialize)]
struct RegistryFileWrite {
    schema: u32,
    assets: Vec<RegistryEntry>,
}

pub(in crate::project) fn registry_from_entries(
    entries: Vec<RegistryEntry>,
) -> Result<AssetRegistry, EditorProjectError> {
    let toml = toml::to_string(&RegistryFileWrite {
        schema: REGISTRY_SCHEMA_V1,
        assets: entries,
    })
    .map_err(acacia_asset::error::AssetRegistryError::from)?;
    Ok(AssetRegistry::from_toml(&toml)?)
}
