use std::path::Path;

use acacia_asset::{AssetRegistry, ImportTarget, ProjectImportStore, ProjectImportWrite};
use acacia_core::AssetId;
use acacia_editor_protocol::startup::{StartupEvent, StartupProgress, StartupStep};
use acacia_import::{
    HostPluginRole, ImportBatchCancellation, ImportBatchCompletion, ImportBatchProgress, ImportOutcome,
    ProjectImportService, RegistryValidationMode,
};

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

/// What opening a project had to do about the editor's own import target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum EditorTargetHeal {
    /// The store holds current editor outputs, so the open reads them as is.
    AlreadyImported,
    /// The store held no manifest for any target. Importing one is the first
    /// import this project has ever had, not a gap worth remarking on.
    FirstImport { imported: usize },
    /// The store held manifests, but none for the editor. This is the case
    /// worth telling the user about: without the heal every imported asset
    /// would have resolved to nothing.
    ImportedForOtherTargetsOnly { imported: usize },
    /// The generation came from the tracked baseline, so the project has been
    /// imported before but never on this machine. The manifests are real and
    /// not one of the objects they name is here yet.
    FirstImportOnThisMachine { imported: usize },
    /// The editor target exists, but its inputs, importer, or output objects
    /// changed since the last import.
    RefreshedStale { imported: usize },
}

/// Prepare current imported outputs for the editor's own target.
///
/// A project imported by `acacia import` carries a manifest for the shipping
/// role it was asked for and nothing for the editor's target. The editor reads
/// only its own target, so on such a project every imported asset resolves to
/// nothing: the hierarchy expands into stubs and the viewport comes up empty.
/// Producing the missing manifest on open is what makes a CLI-imported project
/// openable at all. Existing manifests are checked through the import service
/// so source changes, importer upgrades, and missing objects refresh on open.
///
/// A store read from the tracked baseline heals too, manifest or not. The
/// baseline is the asset-id map plus the manifests describing it and nothing
/// else -- publishing one deliberately leaves the objects behind, because they
/// are rebuildable per machine and never tracked. So a fresh clone carries a
/// manifest for the editor's target whose every output is missing, and taking
/// that manifest as proof of an import left the open to fail later on the first
/// object it tried to read.
pub(crate) fn prepare_editor_target(
    service: &ProjectImportService,
    project_dir: &Path,
    progress: StartupProgress<'_>,
) -> Result<EditorTargetHeal, EditorProjectError> {
    progress(import_step("checking for changed assets"));
    let store = ProjectImportStore::open(project_dir)?;
    let from_baseline = store.is_baseline();
    let had_editor_target = !from_baseline && store.manifest(service.target()).is_some();
    if had_editor_target && service.stale_assets()?.is_empty() {
        return Ok(EditorTargetHeal::AlreadyImported);
    }
    let had_other_targets = store.has_manifests();
    drop(store);
    progress(import_step(if had_editor_target {
        "refreshing changed assets"
    } else if from_baseline {
        "first import on this machine"
    } else if had_other_targets {
        "first import for the editor"
    } else {
        "first import"
    }));
    let outcomes = import_all_reporting(service, progress)?;
    let imported = outcomes.iter().filter(|outcome| !outcome.is_skipped()).count();
    Ok(if had_editor_target {
        EditorTargetHeal::RefreshedStale { imported }
    } else if from_baseline {
        EditorTargetHeal::FirstImportOnThisMachine { imported }
    } else if had_other_targets {
        EditorTargetHeal::ImportedForOtherTargetsOnly { imported }
    } else {
        EditorTargetHeal::FirstImport { imported }
    })
}

fn import_step(detail: &str) -> StartupEvent {
    StartupEvent::Step {
        step: StartupStep::Import,
        detail: detail.to_owned(),
    }
}

/// Import every asset, reporting each one as it starts and as it finishes.
fn import_all_reporting(
    service: &ProjectImportService,
    progress: StartupProgress<'_>,
) -> Result<Vec<ImportOutcome>, EditorProjectError> {
    let mut done = 0;
    let mut total = None;
    let mut report = |event: ImportBatchProgress| {
        let action = match event {
            ImportBatchProgress::Planned { actions } => {
                total = Some(actions.len() as u64);
                return;
            }
            ImportBatchProgress::ActionStarted { action } => action,
            ImportBatchProgress::ActionCompleted {
                action,
                completed,
                total: planned,
                ..
            } => {
                done = completed as u64;
                total = Some(planned as u64);
                action
            }
            _ => return,
        };
        progress(StartupEvent::Item {
            done,
            total,
            label: action.source_path,
        });
    };
    let cancellation = ImportBatchCancellation::new();
    match service.import_all_with_progress(&cancellation, &mut report)? {
        ImportBatchCompletion::Published { outcomes, .. } => Ok(outcomes),
        ImportBatchCompletion::Cancelled => {
            unreachable!("a fresh import-all cancellation token cannot be cancelled")
        }
    }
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
