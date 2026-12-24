//! The project's C# importers for an import worker, and the import service
//! that hosts them only when the project's assets need them.
//!
//! An import service opens without them. Only when the project's import
//! settings bind a source no engine or native importer can import are they
//! compiled and pinned, and the service opens again hosting them. A player
//! build and a standalone `acacia import` decide it here alike, so a project
//! whose assets bind none compiles nothing for either.
//!
//! A player's own script build compiles the player flavour of the scripts,
//! which leaves every `[AssetImporter]` out, so the importers come from the
//! editor flavour, compiled into a folder and assembly list of the build's own.
//! It compiles against the whole engine's editor build and the `Acacia.Editor`
//! of the build's managed tool source: a filtered `Acacia.Editor` carries the
//! importer API and the worker's bootstrap only when the package set holds
//! rendering and UI, and the worker hosts the importers from the folder of
//! this one. The scripts keep the client's package defines whatever the role,
//! as the editor's own importers do.

use std::path::Path;
use std::sync::{Arc, atomic::AtomicBool};

use acacia_asset::{ImportTarget, ProjectImportStore};
use acacia_engine_packages::managed_engine_package_defines;
use acacia_import::{ImportPreparationControl, ManagedImporterRuntime, ProjectImportService, RegistryValidationMode};
use acacia_project::manifest::ImportCacheRetry;
use acacia_scripting_build::WHOLE_ENGINE;

use super::managed::{ManagedSdkBuildProps, entry_csproj_for_build, prepare_sdk_dotnet, reset_empty_script_output};
use super::managed_coreclr::build_coreclr_project;
use super::managed_packages::resolve_package_script_projects;
use super::managed_weaver::ensure_weaver_dll;
use super::packages::step_resolve_packages;
use super::sdk_prepare::{EngineAssemblyRequest, prepare_assemblies};
use super::{BuildContext, BuildError};
use crate::error::ManagedBuildError;
use crate::platform::{BuildProfile, TargetPlatform};

/// Open the import service a standalone import of the project at
/// `project_dir` runs through for `target`, hosting the project's managed
/// importers only when its import settings need them. Those compile as a dev
/// build of the target's platform and role compiles them, once the project's
/// packages resolve, so the importers of its packages are hosted too.
///
/// `cache_retry` says whether a failed step that read an import cache entry
/// clears it and imports its source again; `None` reads `[assets]
/// import_cache_retry` from the project manifest. Opening the service, and the
/// compile, stop once `canceled` is set.
pub fn open_import_service(
    project_dir: &Path,
    target: &ImportTarget,
    cache_retry: Option<ImportCacheRetry>,
    canceled: &Arc<AtomicBool>,
) -> Result<ProjectImportService, BuildError> {
    let _span = tracing::info_span!(target: "acacia::build", "open_import_service").entered();
    let control = ImportPreparationControl {
        cache_retry,
        canceled: Arc::clone(canceled),
        ..ImportPreparationControl::default()
    };
    open_with_needed_managed_importers(project_dir, target, RegistryValidationMode::Strict, control, || {
        let mut ctx = BuildContext::new(
            project_dir,
            BuildProfile::Dev,
            target.platform().parse::<TargetPlatform>()?,
            target.role().runtime_role(),
            None,
        )?;
        ctx.process_cancellation = Some(Arc::clone(canceled));
        step_resolve_packages(&mut ctx)?;
        project_managed_importers(&ctx)
    })
}

/// Open the import service of the project at `project_dir` for `target`,
/// whose host plugins build for the target role's runtime.
///
/// The service opens without the project's managed importers. A strict
/// service fails on a source bound to an importer it lacks, so when the
/// project's import settings bind one that its catalog cannot import,
/// `managed_importers` compiles and pins the project's, and the service opens
/// again hosting them. A service that tolerates unbound sources hosts none.
pub(super) fn open_with_needed_managed_importers(
    project_dir: &Path,
    target: &ImportTarget,
    validation: RegistryValidationMode,
    control: ImportPreparationControl,
    managed_importers: impl FnOnce() -> Result<Option<ManagedImporterRuntime>, BuildError>,
) -> Result<ProjectImportService, BuildError> {
    let open = |managed_importers: Option<ManagedImporterRuntime>| {
        ProjectImportService::open_with_managed_importers(
            project_dir,
            target.role().runtime_role(),
            target,
            validation,
            control.clone(),
            managed_importers,
        )
    };
    let service = open(None)?;
    if validation == RegistryValidationMode::TolerateUnbound || !binds_unhosted_importers(&service)? {
        return Ok(service);
    }
    service.shutdown()?;
    Ok(open(managed_importers()?)?)
}

/// Whether the project's import settings bind a source the catalog of
/// `service`, which holds no managed importer, cannot import.
fn binds_unhosted_importers(service: &ProjectImportService) -> Result<bool, BuildError> {
    let store = ProjectImportStore::open(service.project_root())?;
    let unbound = service
        .catalog_snapshot()?
        .validate_registry_for_target(store.registry(), service.target(), true)?;
    Ok(!unbound.is_empty())
}

/// The runtime the build's import worker hosts the project's managed
/// importers from, or none for a project without a C# entry project.
pub(super) fn project_managed_importers(ctx: &BuildContext) -> Result<Option<ManagedImporterRuntime>, BuildError> {
    let _span = tracing::info_span!(target: "acacia::build", "project_managed_importers").entered();
    let Some(csproj) = entry_csproj_for_build(ctx)? else {
        return Ok(None);
    };
    let package_defines = managed_engine_package_defines(&ctx.engine_packages);
    let (engine_dll, editor_dll, _) = prepare_assemblies(
        &EngineAssemblyRequest {
            settings: WHOLE_ENGINE,
            configuration: "Debug",
            test_assembly: false,
            control: ctx.dotnet_control(),
        },
        &ctx.managed_tool_source,
        &ctx.engine_source_root,
        || Ok(ctx.engine_output_root.clone()),
    )?;
    let Some(editor_dir) = editor_dll.as_deref().and_then(Path::parent) else {
        return Err(ManagedBuildError::ImporterEditorAssemblyNotFound { engine: engine_dll }.into());
    };

    ensure_weaver_dll(ctx)?;
    let (sdk_dotnet, _) = prepare_sdk_dotnet(ctx)?;
    let package_script_projects = resolve_package_script_projects(ctx)?;
    let output_dir = ctx.paths.managed_importer_scripts_dir();
    let assembly_list = ctx.paths.managed_importer_assembly_list();
    reset_empty_script_output(&output_dir)?;
    let sdk_props = ManagedSdkBuildProps {
        engine_assembly: &engine_dll,
        entry_project: &csproj,
        package_defines: &package_defines,
        package_script_projects: &package_script_projects,
        metadata_assembly_list: &assembly_list,
        editor_assembly: editor_dll.as_deref(),
        test_assemblies: None,
    };
    build_coreclr_project(
        ctx,
        &sdk_dotnet,
        &csproj,
        &output_dir,
        "Debug",
        &WHOLE_ENGINE,
        &sdk_props,
    )?;
    eprintln!("  editor scripts built for the project's managed importers");

    let assemblies = acacia_scripting_build::read_metadata_assembly_list(&assembly_list)
        .map_err(ManagedBuildError::MetadataAssemblyList)?;
    acacia_import::pin_managed_importers(&sdk_dotnet.hostfxr_path()?, editor_dir, &assemblies)
        .map(Some)
        .map_err(|error| ManagedBuildError::PinManagedImporters(error).into())
}
