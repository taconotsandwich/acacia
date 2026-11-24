use super::*;

fn analyze(
    request: &acacia_asset::ImportAnalyzeRequest,
) -> Result<acacia_asset::ImportAnalysis, acacia_asset::AssetRegistryError> {
    crate::test_support::analyze(&AnimationClip3DImporter, request)
}

fn execute(
    request: &acacia_asset::ImportExecuteRequest,
) -> Result<acacia_asset::ImportResult, acacia_asset::AssetRegistryError> {
    crate::test_support::execute(&AnimationClip3DImporter, request)
}

mod authored_enum;
mod authored_values;
mod clip_compression;
