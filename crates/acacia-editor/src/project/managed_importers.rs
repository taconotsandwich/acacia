use std::path::{Path, PathBuf};

use acacia_asset::{hash_file, ImporterImplementation, ProjectImportStore};
use acacia_import::{
    ImportBatchCancellation, ImportOptions, ManagedImporterAssembly, ManagedImporterRuntime,
    ProjectImportService,
};
use acacia_paths::install::InstallLayout;

use super::EditorProjectError;

pub fn resolve_editor_dotnet_dir() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("ACACIA_EDITOR_DOTNET_DIR").map(PathBuf::from) {
        if is_editor_dotnet_dir(&path) {
            return Some(path);
        }
    }
    let candidates = if let Some(bundle) = InstallLayout::current()
        .as_ref()
        .and_then(InstallLayout::bundle)
    {
        vec![bundle.dotnet_dir()]
    } else {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent()?.parent()?;
        vec![
            root.join("target/dev-app.noindex/acacia.app/Contents/lib/dotnet"),
            root.join("target/dotnet/bin/Acacia.Editor/Debug/net10.0"),
        ]
    };
    candidates
        .into_iter()
        .find(|path| is_editor_dotnet_dir(path))
}

fn is_editor_dotnet_dir(path: &Path) -> bool {
    path.join("Acacia.Editor.dll").is_file()
        && path.join("Acacia.Editor.runtimeconfig.json").is_file()
        && acacia_engine_packages::is_editor_managed_engine_assembly(
            &path.join("Acacia.Engine.dll"),
        )
}

pub(super) fn managed_importer_runtime(
    project_dir: &Path,
) -> Result<Option<ManagedImporterRuntime>, EditorProjectError> {
    if super::built_script_assembly(project_dir)?.is_none() {
        return Ok(None);
    }
    let directory = resolve_editor_dotnet_dir().ok_or_else(|| {
        EditorProjectError::ManagedImporters(
            "editor .NET directory was not found; set ACACIA_EDITOR_DOTNET_DIR or build the editor bundle"
                .to_string(),
        )
    })?;
    let sdk = acacia_scripting_build::ensure_pinned_dotnet_sdk(&Default::default())
        .map_err(|error| EditorProjectError::ManagedImporters(error.to_string()))?;
    let hostfxr = sdk
        .hostfxr_path()
        .map_err(|error| EditorProjectError::ManagedImporters(error.to_string()))?;
    let assembly_list =
        acacia_paths::project_cache_dir(project_dir).join("script-metadata/editor-assemblies.txt");
    let paths = super::build::load_metadata_assemblies(&assembly_list)?;
    let mut assemblies = paths
        .into_iter()
        .map(|path| {
            ManagedImporterAssembly::new(utf8(&path)?, hash_file(&path)?)
                .map_err(|error| EditorProjectError::ManagedImporters(error.to_string()))
        })
        .collect::<Result<Vec<_>, EditorProjectError>>()?;
    assemblies.sort_by(|left, right| left.assembly_path().cmp(right.assembly_path()));
    ManagedImporterRuntime::new(
        utf8(&hostfxr)?,
        utf8(&directory.canonicalize()?)?,
        assemblies,
    )
    .map(Some)
    .map_err(|error| EditorProjectError::ManagedImporters(error.to_string()))
}

pub(super) fn refresh_managed_importers(
    service: &ProjectImportService,
    project_dir: &Path,
) -> Result<(), EditorProjectError> {
    let runtime = managed_importer_runtime(project_dir)?;
    let catalog = service.catalog_snapshot()?;
    let had_managed = catalog.importers().iter().any(|entry| {
        matches!(
            entry.implementation(),
            ImporterImplementation::Managed { .. }
        )
    });
    if runtime.is_none() && !had_managed {
        return Ok(());
    }
    service.reload_managed_importers(runtime)?;
    let catalog = service.catalog_snapshot()?;
    let managed_ids = catalog
        .importers()
        .iter()
        .filter(|entry| {
            matches!(
                entry.implementation(),
                ImporterImplementation::Managed { .. }
            )
        })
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

fn utf8(path: &Path) -> Result<String, EditorProjectError> {
    path.to_str().map(str::to_string).ok_or_else(|| {
        EditorProjectError::ManagedImporters(format!("path is not UTF-8: {}", path.display()))
    })
}

#[cfg(test)]
use super::tests::managed_engine_test_fixture;

#[cfg(test)]
#[path = "../../../acacia-editor-host/src/tests/managed_editor/paths/mod.rs"]
mod tests;
