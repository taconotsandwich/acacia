use acacia_asset::{
    AssetRegistryError, ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest, ImportResult,
};
use acacia_import_core::source::AcaciaDataSource;
use acacia_import_core::typed_data::TypedDataImporter;

pub(crate) fn analyze(
    importer: &impl TypedDataImporter,
    request: &ImportAnalyzeRequest,
) -> Result<ImportAnalysis, AssetRegistryError> {
    let text = std::fs::read_to_string(request.source_path())?;
    let source = AcaciaDataSource::parse(request.source_path(), &text)?;
    importer.analyze(request, source)
}

pub(crate) fn execute(
    importer: &impl TypedDataImporter,
    request: &ImportExecuteRequest,
) -> Result<ImportResult, AssetRegistryError> {
    let text = std::fs::read_to_string(request.source_path())?;
    let source = AcaciaDataSource::parse(request.source_path(), &text)?;
    importer.execute(request, source)
}
