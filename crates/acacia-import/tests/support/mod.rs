#![allow(dead_code)]

use std::path::{Path, PathBuf};

use acacia_asset::ImportTarget;
use acacia_import::{
    start_project_import_service_fixture, HostPluginRole, ProjectImportService, WorkerPoolConfig,
};
use acacia_import_protocol::WorkerInitialization;

const FIXTURE_WORKER_PATH_ENV: &str = "ACACIA_IMPORT_FIXTURE_WORKER_PATH";
const TEST_ENGINE_IDENTITY: &str = "acacia-test-engine";

pub(crate) fn import_service(
    project_root: &Path,
    target: ImportTarget,
    engine_packages: &[&str],
) -> ProjectImportService {
    import_service_with_config(
        project_root,
        target,
        engine_packages,
        WorkerPoolConfig::default(),
    )
}

pub(crate) fn import_service_with_config(
    project_root: &Path,
    target: ImportTarget,
    engine_packages: &[&str],
    config: WorkerPoolConfig,
) -> ProjectImportService {
    let executable = fixture_worker_path();
    let engine_packages = std::iter::once("acacia-core")
        .chain(engine_packages.iter().copied())
        .map(str::to_string)
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    let initialization =
        WorkerInitialization::new(TEST_ENGINE_IDENTITY, target, engine_packages, Vec::new())
            .expect("valid fixture worker initialization");
    start_project_import_service_fixture(project_root, &executable, &initialization, config)
        .expect("start fixture project import service")
}

pub(crate) fn fixture_worker_path() -> PathBuf {
    let executable = std::env::var_os(FIXTURE_WORKER_PATH_ENV).unwrap_or_else(|| {
        panic!("{FIXTURE_WORKER_PATH_ENV} must name the exact import-worker fixture executable")
    });
    Path::new(&executable).to_path_buf()
}

pub(crate) fn project_import_service(
    project_dir: &Path,
    role: HostPluginRole,
    target: &ImportTarget,
) -> ProjectImportService {
    ProjectImportService::open_with_worker(project_dir, role, target, &fixture_worker_path())
        .expect("start project fixture import service")
}
