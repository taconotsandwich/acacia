use acacia::{
    editor::assets::{
        AssetRegistryError, ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest, ImportProgressSink,
        ImportResult, Importer, ImporterMetadata, ImporterSettingsSchema,
    },
    plugin::{PluginExport, asset_importer},
};

#[derive(Default)]
struct ProbeImporter;

#[asset_importer]
impl Importer for ProbeImporter {
    fn metadata(&self) -> ImporterMetadata {
        unimplemented!()
    }

    fn settings_schema(&self) -> ImporterSettingsSchema {
        unimplemented!()
    }

    fn analyze(&self, _request: &ImportAnalyzeRequest) -> Result<ImportAnalysis, AssetRegistryError> {
        unimplemented!()
    }

    fn execute(
        &self,
        _request: &ImportExecuteRequest,
        _progress: &mut dyn ImportProgressSink,
    ) -> Result<ImportResult, AssetRegistryError> {
        unimplemented!()
    }
}

fn main() {
    let _ = std::any::TypeId::of::<ImporterMetadata>();
    let _ = std::any::TypeId::of::<PluginExport>();
}
