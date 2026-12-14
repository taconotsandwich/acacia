#![allow(dead_code)]

use std::path::{Path, PathBuf};

use acacia_asset::ImportTarget;
use acacia_import::{
    HostPluginRole, ImporterRegistry, ProjectImportService, WorkerPoolConfig, start_importer_registry_fixture,
    start_project_import_service_fixture,
};
use acacia_import_protocol::WorkerInitialization;

const TEST_ENGINE_IDENTITY: &str = "acacia-test-engine";

pub(crate) fn fixture_importer_registry(target: ImportTarget, engine_packages: &[&str]) -> ImporterRegistry {
    start_importer_registry_fixture(&fixture_worker_path(), &initialization(target, engine_packages))
        .expect("start fixture importer registry")
}

pub(crate) fn import_service(
    project_root: &Path,
    target: ImportTarget,
    engine_packages: &[&str],
) -> ProjectImportService {
    import_service_with_config(project_root, target, engine_packages, WorkerPoolConfig::default())
}

pub(crate) fn import_service_with_config(
    project_root: &Path,
    target: ImportTarget,
    engine_packages: &[&str],
    config: WorkerPoolConfig,
) -> ProjectImportService {
    start_project_import_service_fixture(
        project_root,
        &fixture_worker_path(),
        &initialization(target, engine_packages),
        config,
    )
    .expect("start fixture project import service")
}

fn initialization(target: ImportTarget, engine_packages: &[&str]) -> WorkerInitialization {
    let engine_packages = std::iter::once("acacia-core")
        .chain(engine_packages.iter().copied())
        .map(str::to_string)
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    WorkerInitialization::new(TEST_ENGINE_IDENTITY, target, engine_packages, Vec::new())
        .expect("valid fixture worker initialization")
}

/// The `acacia-import-worker` Cargo built for this test target.
///
/// `main.rs` gates this module on `import-worker-fixtures`, which implies the
/// bin's `required-features`, so Cargo builds the worker in the same invocation
/// and hands integration tests its exact path at compile time.
pub(crate) fn fixture_worker_path() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_acacia-import-worker"))
}

pub(crate) fn project_import_service(
    project_dir: &Path,
    role: HostPluginRole,
    target: &ImportTarget,
) -> ProjectImportService {
    ProjectImportService::open_with_worker(project_dir, role, target, &fixture_worker_path())
        .expect("start project fixture import service")
}
