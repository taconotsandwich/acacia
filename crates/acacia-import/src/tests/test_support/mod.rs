//! Request builders shared by the crate's unit tests.

#[cfg(any(feature = "acacia-tilemap", feature = "acacia-graph"))]
use std::collections::BTreeMap;
use std::path::Path;

#[cfg(any(feature = "acacia-tilemap", feature = "acacia-graph"))]
use acacia_asset::ImportAnalyzeRequest;
use acacia_asset::{
    hash_file, AssetKey, ImportActionIdentity, ImportExecuteRequest, ImportPrimaryInput,
    ImportTarget, ImporterActionIdentity, ImporterImplementation, ImporterSettings,
};
use acacia_core::AssetId;

/// The full-featured worker staged by the verify recipes, independent of the
/// feature selection used to compile these library tests.
#[cfg(feature = "import-worker-fixtures")]
pub(crate) fn fixture_worker_path() -> std::path::PathBuf {
    let candidate = std::env::var_os("ACACIA_IMPORT_FIXTURE_WORKER_PATH")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../target/acacia-dev/import-fixture-worker/debug")
                .join(format!(
                    "acacia-import-worker{}",
                    std::env::consts::EXE_SUFFIX
                ))
        });
    assert!(
        candidate.is_absolute(),
        "ACACIA_IMPORT_FIXTURE_WORKER_PATH must be absolute"
    );
    crate::worker::validate_worker_executable(candidate).unwrap_or_else(|error| {
        panic!(
            "{error}\nstage the full fixture worker with \
             `just verify import-fixture-worker`, or set \
             ACACIA_IMPORT_FIXTURE_WORKER_PATH to its absolute path"
        )
    })
}

#[cfg(all(
    feature = "import-worker-fixtures",
    feature = "acacia-animation2d",
    feature = "acacia-animation3d"
))]
pub(crate) fn fixture_importer_registry(
    target: ImportTarget,
    engine_packages: &[&str],
) -> crate::registry::ImporterRegistry {
    let executable = fixture_worker_path();
    let packages = std::iter::once("acacia-core")
        .chain(engine_packages.iter().copied())
        .map(str::to_string)
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    let initialization = acacia_import_protocol::WorkerInitialization::new(
        "acacia-test-engine",
        target,
        packages,
        Vec::new(),
    )
    .expect("fixture worker initialization");
    crate::registry::ImporterRegistry::start_worker(
        &executable,
        &initialization,
        crate::ImportPreparationControl::default(),
    )
    .expect("start fixture importer registry")
}

pub(crate) fn execute_request(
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

pub(crate) fn execute_request_for(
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

#[cfg(any(feature = "acacia-tilemap", feature = "acacia-graph"))]
pub(crate) fn analyze_request(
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
