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

use registry::TypedDataImporters;
#[cfg(feature = "acacia-graph")]
pub(crate) use registry::{TypedDataImporter, import_analysis};
#[cfg(feature = "acacia-graph")]
pub(crate) use source::AcaciaDataSource;
#[cfg(not(feature = "acacia-graph"))]
use source::AcaciaDataSource;

const ACACIADATA_IMPORTER_ALGORITHM: &str = "binary-value-typed-payload-canonical-output-material-binding-visibility-tiledata3d-source-lighting-streamable-clips";

pub struct AcaciaDataImporter {
    typed: TypedDataImporters,
}

impl AcaciaDataImporter {
    /// The importer of the built-in types, with the types of the packages it
    /// names enabled. `Graph` stays reserved even with no domain compilers: an
    /// unmatched domain fails with an explicit error rather than copying the
    /// topology through.
    pub fn for_packages(
        animation2d_enabled: bool,
        animation3d_enabled: bool,
        tilemap3d_enabled: bool,
        rendering3d_enabled: bool,
        audio_enabled: bool,
    ) -> Self {
        let mut typed = TypedDataImporters::default();
        typed.insert(Arc::new(materials::MaterialInstanceImporter));
        typed.insert(Arc::new(materials::MaterialShaderImporter));
        typed.insert(Arc::new(shape_profile::ShapeProfileImporter));
        typed.insert(Arc::new(tilesets3d::Tileset3DImporter));
        typed.insert(tiledata3d::tile_data_3d(tilemap3d_enabled));
        for importer in lighting::lighting_data(rendering3d_enabled) {
            typed.insert(importer);
        }
        typed.insert(animation_clips::sprite_animation_clip(animation2d_enabled));
        typed.insert(animation_clips::animation_clip_3d(animation3d_enabled));
        typed.insert(retarget::retarget_map(animation3d_enabled));
        typed.insert(montage::montage(animation3d_enabled));
        typed.insert(motion_database::motion_database(animation3d_enabled));
        typed.insert(Arc::new(timeline::TimelineImporter));
        for importer in audio::importers(audio_enabled) {
            typed.insert(importer);
        }
        #[cfg(feature = "acacia-graph")]
        typed.insert(Arc::new(crate::acaciadata_graph::GraphImporter::new(
            GraphCompilerRegistry::new(),
        )));
        #[cfg(not(feature = "acacia-graph"))]
        typed.insert(Arc::new(registry::UnavailableTypedData {
            type_name: "Graph",
            package: "acacia-graph",
        }));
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

impl Default for AcaciaDataImporter {
    fn default() -> Self {
        Self::for_packages(
            cfg!(feature = "acacia-animation2d"),
            cfg!(feature = "acacia-animation3d"),
            cfg!(feature = "acacia-tilemap3d"),
            cfg!(feature = "acacia-rendering3d"),
            cfg!(feature = "acacia-audio"),
        )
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
            None => registry::import_analysis(&format!("type:{type_name}")),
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

mod animation_clips;
mod audio;
#[cfg(any(feature = "acacia-animation2d", feature = "acacia-animation3d"))]
mod authored_enum;
mod lighting;
mod materials;
mod montage;
mod motion_database;
mod registry;
mod retarget;
mod shape_profile;
mod source;
mod tiledata3d;
mod tilesets3d;
mod timeline;
mod typed;
