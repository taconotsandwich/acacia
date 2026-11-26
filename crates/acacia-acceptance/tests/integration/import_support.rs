use std::path::{Path, PathBuf};

use acacia_asset::ImportTarget;
use acacia_import::{
    HostPluginRole, ImporterRegistry, ProjectImportService, WorkerPoolConfig,
    start_importer_registry_fixture, start_project_import_service_fixture,
};
use acacia_import_protocol::WorkerInitialization;

const TEST_ENGINE_IDENTITY: &str = "acacia-test-engine";

pub(crate) fn import_service(
    project_root: &Path,
    target: ImportTarget,
    engine_packages: &[&str],
) -> ProjectImportService {
    let initialization = initialization(target, engine_packages);
    start_project_import_service_fixture(
        project_root,
        &fixture_worker_path(),
        &initialization,
        WorkerPoolConfig::default(),
    )
    .expect("start fixture project import service")
}

pub(crate) fn fixture_importer_registry(
    target: ImportTarget,
    engine_packages: &[&str],
) -> ImporterRegistry {
    let initialization = initialization(target, engine_packages);
    start_importer_registry_fixture(&fixture_worker_path(), &initialization)
        .expect("start fixture importer registry")
}

pub(crate) fn project_import_service(
    project_dir: &Path,
    role: HostPluginRole,
    target: &ImportTarget,
) -> ProjectImportService {
    ProjectImportService::open_with_worker(project_dir, role, target, &fixture_worker_path())
        .expect("start project fixture import service")
}

pub(crate) fn fixture_worker_path() -> PathBuf {
    let candidate = std::env::var_os("ACACIA_IMPORT_FIXTURE_WORKER_PATH")
        .map(PathBuf::from)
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
    candidate
}

fn initialization(target: ImportTarget, engine_packages: &[&str]) -> WorkerInitialization {
    let packages = std::iter::once("acacia-core")
        .chain(engine_packages.iter().copied())
        .map(str::to_owned)
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    WorkerInitialization::new(TEST_ENGINE_IDENTITY, target, packages, Vec::new())
        .expect("valid fixture worker initialization")
}
