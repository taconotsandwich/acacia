//! Typed `.acaciadata` importer.
//!
//! Authored TOML is read only during import. The source's `type` header
//! selects the importer registered for that type; every other type is baked
//! into the runtime binary-value format.

use std::sync::Arc;

use acacia_asset::{
    AssetRegistryError, ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest, ImportResult,
    ImportStage, Importer, ImporterMetadata,
};
use acacia_import_core::ImporterRegistry;
use acacia_import_core::typed_data::{
    ACACIADATA_IMPORTER_ALGORITHM, TypedDataImporter, TypedDataImporters,
};

pub struct AcaciaDataImporter {
    typed: TypedDataImporters,
}

impl AcaciaDataImporter {
    pub(crate) fn new(typed: TypedDataImporters) -> Self {
        Self { typed }
    }
}

fn unconditional_typed_data_importers() -> Vec<Arc<dyn TypedDataImporter>> {
    vec![
        Arc::new(materials::MaterialInstanceImporter),
        Arc::new(materials::MaterialShaderImporter),
        Arc::new(shape_profile::ShapeProfileImporter),
        Arc::new(tilesets3d::Tileset3DImporter),
        Arc::new(timeline::TimelineImporter),
    ]
}

pub(crate) fn register_unconditional_typed_data(registry: &mut impl ImporterRegistry) {
    for importer in unconditional_typed_data_importers() {
        registry.register_typed_data(importer);
    }
}

#[cfg(test)]
struct TestTypedDataRegistry {
    typed: TypedDataImporters,
}

#[cfg(test)]
impl ImporterRegistry for TestTypedDataRegistry {
    fn register_builtin(&mut self, _importer: impl Importer) {}

    fn register_typed_data(&mut self, importer: Arc<dyn TypedDataImporter>) {
        self.typed.insert(importer);
    }

    fn take_typed_data_importers(&mut self) -> TypedDataImporters {
        std::mem::take(&mut self.typed)
    }
}

#[cfg(test)]
impl AcaciaDataImporter {
    pub(crate) fn test_default() -> Self {
        let mut registry = TestTypedDataRegistry {
            typed: TypedDataImporters::reserved(),
        };
        register_unconditional_typed_data(&mut registry);
        Self::new(registry.typed)
    }
}

impl Importer for AcaciaDataImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            "acaciadata",
            ACACIADATA_IMPORTER_ALGORITHM,
            "acacia-core",
            ["acaciadata"],
            ImportStage::Aggregate,
        )
    }

    fn analyze(
        &self,
        request: &ImportAnalyzeRequest,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        self.typed.analyze(request)
    }

    fn settings_schema(&self) -> acacia_asset::ImporterSettingsSchema {
        acacia_asset::ImporterSettingsSchema::empty()
    }

    fn execute(
        &self,
        ctx: &ImportExecuteRequest,
        _progress: &mut dyn acacia_asset::ImportProgressSink,
    ) -> Result<ImportResult, AssetRegistryError> {
        self.typed.execute(ctx)
    }
}

#[cfg(test)]
#[path = "tests/acaciadata_importer/mod.rs"]
mod tests;

mod materials;
mod shape_profile;
mod tilesets3d;
mod timeline;
