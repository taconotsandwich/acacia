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
}

impl DataAssetStore {
    pub fn new() -> Self {
        Self {
            by_id: HashMap::new(),
            registered_types: HashMap::new(),
        }
    }

    pub fn register_type(&mut self, type_id: u64, name: String) {
        self.registered_types.insert(name, type_id);
    }

    pub fn registered_type_id(&self, name: &str) -> Option<u64> {
        self.registered_types.get(name).copied()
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
