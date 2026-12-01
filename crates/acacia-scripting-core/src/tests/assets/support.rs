use acacia_core::PackCompression;
use acacia_core::{Asset, AssetId};
use acacia_loader::Text;
use acacia_loader::catalog::{Catalog, CatalogEntry, GroupDescriptor, GroupId};

/// A catalog assembled entry by entry, so a test can state exactly the shape it
/// wants without going through an authored file.
pub(super) struct TestCatalog {
    entries: Vec<CatalogEntry>,
    groups: Vec<GroupDescriptor>,
}

impl TestCatalog {
    pub(super) fn new() -> Self {
        Self {
            entries: Vec::new(),
            groups: vec![GroupDescriptor {
                id: GroupId(1),
                file: "group.bin".to_string(),
                compression: PackCompression::None,
                always_loaded: false,
            }],
        }
    }

    pub(super) fn with_entry(mut self, id: AssetId, key: &str, dependencies: Vec<AssetId>) -> Self {
        self.entries.push(CatalogEntry {
            asset_id: id,
            type_name: Text::TYPE_NAME.to_string(),
            content_group: GroupId(1),
            offset: 0,
            compressed_size: 3,
            uncompressed_size: 3,
            dependencies,
            keys: vec![key.to_string()],
            labels: Vec::new(),
        });
        self
    }
}

impl Catalog for TestCatalog {
    fn resolve_id(&self, id: AssetId) -> Option<&CatalogEntry> {
        self.entries.iter().find(|entry| entry.asset_id == id)
    }

    fn resolve_key(&self, key: &str) -> Option<&CatalogEntry> {
        self.entries
            .iter()
            .find(|entry| entry.keys.iter().any(|entry_key| entry_key == key))
    }

    fn resolve_label(&self, label: &str) -> Vec<&CatalogEntry> {
        self.entries
            .iter()
            .filter(|entry| entry.labels.iter().any(|entry_label| entry_label == label))
            .collect()
    }

    fn group_descriptor(&self, id: GroupId) -> Option<&GroupDescriptor> {
        self.groups.iter().find(|group| group.id == id)
    }

    fn all_entries(&self) -> &[CatalogEntry] {
        &self.entries
    }
}
