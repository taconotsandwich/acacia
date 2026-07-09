//! The ECS world resource that holds every loaded [`FieldBlobEntry`], indexed
//! both by type id and by script type name for the script-attach path.

use std::collections::HashMap;

use super::types::FieldBlobEntry;

/// World resource storing loaded field map data for all registered script types.
///
/// Populated during engine init by loading `field_map.bin`. Used by the script
/// attach logic to convert `PendingScriptFields` TOML data into field blobs.
pub struct FieldMapResource {
    /// Maps script type ID (xxHash64) to field blob entry.
    entries: HashMap<u64, FieldBlobEntry>,
    /// Maps script type name to type ID for name-based lookup.
    name_to_id: HashMap<String, u64>,
}

impl FieldMapResource {
    /// Create an empty resource.
    pub fn new() -> Self {
        Self {
            entries: HashMap::new(),
            name_to_id: HashMap::new(),
        }
    }

    /// Create from a loaded field map.
    pub fn from_entries(entries: Vec<FieldBlobEntry>) -> Self {
        let mut res = Self::new();
        for entry in entries {
            res.entries.insert(entry.type_id, entry);
        }
        res
    }

    /// Register a name -> type_id mapping. Called after script type registration
    /// so we can look up field entries by script name (as found in .acacia files).
    pub fn register_name(&mut self, name: String, type_id: u64) {
        self.name_to_id.insert(name, type_id);
    }

    /// Look up field blob entry by type ID.
    pub fn get_by_id(&self, type_id: u64) -> Option<&FieldBlobEntry> {
        self.entries.get(&type_id)
    }

    /// Look up field blob entry by script type name.
    pub fn get_by_name(&self, name: &str) -> Option<&FieldBlobEntry> {
        self.name_to_id
            .get(name)
            .and_then(|id| self.entries.get(id))
    }
}

impl Default for FieldMapResource {
    fn default() -> Self {
        Self::new()
    }
}

impl acacia_ecs::resource::Resource for FieldMapResource {}
