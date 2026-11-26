use std::sync::Arc;

use acacia_asset::Importer;
use acacia_import_core::ImporterRegistry;
use acacia_import_core::typed_data::{TypedDataImporter, TypedDataImporters};

struct TypedDataRegistry(TypedDataImporters);

impl ImporterRegistry for TypedDataRegistry {
    fn register_builtin(&mut self, _importer: impl Importer) {}

    fn register_typed_data(&mut self, importer: Arc<dyn TypedDataImporter>) {
        self.0.insert(importer);
    }

    fn take_typed_data_importers(&mut self) -> TypedDataImporters {
        std::mem::take(&mut self.0)
    }
}

/// The typed data importers of an import with the audio package enabled.
pub(crate) fn typed_data_importers() -> TypedDataImporters {
    let mut registry = TypedDataRegistry(TypedDataImporters::reserved());
    crate::register(&mut registry);
    registry.0
}
