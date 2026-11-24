//! Typed `.acaciadata` importer.
//!
//! Authored TOML is read only during import. The source's `type` header
//! selects the importer registered for that type; every other type is baked
//! into the runtime binary-value format.

use std::fs;
use std::sync::Arc;

use acacia_asset::{
    AssetRegistryError, ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest, ImportResult,
    ImportStage, Importer, ImporterMetadata,
};
#[cfg(feature = "acacia-graph")]
use acacia_graph::GraphCompilerRegistry;

use acacia_import_core::ImporterRegistry;
use acacia_import_core::source::AcaciaDataSource;
use acacia_import_core::typed;
use acacia_import_core::typed_data::{
    self, ACACIADATA_IMPORTER_ALGORITHM, TypedDataImporter, TypedDataImporters,
};

pub struct AcaciaDataImporter {
    typed: TypedDataImporters,
}

impl AcaciaDataImporter {
    pub(crate) fn new(typed: TypedDataImporters) -> Self {
        Self { typed }
    }

    /// Attach the domain compilers that bake authored `Graph` sources. The
    /// `.acaciadata` envelope always reserves `Graph`; supplying compilers here
    /// selects which domains can actually be compiled to runtime assets.
    #[cfg(feature = "acacia-graph")]
    pub fn with_graph_compilers(mut self, compilers: GraphCompilerRegistry) -> Self {
        self.typed
            .insert(Arc::new(crate::acaciadata_graph::GraphImporter::new(
                compilers,
            )));
        self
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

#[cfg(feature = "acacia-audio")]
pub(crate) fn register_audio_typed_data(registry: &mut impl ImporterRegistry) {
    for importer in audio::importers() {
        registry.register_typed_data(importer);
    }
}

#[cfg(feature = "acacia-tilemap3d")]
pub(crate) fn register_tilemap3d_typed_data(registry: &mut impl ImporterRegistry) {
    registry.register_typed_data(tiledata3d::tile_data_3d());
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
    pub(crate) fn test_with_packages(
        tilemap3d_enabled: bool,
        rendering3d_enabled: bool,
        audio_enabled: bool,
    ) -> Self {
        let mut registry = TestTypedDataRegistry {
            typed: TypedDataImporters::reserved(),
        };
        for importer in unconditional_typed_data_importers() {
            registry.typed.insert(importer);
        }
        #[cfg(feature = "acacia-tilemap3d")]
        if tilemap3d_enabled {
            registry.typed.insert(tiledata3d::tile_data_3d());
        }
        #[cfg(not(feature = "acacia-tilemap3d"))]
        let _ = tilemap3d_enabled;
        #[cfg(feature = "acacia-rendering3d")]
        if rendering3d_enabled {
            acacia_rendering3d_import::register(&mut registry);
        }
        #[cfg(not(feature = "acacia-rendering3d"))]
        let _ = rendering3d_enabled;
        #[cfg(feature = "acacia-audio")]
        if audio_enabled {
            for importer in audio::importers() {
                registry.typed.insert(importer);
            }
        }
        #[cfg(not(feature = "acacia-audio"))]
        let _ = audio_enabled;
        Self::new(registry.typed)
    }

    pub(crate) fn test_default() -> Self {
        let importer = Self::test_with_packages(true, true, true);
        #[cfg(feature = "acacia-graph")]
        {
            importer.with_graph_compilers(GraphCompilerRegistry::new())
        }
        #[cfg(not(feature = "acacia-graph"))]
        importer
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
        let text = fs::read_to_string(request.source_path())?;
        let source = AcaciaDataSource::parse(request.source_path(), &text)?;
        let type_name = source.type_name()?;
        match self.typed.get(&type_name) {
            Some(importer) => importer.analyze(request, source),
            None => typed_data::import_analysis(&format!("type:{type_name}")),
        }
    }

    fn settings_schema(&self) -> acacia_asset::ImporterSettingsSchema {
        acacia_asset::ImporterSettingsSchema::empty()
    }

    fn execute(
        &self,
        ctx: &ImportExecuteRequest,
        _progress: &mut dyn acacia_asset::ImportProgressSink,
    ) -> Result<ImportResult, AssetRegistryError> {
        let text = fs::read_to_string(ctx.source_path())?;
        let source = AcaciaDataSource::parse(ctx.source_path(), &text)?;
        let type_name = source.type_name()?;
        match self.typed.get(&type_name) {
            Some(importer) => importer.execute(ctx, source),
            None => typed::bake_typed_acaciadata(ctx, type_name, source),
        }
    }
}

#[cfg(test)]
#[path = "tests/acaciadata_importer/mod.rs"]
mod tests;

#[cfg(feature = "acacia-audio")]
mod audio;
mod materials;
mod shape_profile;
#[cfg(feature = "acacia-tilemap3d")]
mod tiledata3d;
mod tilesets3d;
mod timeline;
