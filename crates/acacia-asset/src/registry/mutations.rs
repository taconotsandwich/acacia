use acacia_core::AssetId;

use crate::error::AssetRegistryError;

use super::{
    AssetRegistry, RegistryEntry, asset_key_err, canonical_path_for_key, project_key_for_path,
};

impl AssetRegistry {
    pub(crate) fn apply_independent_changes(&self, before: &Self, after: &Self) -> Option<Self> {
        let mut merged = self.clone();
        let changed: std::collections::HashSet<_> = before
            .entries
            .iter()
            .chain(&after.entries)
            .filter(|entry| before.lookup(entry.id) != after.lookup(entry.id))
            .map(|entry| entry.id)
            .collect();
        for id in &changed {
            if self.lookup(*id) != before.lookup(*id) {
                return None;
            }
            merged.remove(*id);
        }
        for entry in after
            .entries
            .iter()
            .filter(|entry| changed.contains(&entry.id))
        {
            if merged.lookup_by_path(&entry.path).is_some()
                || merged.lookup_by_key(&entry.key).is_some()
            {
                return None;
            }
            merged.entries.push(entry.clone());
        }
        merged.rebuild_indexes();
        merged.validate_generated_subassets().ok()?;
        merged.validate_package_identities().ok()?;
        Some(merged)
    }

    pub fn retarget_project_source(
        &mut self,
        id: AssetId,
        target_path: &str,
    ) -> Result<(), AssetRegistryError> {
        let selected = self
            .lookup(id)
            .ok_or_else(|| AssetRegistryError::NotFound(id.to_string()))?;
        if selected.key.scheme() != "project" {
            return Err(AssetRegistryError::InvalidAssetKey(format!(
                "asset '{}' is not a project asset",
                selected.path
            )));
        }

        let source_path = selected.key.path_without_scheme().to_owned();
        let target_key = project_key_for_path(target_path)?;
        if target_key.fragment().is_some() {
            return Err(AssetRegistryError::InvalidAssetKey(format!(
                "project source target '{target_path}' cannot be a subasset"
            )));
        }

        let affected_indices = self
            .entries
            .iter()
            .enumerate()
            .filter_map(|(index, entry)| {
                (entry.key.scheme() == "project" && entry.key.path_without_scheme() == source_path)
                    .then_some(index)
            })
            .collect::<Vec<_>>();
        let updates = affected_indices
            .iter()
            .map(|index| {
                let key = match self.entries[*index].key.fragment() {
                    Some(fragment) => target_key.with_subasset(fragment).map_err(asset_key_err)?,
                    None => target_key.clone(),
                };
                Ok((*index, canonical_path_for_key(&key), key))
            })
            .collect::<Result<Vec<_>, AssetRegistryError>>()?;

        for (position, (_, path, key)) in updates.iter().enumerate() {
            let duplicates_update =
                updates[..position]
                    .iter()
                    .any(|(_, existing_path, existing_key)| {
                        existing_path == path || existing_key == key
                    });
            let duplicates_unaffected = self.entries.iter().enumerate().any(|(index, entry)| {
                !affected_indices.contains(&index) && (entry.path == *path || entry.key == *key)
            });
            if duplicates_update || duplicates_unaffected {
                return Err(AssetRegistryError::Duplicate(path.clone()));
            }
        }

        for (index, path, key) in updates {
            self.entries[index].path = path;
            self.entries[index].key = key;
        }
        self.rebuild_indexes();
        Ok(())
    }

    pub fn replace_labels(
        &mut self,
        id: AssetId,
        mut labels: Vec<String>,
    ) -> Result<(), AssetRegistryError> {
        let index = self
            .by_id
            .get(&id)
            .copied()
            .ok_or_else(|| AssetRegistryError::NotFound(id.to_string()))?;
        super::canonicalize_labels(&mut labels);
        self.entries[index].labels = labels;
        Ok(())
    }

    pub fn remove_source_or_subasset(&mut self, id: AssetId) -> Option<RegistryEntry> {
        let selected = self.lookup(id)?.clone();
        if selected.key.fragment().is_none() {
            let scheme = selected.key.scheme();
            let source_path = selected.key.path_without_scheme().to_owned();
            self.entries.retain(|entry| {
                entry.key.scheme() != scheme || entry.key.path_without_scheme() != source_path
            });
        } else {
            self.entries.retain(|entry| entry.id != id);
        }
        self.rebuild_indexes();
        Some(selected)
    }
}
