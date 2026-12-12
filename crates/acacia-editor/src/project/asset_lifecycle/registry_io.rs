use std::path::Path;

use acacia_asset::{AssetRegistry, ImportTarget, ProjectImportStore, ProjectImportWrite};
use acacia_core::AssetId;
use acacia_import::{HostPluginRole, ProjectImportService, RegistryValidationMode};

use super::super::EditorProjectError;

pub(crate) fn project_import_service_for_project(
    project_dir: &Path,
    import_worker: Option<&Path>,
) -> Result<ProjectImportService, EditorProjectError> {
    let target = ImportTarget::default();
    // The editor target and the client host role are not in tension:
    // `HostPluginRole` only decides whether importer plugins are built for a
    // dedicated server, and the editor is not one. Every non-server role loads
    // the same importer set.
    project_import_service_for_project_target(project_dir, HostPluginRole::Client, &target, import_worker)
}

/// Open the import service the editor reads a project through.
///
/// The mode is `TolerateUnbound` because the editor's job is to open a project
/// and say what is wrong with it, not to refuse it. A registry entry bound to
/// an importer that no enabled package provides is a real limitation -- that
/// asset cannot be imported -- but it is a property of the project's package
/// set, not a corrupt store, and a project that ships one (a template, say)
/// must still be editable. The open reports the skipped assets instead. Every
/// other registry defect still fails the open.
pub(crate) fn project_import_service_for_project_target(
    project_dir: &Path,
    role: HostPluginRole,
    target: &ImportTarget,
    import_worker: Option<&Path>,
) -> Result<ProjectImportService, EditorProjectError> {
    let worker = import_worker.map(Path::to_path_buf);
    #[cfg(any(test, feature = "import-worker-fixtures"))]
    let worker = worker.or_else(|| Some(fixture_worker_executable()));
    let control = acacia_import::ImportPreparationControl {
        worker,
        ..acacia_import::ImportPreparationControl::default()
    };
    let service = ProjectImportService::open_with_managed_importers(
        project_dir,
        role,
        target,
        RegistryValidationMode::TolerateUnbound,
        control,
        super::super::managed_importers::managed_importer_runtime(project_dir)?,
    )?;
    #[cfg(feature = "import-worker-fixtures")]
    if std::env::var_os("ACACIA_BENCH_RUN").is_some() {
        let store = ProjectImportStore::open(project_dir)?;
        if store.is_baseline() || store.manifest(service.target()).is_none() || !service.stale_assets()?.is_empty() {
            return Err(std::io::Error::other(
                "the benchmark build must prepare current editor import outputs before execution",
            )
            .into());
        }
    }
    Ok(service)
}

/// Locate the prebuilt import fixture worker.
///
/// Cargo cannot build one package's binary as a prerequisite of another
/// package's tests, so the worker is staged out of band and named by
/// `ACACIA_IMPORT_FIXTURE_WORKER_PATH`. The verify harness sets that variable
/// per step; a bare `cargo test -p acacia-editor` does not, and `cfg(test)`
/// alone routes every project-opening test through here.
///
/// The fallback names the harness's dedicated target directory rather than
/// `target/debug`, which would be the obvious choice and is the wrong one. A
/// worker at `target/debug/acacia-import-worker` is whatever the last build
/// left there, and an ordinary build compiles it *without*
/// `import-worker-fixtures` -- same file name, no fixture importers, so it
/// starts and handshakes and only then fails to import. The dedicated
/// directory is written by one command that always passes the feature, so what
/// it holds can be stale but is never the wrong worker.
#[cfg(any(test, feature = "import-worker-fixtures"))]
pub fn fixture_worker_executable() -> std::path::PathBuf {
    if let Some(configured) = std::env::var_os("ACACIA_IMPORT_FIXTURE_WORKER_PATH") {
        let executable = std::path::PathBuf::from(configured);
        assert!(
            executable.is_absolute(),
            "ACACIA_IMPORT_FIXTURE_WORKER_PATH must be absolute"
        );
        return executable;
    }
    let staged = staged_fixture_worker();
    assert!(
        staged.is_file(),
        "no import fixture worker available.\n\
         ACACIA_IMPORT_FIXTURE_WORKER_PATH is unset and nothing is staged at {}.\n\
         Stage it with:\n\
         cargo run -p acacia-dev-fixtures -- fixture import-worker\n\
         `just check` stages it and sets the variable for every step that needs it.",
        staged.display()
    );
    staged
}

