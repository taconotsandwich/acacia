use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use acacia_asset::{ImporterImplementation, ProjectImportStore};
use acacia_import::{
    ImportBatchCancellation, ImportOptions, ManagedImporterPinError, ManagedImporterRuntime, ProjectImportService,
};
use acacia_paths::install::InstallLayout;

use super::EditorProjectError;

/// User overrides an editor entry point reads from its environment once and
/// installs before it opens a project or starts the managed editor. Nothing
/// below the entry point reads these variables.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EnvOverrides {
    /// `ACACIA_EDITOR_DOTNET_DIR`: the managed editor build to load in place
    /// of the installed or workspace one, when it holds an editor build.
    pub editor_dotnet_dir: Option<PathBuf>,
}

static INSTALLED_OVERRIDES: OnceLock<EnvOverrides> = OnceLock::new();

impl EnvOverrides {
    pub const EDITOR_DOTNET_DIR: &'static str = "ACACIA_EDITOR_DOTNET_DIR";

    /// Read the overrides through `get`, which entry points back with
    /// `std::env::var_os` and tests with a closure over fixed values.
    pub fn read(get: impl Fn(&str) -> Option<OsString>) -> Self {
        Self {
            editor_dotnet_dir: get(Self::EDITOR_DOTNET_DIR).map(PathBuf::from),
        }
    }

    /// Make these the overrides for the rest of the process and return the
    /// ones in force. The managed editor is one CoreCLR session per process,
    /// so it loads one editor build: the first install wins.
    pub fn install(self) -> &'static EnvOverrides {
        INSTALLED_OVERRIDES.get_or_init(|| self)
    }
}

/// The managed editor build this process loads, after the installed
/// overrides.
pub fn resolve_editor_dotnet_dir() -> Option<PathBuf> {
    editor_dotnet_dir(
        INSTALLED_OVERRIDES
            .get()
            .and_then(|overrides| overrides.editor_dotnet_dir.as_deref()),
    )
}

/// The managed editor build to load: `configured` when it holds one, else the
/// installed bundle's, else the workspace's.
pub fn editor_dotnet_dir(configured: Option<&Path>) -> Option<PathBuf> {
    if let Some(path) = configured
        && is_editor_dotnet_dir(path)
    {
        return Some(path.to_owned());
    }
    let candidates = if let Some(bundle) = InstallLayout::current().as_ref().and_then(InstallLayout::bundle) {
        vec![bundle.dotnet_dir()]
    } else {
        let root = acacia_paths::engine_source_root();
        vec![
            root.join("target/dev-app.noindex/acacia.app/Contents/lib/dotnet"),
            root.join("target/dotnet/bin/Acacia.Editor/Debug/net10.0"),
        ]
    };
    candidates.into_iter().find(|path| is_editor_dotnet_dir(path))
}

fn is_editor_dotnet_dir(path: &Path) -> bool {
    path.join("Acacia.Editor.dll").is_file()
        && path.join("Acacia.Editor.runtimeconfig.json").is_file()
        && acacia_engine_packages::is_editor_managed_engine_assembly(&path.join("Acacia.Engine.dll"))
}

/// The assemblies the project's importers come from, as the last build of its
/// scripts for the editor lists them; `None` without such a build. A list that
/// is gone or names a missing file is `ScriptMetadataFailed`: a build that fails
/// has removed the list of the build before it, and the list of a project that
/// moved names files of its old folder.
pub(super) fn importer_assemblies(project_dir: &Path) -> Result<Option<Vec<PathBuf>>, EditorProjectError> {
    if super::built_script_assembly(project_dir)?.is_none() {
        return Ok(None);
    }
    let list = acacia_paths::editor_script_metadata_assembly_list(project_dir);
    acacia_scripting_build::read_metadata_assembly_list(&list)
        .map(Some)
        .map_err(|error| EditorProjectError::ScriptMetadataFailed(error.to_string()))
}

/// The importers a project opens with. Without a usable list of their
/// assemblies it has none until its scripts are built, as a project whose
/// scripts were never built.
pub(super) fn managed_importers_at_open(
    project_dir: &Path,
) -> Result<Option<ManagedImporterRuntime>, EditorProjectError> {
    match managed_importer_runtime(project_dir) {
        Err(EditorProjectError::ScriptMetadataFailed(_)) => Ok(None),
        runtime => runtime,
    }
}

fn managed_importer_runtime(project_dir: &Path) -> Result<Option<ManagedImporterRuntime>, EditorProjectError> {
    let Some(assemblies) = importer_assemblies(project_dir)? else {
        return Ok(None);
    };
    let directory = resolve_editor_dotnet_dir().ok_or_else(|| {
        EditorProjectError::ManagedImporters(
            "editor .NET directory was not found; set ACACIA_EDITOR_DOTNET_DIR or build the editor bundle".to_string(),
        )
    })?;
    let sdk = acacia_scripting_build::ensure_pinned_dotnet_sdk(&Default::default())
        .map_err(|error| EditorProjectError::ManagedImporters(error.to_string()))?;
    let hostfxr = sdk
        .hostfxr_path()
        .map_err(|error| EditorProjectError::ManagedImporters(error.to_string()))?;
    acacia_import::pin_managed_importers(&hostfxr, &directory, &assemblies)
        .map(Some)
        .map_err(|error| match error {
            ManagedImporterPinError::HashAssembly { source, .. }
            | ManagedImporterPinError::CanonicalizeEditorAssemblyDir { source, .. } => EditorProjectError::IO(source),
            error => EditorProjectError::ManagedImporters(error.to_string()),
        })
}

pub(super) fn refresh_managed_importers(
    service: &ProjectImportService,
    project_dir: &Path,
) -> Result<(), EditorProjectError> {
    let runtime = managed_importer_runtime(project_dir)?;
    let catalog = service.catalog_snapshot()?;
    let had_managed = catalog
        .importers()
        .iter()
        .any(|entry| matches!(entry.implementation(), ImporterImplementation::Managed { .. }));
    if runtime.is_none() && !had_managed {
        return Ok(());
    }
    service.reload_managed_importers(runtime)?;
    let catalog = service.catalog_snapshot()?;
    let managed_ids = catalog
        .importers()
        .iter()
        .filter(|entry| matches!(entry.implementation(), ImporterImplementation::Managed { .. }))
        .map(|entry| entry.metadata().id.as_str())
        .collect::<std::collections::BTreeSet<_>>();
    let store = ProjectImportStore::open(project_dir)?;
    let paths = store
        .registry()
        .all_entries()
        .iter()
        .filter(|entry| {
            !entry.path().contains('#')
                && entry
                    .importer()
                    .is_some_and(|binding| managed_ids.contains(binding.importer_id()))
        })
        .map(|entry| project_dir.join(entry.path()))
        .collect::<Vec<_>>();
    drop(store);
    if !paths.is_empty() {
        service.import_files_with_progress(
            &paths,
            ImportOptions::default(),
            &ImportBatchCancellation::new(),
            |_| {},
        )?;
    }
    Ok(())
}

#[cfg(test)]
use super::tests::managed_engine_test_fixture;

#[cfg(test)]
#[path = "../../../acacia-editor-host/src/tests/managed_editor/paths/mod.rs"]
mod tests;
