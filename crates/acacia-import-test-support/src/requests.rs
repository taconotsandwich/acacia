use std::collections::BTreeMap;
use std::path::Path;

use acacia_asset::{
    AssetKey, ImportActionIdentity, ImportAnalyzeRequest, ImportExecuteRequest, ImportPrimaryInput,
    ImportTarget, ImporterActionIdentity, ImporterImplementation, ImporterSettings, hash_file,
};
use acacia_core::AssetId;

pub fn execute_request(
    asset_id: AssetId,
    source_path: impl Into<String>,
    output_dir: impl Into<String>,
    settings: ImporterSettings,
) -> ImportExecuteRequest {
    let source_path = source_path.into();
    let asset_root = Path::new(&source_path)
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .to_string_lossy()
        .to_string();
    execute_request_for(
        asset_id,
        source_path,
        output_dir,
        asset_root,
        settings,
        ImportTarget::default(),
    )
}

pub fn execute_request_for(
    asset_id: AssetId,
    source_path: impl Into<String>,
    output_dir: impl Into<String>,
    asset_root: impl Into<String>,
    settings: ImporterSettings,
    target: ImportTarget,
) -> ImportExecuteRequest {
    let source_path = Path::new(&source_path.into())
        .canonicalize()
        .expect("canonical test source")
        .to_string_lossy()
        .into_owned();
    let asset_root = Path::new(&asset_root.into())
        .canonicalize()
        .expect("canonical test asset root")
        .to_string_lossy()
        .into_owned();
    let relative_source = Path::new(&source_path)
        .strip_prefix(Path::new(&asset_root))
        .expect("test source must be below its asset root");
    let relative_source = relative_source
        .to_str()
        .expect("test source path must be UTF-8");
    #[cfg(not(windows))]
    assert!(
        !relative_source.contains('\\'),
        "test source path must not contain a Unix backslash"
    );
    #[cfg(windows)]
    let relative_source = relative_source.replace('\\', "/");
    let source_key = AssetKey::project(format!("assets/{relative_source}")).unwrap();
    let primary = ImportPrimaryInput::new(
        asset_id,
        source_key,
        hash_file(Path::new(&source_path)).expect("hash test source"),
    )
    .unwrap();
    let importer = ImporterActionIdentity::new(
        "test.fixture",
        "test",
        "test-fixture",
        "acacia-core",
        "acacia-test-engine",
        ImporterImplementation::BuiltIn,
    )
    .unwrap();
    let action =
        ImportActionIdentity::new(primary, Vec::new(), Vec::new(), settings, target, importer)
            .unwrap();
    ImportExecuteRequest::new(action, source_path, output_dir, asset_root).unwrap()
}

pub fn analyze_request(
    source_path: impl Into<String>,
    asset_dir: impl Into<String>,
) -> ImportAnalyzeRequest {
    let asset_id = AssetId::new();
    let source_key = AssetKey::project(format!("assets/test-{asset_id}.source")).unwrap();
    ImportAnalyzeRequest::new(
        asset_id,
        source_key.clone(),
        source_path,
        asset_dir,
        ImporterSettings::empty(),
        ImportTarget::default(),
        BTreeMap::from([(source_key, asset_id)]),
    )
    .unwrap()
}
