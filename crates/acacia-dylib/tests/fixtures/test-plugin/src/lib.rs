use std::path::PathBuf;

use acacia::editor::assets::{
    AssetRegistryError, ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest,
    ImportProgressSink, ImportResult, ImportStage, Importer, ImporterMetadata,
    ImporterSettingsSchema,
};
use acacia::plugin::{export_plugin, set_last_error};
// The fixture exports its importer manifest beside its own export table, which
// `#[asset_importer]` cannot share, so it builds the manifest with the
// `acacia-dylib` type the attribute expands to.
use acacia_dylib::native_importer::{NativeImporterExport, NativeImporterManifest};

include!("test_plugin_exports.rs");

#[unsafe(no_mangle)]
pub extern "C" fn add(a: i32, b: i32) -> i32 {
    a + b
}

#[unsafe(no_mangle)]
pub extern "C" fn get_value() -> i32 {
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn record_error() -> i32 {
    set_last_error("test-plugin failure");
    -1
}

#[derive(Default)]
struct FixtureImporter;

impl Importer for FixtureImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            "fixture-native",
            "1",
            "fixture-package",
            ["fixture"],
            ImportStage::Source,
        )
    }

    fn settings_schema(&self) -> ImporterSettingsSchema {
        ImporterSettingsSchema::empty()
    }

    fn analyze(
        &self,
        request: &ImportAnalyzeRequest,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        Ok(
            ImportAnalysis::new(format!("fixture:{}", request.source_path()))?
                .with_source_inputs(vec![PathBuf::from(format!(
                    "{}.dependency",
                    request.source_path()
                ))])?
                .with_resolved_asset_references(request, ["project://assets/dependency.fixture"])?,
        )
    }

    fn execute(
        &self,
        request: &ImportExecuteRequest,
        _progress: &mut dyn ImportProgressSink,
    ) -> Result<ImportResult, AssetRegistryError> {
        let output_path = request.output_path(request.asset_id());
        let source = std::fs::read(request.source_path())?;
        std::fs::write(&output_path, source)?;
        Ok(ImportResult::single(
            request.asset_id(),
            "FixtureNativeAsset",
            output_path,
            request
                .asset_dependencies()
                .iter()
                .map(|dependency| dependency.asset_id())
                .collect(),
        ))
    }
}

static IMPORTER: NativeImporterExport<FixtureImporter> = NativeImporterExport::new();

#[unsafe(no_mangle)]
pub extern "C-unwind" fn _acacia_importers() -> NativeImporterManifest {
    IMPORTER.manifest()
}

export_plugin! {
    name: "test_plugin",
    version: "0.1.0",
    exports: TEST_PLUGIN_EXPORTS,
}
