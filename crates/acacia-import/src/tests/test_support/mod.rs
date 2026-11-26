use std::path::Path;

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
