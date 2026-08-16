//! Standalone `import` CLI subcommand.
//!
//! Mirrors the import step inside `build` but is callable on its own so users
//! can iterate on assets without rebuilding the C# or shipping the binary.

use std::path::Path;

use acacia_asset::{ImportRole, ImportTarget};
use acacia_import::{HostPluginRole, ProjectImportService};

use crate::error::ImportCliError as CliError;

/// Import every asset under `<project>/assets/` for the exact target platform.
pub fn cmd_import(project: &Path, target_platform: &str) -> Result<(), CliError> {
    let asset_dir = project.join("assets");
    if !asset_dir.exists() {
        return Err(CliError::Other(format!(
            "no assets/ directory under {}",
            project.display()
        )));
    }
    let target = ImportTarget::standard(target_platform, ImportRole::Client)
        .map_err(|error| CliError::Other(error.to_string()))?;
    let import_service = ProjectImportService::open(project, HostPluginRole::Client, &target)?;
    let imported = import_project(&import_service)?;
    eprintln!("imported {} assets ({} target)", imported, target_platform);
    Ok(())
}

fn import_project(import_service: &ProjectImportService) -> Result<usize, CliError> {
    Ok(import_service.import_all()?.len())
}

#[cfg(all(test, feature = "import-worker-fixtures"))]
mod tests {
    use super::*;

    #[test]
    fn imports_assets_through_the_project_service() {
        let project = tempfile::tempdir().expect("project tempdir");
        std::fs::write(
            project.path().join("acacia.toml"),
            "[project]\nname = \"import-test\"\n\n[engine]\nversion = \"0.1.0\"\n\n[engine.packages]\nenabled = [\"acacia-rendering\"]\n",
        )
        .expect("write project manifest");
        let assets = project.path().join("assets");
        std::fs::create_dir_all(&assets).expect("create assets");
        std::fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../acacia-fbx/tests/fixtures/red_diffuse.png"),
            assets.join("red.png"),
        )
        .expect("copy image");
        let worker = std::env::var_os("ACACIA_IMPORT_FIXTURE_WORKER_PATH")
            .expect("ACACIA_IMPORT_FIXTURE_WORKER_PATH must name the exact fixture worker");
        let target =
            ImportTarget::standard("linux", ImportRole::Client).expect("test import target");
        let import_service = ProjectImportService::open_with_worker(
            project.path(),
            HostPluginRole::Client,
            &target,
            Path::new(&worker),
        )
        .expect("open fixture import service");

        assert_eq!(import_project(&import_service).expect("import assets"), 1);

        let store =
            acacia_asset::ProjectImportStore::open(project.path()).expect("open import store");
        assert!(store.manifest(&target).is_some());
        assert!(store.registry().lookup_by_path("assets/red.png").is_some());
    }
}
