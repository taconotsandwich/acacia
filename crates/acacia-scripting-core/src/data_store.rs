use std::collections::HashMap;

use acacia_ecs::resource::Resource;

/// Metadata for a loaded AcaciaData asset on the Rust side.
pub struct DataAssetEntry {
    pub asset_id: String,
    pub type_name: String,
    pub type_id: u64,
    pub payload: Vec<u8>,
}

/// Stores loaded data assets indexed by asset ID.
pub struct DataAssetStore {
    pub by_id: HashMap<String, DataAssetEntry>,
    registered_types: HashMap<String, u64>,
    project_settings_claims: HashMap<String, String>,
}

impl DataAssetStore {
    pub fn new() -> Self {
        Self {
            by_id: HashMap::new(),
            registered_types: HashMap::new(),
            project_settings_claims: HashMap::new(),
        }
    }

    pub fn register_type(&mut self, type_id: u64, name: String) {
        self.registered_types.insert(name, type_id);
    }

    pub fn registered_type_id(&self, name: &str) -> Option<u64> {
        self.registered_types.get(name).copied()
    }

    /// Claim `key` for the managed `[ProjectSettings]` class `type_name`.
    /// Re-registering the same class for the same key is idempotent; a
    /// different class claiming the same key returns the existing class name.
    pub fn register_project_settings(&mut self, key: String, type_name: String) -> Result<(), String> {
        if let Some(existing) = self.project_settings_claims.get(&key) {
            if existing != &type_name {
                return Err(existing.clone());
            }
            return Ok(());
        }
        self.project_settings_claims.insert(key, type_name);
        Ok(())
    }

    pub fn project_settings_type(&self, key: &str) -> Option<&str> {
        self.project_settings_claims.get(key).map(String::as_str)
    }

    pub fn project_settings_claims(&self) -> impl Iterator<Item = (&str, &str)> {
        self.project_settings_claims
            .iter()
            .map(|(key, type_name)| (key.as_str(), type_name.as_str()))
    }

    /// Drop managed data-type and project-settings registrations before a
    /// gameplay assembly reload registers the replacement set.
    pub fn reset_registrations(&mut self) {
        self.registered_types.clear();
        self.project_settings_claims.clear();
    }

    pub fn insert(&mut self, entry: DataAssetEntry) {
        self.by_id.insert(entry.asset_id.clone(), entry);
    }

    pub fn get(&self, asset_id: &str) -> Option<&DataAssetEntry> {
        self.by_id.get(asset_id)
    }

    pub fn remove(&mut self, asset_id: &str) -> Option<DataAssetEntry> {
        self.by_id.remove(asset_id)
    }

    pub fn contains(&self, asset_id: &str) -> bool {
        self.by_id.contains_key(asset_id)
    }

    pub fn len(&self) -> usize {
        self.by_id.len()
    }

    pub fn is_empty(&self) -> bool {
        self.by_id.is_empty()
    }
}

impl Default for DataAssetStore {
    fn default() -> Self {
        Self::new()
    }
}

impl Resource for DataAssetStore {}

#[cfg(test)]
#[path = "tests/data_store/mod.rs"]
mod tests;