/// The path `acacia-dev-fixtures` stages the fixture worker into, relative to
/// the workspace root. Owned by
/// `acacia_dev_fixtures::import_artifacts::IMPORT_FIXTURE_WORKER` and repeated
/// here because `acacia-dev-fixtures` is a harness, not a dependency. If
/// the two drift, this fallback stops finding a file and the assertion above
/// says exactly how to stage one -- it cannot start resolving something else.
#[cfg(any(test, feature = "import-worker-fixtures"))]
fn staged_fixture_worker() -> std::path::PathBuf {
    #[cfg(windows)]
    const STAGED: &str = "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker.exe";
    #[cfg(not(windows))]
    const STAGED: &str = "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker";

    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(std::path::Path::parent)
        .expect("crates/acacia-editor sits two directories below the workspace root")
        .join(STAGED)
}

pub(crate) fn register_project_source_asset(
    service: &ProjectImportService,
    registry: &mut AssetRegistry,
    relative_path: &str,
    type_name: impl Into<String>,
) -> Result<AssetId, EditorProjectError> {
    // A script crate's files belong to the crate, never to the registry: the
    // asset scan prunes them and no importer claims them.
    if super::in_script_crate(service, relative_path)? {
        return Err(EditorProjectError::SourceInScriptCrate(relative_path.to_owned()));
    }
    let type_name = type_name.into();
    let source_path = Path::new(relative_path);
    if service.has_importer_for_file(source_path)? {
        Ok(service.register_imported_source(registry, relative_path, type_name)?)
    } else {
        Ok(registry.register_authored_source(relative_path, type_name)?)
    }
}

pub(crate) fn validate_asset_registry_for_project(
    service: &ProjectImportService,
    registry: &AssetRegistry,
) -> Result<(), EditorProjectError> {
    service.validate_registry(registry)?;
    Ok(())
}

fn ensure_project_import_generation(project_dir: &Path) -> Result<acacia_asset::Sha256Digest, EditorProjectError> {
    let store = ProjectImportStore::open(project_dir)?;
    if let Some(generation) = store.generation_sha256() {
        return Ok(generation.clone());
    }
    let store = ProjectImportStore::begin_write(project_dir)?.commit()?;
    store
        .generation_sha256()
        .cloned()
        .ok_or_else(|| EditorProjectError::InvalidPath(project_dir.display().to_string()))
}

pub(crate) fn begin_journaled_asset_write(
    project_dir: &Path,
) -> Result<(ProjectImportWrite, acacia_asset::Sha256Digest), EditorProjectError> {
    ensure_project_import_generation(project_dir)?;
    let write = ProjectImportStore::begin_write(project_dir)?;
    let generation = write
        .base_generation_sha256()
        .cloned()
        .ok_or_else(|| EditorProjectError::InvalidPath(project_dir.display().to_string()))?;
    Ok((write, generation))
}

pub(crate) fn committed_generation(
    store: &ProjectImportStore,
) -> Result<acacia_asset::Sha256Digest, EditorProjectError> {
    store
        .generation_sha256()
        .cloned()
        .ok_or_else(|| EditorProjectError::InvalidPath(store.root().display().to_string()))
}

pub(crate) fn commit_project_asset_write(
    service: &ProjectImportService,
    write: ProjectImportWrite,
) -> Result<ProjectImportStore, EditorProjectError> {
    validate_asset_registry_for_project(service, write.registry())?;
    Ok(write.commit()?)
}
