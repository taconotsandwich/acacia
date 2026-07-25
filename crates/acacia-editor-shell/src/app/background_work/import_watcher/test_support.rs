use std::path::{Path, PathBuf};

use acacia_import::{HostPluginRole, ProjectImportService};

pub(super) fn fixture_project_import_service(project_dir: &Path) -> ProjectImportService {
    let executable = PathBuf::from(
        std::env::var_os("ACACIA_IMPORT_FIXTURE_WORKER_PATH")
            .expect("ACACIA_IMPORT_FIXTURE_WORKER_PATH must name the fixture worker"),
    );
    ProjectImportService::open_with_worker(
        project_dir,
        HostPluginRole::Client,
        &acacia_asset::ImportTarget::default(),
        &executable,
    )
    .expect("open fixture-backed project import service")
}
