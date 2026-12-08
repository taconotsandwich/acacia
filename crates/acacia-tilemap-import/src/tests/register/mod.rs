use std::sync::Arc;

use acacia_asset::Importer;
use acacia_import_core::ImporterRegistry;
use acacia_import_core::typed_data::{TypedDataImporter, TypedDataImporters};

#[derive(Default)]
struct RecordingRegistry {
    builtin_ids: Vec<String>,
    typed: TypedDataImporters,
}

impl ImporterRegistry for RecordingRegistry {
    fn register_builtin(&mut self, importer: impl Importer) {
        self.builtin_ids.push(importer.metadata().id);
    }

    fn register_typed_data(&mut self, importer: Arc<dyn TypedDataImporter>) {
        self.typed.insert(importer);
    }

    fn take_typed_data_importers(&mut self) -> TypedDataImporters {
        std::mem::take(&mut self.typed)
    }
}

#[test]
fn register_adds_all_tilemap_importers() {
    let mut registry = RecordingRegistry::default();
    crate::register(&mut registry);
    assert_eq!(registry.builtin_ids.len(), 3);
}
