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
mod tests {
    use super::*;

    fn make_entry(id: &str) -> DataAssetEntry {
        DataAssetEntry {
            asset_id: id.to_owned(),
            type_name: "TestData".to_owned(),
            type_id: 42,
            payload: b"AVAL payload".to_vec(),
        }
    }

    #[test]
    fn insert_and_get() {
        let mut store = DataAssetStore::new();
        store.insert(make_entry("abc-123"));
        assert!(store.contains("abc-123"));
        assert_eq!(store.get("abc-123").unwrap().type_name, "TestData");
    }

    #[test]
    fn get_missing_returns_none() {
        let store = DataAssetStore::new();
        assert!(store.get("missing").is_none());
    }

    #[test]
    fn remove_entry() {
        let mut store = DataAssetStore::new();
        store.insert(make_entry("abc-123"));
        let removed = store.remove("abc-123");
        assert!(removed.is_some());
        assert!(!store.contains("abc-123"));
    }

    #[test]
    fn remove_missing_returns_none() {
        let mut store = DataAssetStore::new();
        assert!(store.remove("missing").is_none());
    }

    #[test]
    fn len_and_is_empty() {
        let mut store = DataAssetStore::new();
        assert!(store.is_empty());
        assert_eq!(store.len(), 0);
        store.insert(make_entry("a"));
        assert!(!store.is_empty());
        assert_eq!(store.len(), 1);
    }

    #[test]
    fn default_is_empty() {
        let store: DataAssetStore = Default::default();
        assert!(store.is_empty());
    }

    #[test]
    fn registered_data_types_are_exact() {
        let mut store = DataAssetStore::new();
        store.register_type(42, "ManagedStats".to_string());

        assert_eq!(store.registered_type_id("ManagedStats"), Some(42));
        assert_eq!(store.registered_type_id("managedstats"), None);
    }
}
