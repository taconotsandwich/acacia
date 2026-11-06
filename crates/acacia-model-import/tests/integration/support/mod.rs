use std::path::Path;

use acacia_asset::{
    AssetKey, ImportActionIdentity, ImportExecuteRequest, ImportPrimaryInput, ImportTarget,
    ImporterActionIdentity, ImporterImplementation, ImporterSettings, hash_bytes,
};
use acacia_core::AssetId;

pub fn execute_request(
    asset_id: AssetId,
    source_key: AssetKey,
    source_path: &str,
    asset_root: &str,
    settings: ImporterSettings,
    target: ImportTarget,
    output_dir: &Path,
) -> ImportExecuteRequest {
    let identity = ImportActionIdentity::new(
        ImportPrimaryInput::new(asset_id, source_key, hash_bytes(source_path.as_bytes())).unwrap(),
        Vec::new(),
        Vec::new(),
        settings,
        target,
        ImporterActionIdentity::new(
            "model-test",
            "test",
            "test",
            "acacia-model-import",
            "acacia-test-engine",
            ImporterImplementation::BuiltIn,
        )
        .unwrap(),
    )
    .unwrap();
    ImportExecuteRequest::new(
        identity,
        source_path,
        output_dir.to_string_lossy(),
        asset_root,
    )
    .unwrap()
}
