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

/// The `acacia-import-worker` Cargo built for this test run.
///
/// `import-worker-fixtures` implies the bin's `required-features`, so Cargo's
/// default `cargo test` target selection builds the worker in the same
/// invocation and uplifts it into the profile directory. The unit-test
/// executable runs one level below that, out of `deps`, and Cargo sets
/// `CARGO_BIN_EXE_*` only for integration tests, so the path is derived from
/// the running test executable instead. A run narrowed to `--lib` selects no
/// bin at all; that is the case the panic below tells you how to repair.
///
/// `worker::resolve_worker_executable` is the shipped rule and deliberately not
/// reused here: it looks for the worker beside the host, which is where an
/// installed bundle puts it but one directory below where Cargo puts it. Only
/// the validation half is shared.
#[cfg(feature = "import-worker-fixtures")]
pub(crate) fn fixture_worker_path() -> std::path::PathBuf {
    let host = std::env::current_exe().expect("locate the running test executable");
    let directory = host
        .parent()
        .unwrap_or_else(|| panic!("test executable `{}` has no directory", host.display()));
    let profile = if directory.file_name() == Some(std::ffi::OsStr::new("deps")) {
        directory.parent().unwrap_or(directory)
    } else {
        directory
    };
    let candidate = profile.join(format!(
        "acacia-import-worker{}",
        std::env::consts::EXE_SUFFIX
    ));
    crate::worker::validate_worker_executable(candidate).unwrap_or_else(|error| {
        panic!(
            "{error}\nbuild it with `cargo build -p acacia-import --bin acacia-import-worker \
             --features import-worker-fixtures`, or run the whole suite with `cargo test -p \
             acacia-import --features import-worker-fixtures` so Cargo builds it for you"
        )
    })
}

#[cfg(feature = "import-worker-fixtures")]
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
