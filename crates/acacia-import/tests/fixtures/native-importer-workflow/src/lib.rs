use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use acacia::editor::assets::{
    AssetRegistryError, ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest,
    ImportProgressSink, ImportResult, ImportStage, Importer, ImporterMetadata,
    ImporterSettingsSchema,
};
use acacia::plugin::asset_importer;

static ANALYZED: AtomicBool = AtomicBool::new(false);

#[derive(Default)]
struct WorkflowImporter;

#[asset_importer]
impl Importer for WorkflowImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            "test.native-workflow",
            "1",
            "native-importer-workflow",
            ["nwf"],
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
        ANALYZED.store(true, Ordering::Release);
        Ok(ImportAnalysis::new(format!(
            "native-workflow:{}:{}",
            std::process::id(),
            request.source_path()
        ))?
        .with_source_inputs(vec![PathBuf::from(format!(
            "{}.meta",
            request.source_path()
        ))])?)
    }

    fn execute(
        &self,
        request: &ImportExecuteRequest,
        _progress: &mut dyn ImportProgressSink,
    ) -> Result<ImportResult, AssetRegistryError> {
        if !ANALYZED.load(Ordering::Acquire) {
            return Err(AssetRegistryError::Import(
                "execute action ran before analyze".to_owned(),
            ));
        }

        let source = std::fs::read(request.source_path())?;
        if source == b"abort-worker" {
            std::process::abort();
        }
        let output_path = request.output_path(request.asset_id());
        std::fs::write(&output_path, source)?;

        Ok(ImportResult::single(
            request.asset_id(),
            "NativeWorkflowAsset",
            output_path,
            Vec::new(),
        ))
    }
}
