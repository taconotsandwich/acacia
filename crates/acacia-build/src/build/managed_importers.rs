//! The project's C# importers for the build's import worker.
//!
//! A player's own script build compiles the player flavour of the scripts,
//! which leaves every `[AssetImporter]` out, so an import step whose sources
//! need one compiles the editor flavour first, into a folder and assembly
//! list of the build's own.
//! It compiles against the whole engine's editor build and the `Acacia.Editor`
//! of the build's managed tool source: a filtered `Acacia.Editor` carries the
//! importer API and the worker's bootstrap only when the package set holds
//! rendering and UI, and the worker hosts the importers from the folder of
//! this one. The scripts keep the client's package defines whatever the role,
//! as the editor's own importers do.

use std::path::Path;

use acacia_engine_packages::managed_engine_package_defines;
use acacia_import::ManagedImporterRuntime;
use acacia_scripting_build::WHOLE_ENGINE;

use super::managed::{ManagedSdkBuildProps, entry_csproj_for_build, prepare_sdk_dotnet, reset_empty_script_output};
use super::managed_coreclr::build_coreclr_project;
use super::managed_packages::resolve_package_script_projects;
use super::managed_weaver::ensure_weaver_dll;
use super::sdk_prepare::{EngineAssemblyRequest, prepare_assemblies};
use super::{BuildContext, BuildError};
use crate::error::ManagedBuildError;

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
