use std::fs;
use std::path::Path;

use acacia_asset::{
    AssetRegistryError, ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest,
    ImportProgressSink, ImportProgressUpdate, ImportResult, Importer, ImporterMetadata,
    ImporterSettingsSchema,
};

use super::{PACKAGE_PROGRESS_REPORTING, source_metadata};

pub(super) struct ProgressReportingImporter;

impl Importer for ProgressReportingImporter {
    fn metadata(&self) -> ImporterMetadata {
        source_metadata(
            "test-progress-reporting",
            PACKAGE_PROGRESS_REPORTING,
            &["progress"],
        )
    }

    fn settings_schema(&self) -> ImporterSettingsSchema {
        ImporterSettingsSchema::empty()
    }

    fn analyze(
        &self,
        _request: &ImportAnalyzeRequest,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        Ok(ImportAnalysis::new(self.metadata().algorithm_version)?)
    }

    fn execute(
        &self,
        request: &ImportExecuteRequest,
        progress: &mut dyn ImportProgressSink,
    ) -> Result<ImportResult, AssetRegistryError> {
        progress.report(
            ImportProgressUpdate::new("preparing", 1, Some(2))
                .expect("fixture progress must be valid"),
        );
        let output_path = request.output_path(request.asset_id());
        if let Some(parent) = Path::new(&output_path).parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&output_path, b"progress fixture")?;
        progress.report(
            ImportProgressUpdate::new("writing", 2, Some(2))
                .expect("fixture progress must be valid"),
        );
        Ok(ImportResult::single(
            request.asset_id(),
            "ProgressFixture",
            output_path,
            Vec::new(),
        ))
    }
}
