use std::path::Path;

#[cfg(all(
    feature = "import-worker-fixtures",
    feature = "acacia-animation2d",
    feature = "acacia-animation3d"
))]
use acacia_asset::ImportTarget;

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
