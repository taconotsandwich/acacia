use std::ffi::OsString;
use std::path::{Path, PathBuf};

use acacia_asset::RuntimeRole;
use acacia_engine_packages::{
    ResolvedEnginePackages, engine_packages_for_role, managed_build_defines, managed_engine_package_defines,
};
use acacia_project::{manifest::ProjectManifest, scaffold};

use crate::state::{ConsoleLevel, EditorState, ScriptBehaviorEntry, SerializedReferenceEditorMetadata};

use super::{
    EditorProjectError, descriptor_status_console, load_reference_editor_metadata, load_script_behavior_manifest,
    scripts::require_csharp_scripting_package,
};

#[path = "build/managed.rs"]
mod managed;
#[path = "build/process.rs"]
mod process;
#[path = "build/worker.rs"]
mod worker;
use acacia_scripting_build::msbuild_property_arg;
#[cfg(test)]
pub(super) use managed::{
    ENGINE_BUILD_STAGE, ensure_editor_engine_dll, ensure_source_generator_dll, lock_output_root, map_output_lock_error,
    require_script_metadata_artifacts, resolve_editor_dotnet_tools,
};
pub(super) use managed::{
    managed_packages_for_manifest, prepare_editor_dotnet_tools, resolve_existing_package_script_projects,
    run_script_metadata_extraction,
};
use managed::{prepare_sdk_dotnet, reset_metadata_assembly_list};
pub use process::BuildCancelHandle;
pub(in crate::project) use process::run_cancellable_command;
pub use worker::{RouteWorker, RouteWorkerError, prepare_route_worker, resolve_acacia_binary};

fn dotnet_sdk() -> Result<acacia_scripting_build::DotnetSdk, EditorProjectError> {
    acacia_scripting_build::ensure_pinned_dotnet_sdk(&Default::default())
        .map_err(|error| EditorProjectError::DotnetUnavailable(error.to_string()))
}

/// Everything the blocking script build needs, gathered on the UI thread so the
/// off-thread [`run_build_scripts_blocking`] never touches `EditorState`. The only
/// state input to a script build is the open project's directory; the worker
/// carries it across the thread boundary by value.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BuildScriptsParams {
    /// Absolute path to the open project's root directory.
    pub project_dir: PathBuf,
    /// The child process the scripts are compiled for. The editor itself
    /// loads what a client's build makes.
    pub role: RuntimeRole,
}

/// What a script build compiles with and writes to for one role.
#[derive(Debug, Eq, PartialEq)]
pub(super) struct ScriptBuildTarget {
    /// The defines of the scripts and of the engine they compile against.
    pub(super) package_defines: String,
    pub(super) output_dir: PathBuf,
    pub(super) metadata_assembly_list: PathBuf,
}

impl ScriptBuildTarget {
    pub(super) fn new(project_dir: &Path, packages: &ResolvedEnginePackages, role: RuntimeRole) -> Self {
        match role {
            RuntimeRole::Client => Self {
                package_defines: managed_engine_package_defines(packages),
                output_dir: acacia_paths::editor_scripts_native_dir(project_dir),
                metadata_assembly_list: acacia_paths::editor_script_metadata_assembly_list(project_dir),
            },
            RuntimeRole::Server => Self {
                package_defines: managed_build_defines(Some(&engine_packages_for_role(packages, true)), true),
                output_dir: acacia_paths::editor_server_scripts_native_dir(project_dir),
                metadata_assembly_list: acacia_paths::editor_server_script_metadata_assembly_list(project_dir),
            },
        }
    }
}

/// What a successful blocking build produced, to be applied back into
/// [`EditorState`] on the UI thread by
/// [`EditorSession::apply_script_build_result`](crate::session::EditorSession::apply_script_build_result).
/// Carries the console message, the output directory and the script metadata
/// the editor holds, so applying it is pure state mutation with no I/O.
#[derive(Clone, Debug, PartialEq)]
pub struct BuildOutcome {
    /// Directory the compiled scripts and behavior manifest were written to.
    pub output_dir: PathBuf,
    /// What the editor holds of the scripts it built. A server's build has
    /// none, so applying one leaves the editor's client metadata in place.
    pub editor_metadata: Option<EditorScriptMetadata>,
    /// The informational console line the build reports on success.
    pub info_message: String,
    /// Path to the freshly built game script assembly (`<output_dir>/<AssemblyName>.dll`),
    /// resolved from the same csproj the build just compiled. Lets a caller treat the
    /// project's own compiled scripts as a Managed-editor plugin assembly (editor
    /// extensions authored in the project can only be loaded once their assembly
    /// is on disk) without re-deriving the assembly name convention. Rust-only
    /// editor builds have no managed assembly.
    pub script_assembly_path: Option<PathBuf>,
}

/// The script metadata the editor takes from a client's build.
#[derive(Clone, Debug, PartialEq)]
pub struct EditorScriptMetadata {
    /// The compiled script behaviors discovered from the freshly built manifest.
    pub behaviors: Vec<ScriptBehaviorEntry>,
    pub reference_metadata: SerializedReferenceEditorMetadata,
    /// The descriptor message also used by the shell's build-success toast.
    pub descriptor_warning: Option<String>,
    pub descriptor_level: Option<ConsoleLevel>,
}

/// What the script build route answers, in every host.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScriptBuildReport {
    pub message: String,
    pub output_dir: Option<PathBuf>,
    pub script_assembly: Option<PathBuf>,
    /// The full name of each compiled behavior.
    pub behaviors: Vec<String>,
    pub descriptor_warning: Option<String>,
}

impl ScriptBuildReport {
    /// The report for a project with no scripts to build.
    pub fn nothing_to_build() -> Self {
        Self {
            message: super::NO_SCRIPT_BUILD_MESSAGE.to_owned(),
            ..Self::default()
        }
    }
}

impl From<&BuildOutcome> for ScriptBuildReport {
    fn from(outcome: &BuildOutcome) -> Self {
        let metadata = outcome.editor_metadata.as_ref();
        Self {
            message: outcome.info_message.clone(),
            output_dir: Some(outcome.output_dir.clone()),
            script_assembly: outcome.script_assembly_path.clone(),
            behaviors: metadata
                .map(|metadata| metadata.behaviors.iter())
                .into_iter()
                .flatten()
                .map(|behavior| behavior.full_name.clone())
                .collect(),
            descriptor_warning: metadata.and_then(|metadata| metadata.descriptor_warning.clone()),
        }
    }
}

impl BuildOutcome {
    pub(crate) fn report_descriptor_status(
        state: &mut EditorState,
        level: Option<ConsoleLevel>,
        message: Option<&str>,
    ) {
        let (Some(level), Some(message)) = (level, message) else {
            return;
        };
        match level {
            ConsoleLevel::Info => state.report_info(message, "scripting"),
            ConsoleLevel::Warn => state.report_warn(message, "scripting"),
            ConsoleLevel::Error => state.report_error_once("descriptor-manifest-broken", message, "scripting"),
        }
    }
}

/// Gather the [`BuildScriptsParams`] of the open project for a client, whose
/// output is the one the editor loads. Pure with respect to the project path:
/// it only validates that a project is open (a non-empty path), so it can run
/// on the UI thread before handing the params to a build thread. Anything the
/// blocking run derives from the project dir (manifest, csproj, output dir) is
/// resolved inside [`run_build_scripts_blocking`], off-thread.
pub fn prepare_build_scripts_params(project_path: &str) -> Result<BuildScriptsParams, EditorProjectError> {
    if project_path.is_empty() {
        return Err(EditorProjectError::NoOpenProject);
    }
    Ok(BuildScriptsParams {
        project_dir: PathBuf::from(project_path),
        role: RuntimeRole::Client,
    })
}

/// What a script build reports while it runs, each when it happens.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ScriptBuildProgress<'a> {
    /// A long stage starts: the build of the engine the scripts compile
    /// against, then the script compile.
    Stage(&'a str),
    /// A console warning of its own, which holds whichever way the build
    /// ends: the project's own `NuGet.Config` and what it lacks, the first
    /// time this process builds the project.
    Warning(&'a str),
}

/// The build stage the script build reports while `dotnet` compiles the
/// project's scripts.
const SCRIPT_COMPILE_STAGE: &str = "Compiling scripts.";

/// Run the blocking C# script build for the role `params` names:
/// scaffold/refresh build inputs, shell out to `dotnet build` and extract
/// shipped metadata into the role's folder. A client's build also builds the
/// editor's Rust plugins and loads the metadata for the editor; a server's
/// leaves both alone. Takes no `EditorState`, so it is safe to call on a
/// background thread; the success data is returned as a [`BuildOutcome`] for
/// the UI thread to apply via
/// [`EditorSession::apply_script_build_result`](crate::session::EditorSession::apply_script_build_result).
///
/// Every role compiles through the same intermediate folder, so two builds of
/// one project must not overlap. A failure of a server's build is an
/// [`EditorProjectError::ServerBuildFailed`].
///
/// `cancel` lets the UI abort the build: it is checked between stages and used
/// to kill the live `dotnet` process (see [`BuildCancelHandle`]). A cancelled
/// build returns [`EditorProjectError::BuildCancelled`], distinct from a real
/// failure, so callers can flip the job to `Cancelled` instead of `Failed`.
///
/// `on_progress` receives each long stage as it starts and each warning as
/// the build meets it ([`ScriptBuildProgress`]).
pub fn run_build_scripts_blocking(
    params: &BuildScriptsParams,
    cancel: &BuildCancelHandle,
    on_progress: impl FnMut(ScriptBuildProgress<'_>),
) -> Result<BuildOutcome, EditorProjectError> {
    build_scripts(params, cancel, on_progress).map_err(|error| match (params.role, error) {
        (RuntimeRole::Client, error) | (RuntimeRole::Server, error @ EditorProjectError::BuildCancelled) => error,
        (RuntimeRole::Server, error) => EditorProjectError::ServerBuildFailed(Box::new(error)),
    })
}

fn build_scripts(
    params: &BuildScriptsParams,
    cancel: &BuildCancelHandle,
    mut on_progress: impl FnMut(ScriptBuildProgress<'_>),
) -> Result<BuildOutcome, EditorProjectError> {
    let BuildScriptsParams { project_dir, role } = params;
    if cancel.is_cancelled() {
        return Err(EditorProjectError::BuildCancelled);
    }
    let manifest = ProjectManifest::load(project_dir)?;
    require_csharp_scripting_package(&manifest)?;
    // On every build, not only when scaffolding a csproj: a pin an older
    // engine wrote must move to this engine's SDK before `dotnet` reads it.
    scaffold::write_dotnet_global_json(project_dir)?;
    let ScriptBuildTarget {
        package_defines,
        output_dir,
        metadata_assembly_list,
    } = ScriptBuildTarget::new(project_dir, &managed_packages_for_manifest(&manifest)?, *role);
    // Scripts compile against the engine of the package set their role runs,
    // as the player build does, so a script that uses the C# of a package it
    // lacks fails here first. An install builds it from its snapshot into the
    // user cache and builds none of the managed tools it ships.
    let engine_source_root = acacia_paths::engine_source_root();
    let tool_source = acacia_paths::ManagedToolSource::current();
    let tools = prepare_editor_dotnet_tools(
        &tool_source,
        &engine_source_root,
        || Ok(acacia_paths::engine_output_root(&engine_source_root)?),
        &package_defines,
        cancel,
        |stage| on_progress(ScriptBuildProgress::Stage(stage)),
    )?;
    let package_script_projects = resolve_existing_package_script_projects(project_dir, &manifest)?;
    // Resolve the entry game csproj honoring `[scripting].entry_assembly`. A
    // brand-new project has no csproj yet, so `NoCsproj` falls back to scaffolding
    // the default project-named entry. An ambiguous multi-project layout without
    // the setting is a loud, distinct error (not a silent first-match).
    let scripts_dir = project_dir.join("assets/scripts/csharp");
    let csproj = match scaffold::resolve_entry_csproj(&scripts_dir, manifest.scripting.entry_assembly.as_deref()) {
        Ok(path) => path.canonicalize().unwrap_or(path),
        Err(scaffold::EntryProjectError::NoCsproj(_)) => {
            let created = scaffold::ensure_csproj(project_dir, &manifest.project.name)?;
            created.canonicalize().unwrap_or(created)
        }
        Err(err) => return Err(EditorProjectError::from(err)),
    };
    std::fs::create_dir_all(&output_dir)?;
    reset_metadata_assembly_list(&metadata_assembly_list)?;

    let (dotnet, authored_nuget_config) = prepare_sdk_dotnet(cancel, &dotnet_sdk()?, project_dir)?;
    // Reported now, before anything later can fail the build: this process
    // reports the file once.
    if let Some(authored) = authored_nuget_config {
        on_progress(ScriptBuildProgress::Warning(&authored.to_string()));
    }
    on_progress(ScriptBuildProgress::Stage(SCRIPT_COMPILE_STAGE));
    let mut command = dotnet.command_in(project_dir);
    command
        .args(editor_script_build_args(
            *role,
            &csproj,
            &output_dir,
            &tools,
            &package_defines,
            &package_script_projects,
            &metadata_assembly_list,
        ))
        .env("PWD", project_dir);
    let output = run_cancellable_command(command, cancel, |err| {
        EditorProjectError::DotnetUnavailable(err.to_string())
    })?;

    if !output.status.success() {
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(EditorProjectError::DotnetBuildFailed(format!(
            "stdout: {}; stderr: {}",
            stdout.trim(),
            stderr.trim()
        )));
    }

    let entry_assembly = scaffold::csproj_assembly_name(&csproj);
    acacia_scripting_build::retain_coreclr_runtime_config(&output_dir, Some(&entry_assembly))?;
    let runtime_config = output_dir.join(format!("{entry_assembly}.runtimeconfig.json"));
    dotnet
        .write_hostfxr_marker(&runtime_config)
        .map_err(|error| EditorProjectError::DotnetUnavailable(error.to_string()))?;

    let weaver_output_root = if tool_source == acacia_paths::ManagedToolSource::Checkout {
        let engine_output_root = acacia_paths::engine_output_root(&engine_source_root)?;
        Some(acacia_scripting_build::WHOLE_ENGINE.output_root(&engine_output_root))
    } else {
        None
    };
    let script_assembly_path = run_script_metadata_extraction(
        &csproj,
        &output_dir,
        &metadata_assembly_list,
        &tools,
        weaver_output_root.as_deref(),
        cancel,
    )?;

    match role {
        RuntimeRole::Client => script_build_outcome(project_dir, output_dir, Some(script_assembly_path), "C# scripts"),
        RuntimeRole::Server => Ok(BuildOutcome {
            info_message: format!("The server's C# scripts built to {}.", output_dir.display()),
            output_dir,
            editor_metadata: None,
            script_assembly_path: Some(script_assembly_path),
        }),
    }
}

/// The `dotnet` arguments for building a project's scripts for a game of the
/// editor. Those of a client also run in the editor, so they compile with
/// `ACACIA_EDITOR` defined and a reference to `Acacia.Editor`. Those of a
/// server compile without either, as a shipped server's do: code behind
/// `ACACIA_EDITOR` may use a package that only a client has.
pub(super) fn editor_script_build_args(
    role: RuntimeRole,
    csproj: &Path,
    output_dir: &Path,
    tools: &scaffold::EnginePaths,
    package_defines: &str,
    package_script_projects: &[PathBuf],
    metadata_assembly_list: &Path,
) -> Vec<OsString> {
    let mut args: Vec<OsString> = vec![
        "build".into(),
        csproj.into(),
        "-c".into(),
        "Debug".into(),
        "-o".into(),
        output_dir.into(),
        "-p:UseSharedCompilation=false".into(),
        msbuild_property_arg("AcaciaEngineAssembly", &tools.engine_dll.to_string_lossy()).into(),
        msbuild_property_arg("AcaciaEntryProject", &csproj.to_string_lossy()).into(),
        msbuild_property_arg("AcaciaEnginePackageDefines", package_defines).into(),
        msbuild_property_arg("AcaciaMetadataAssemblyList", &metadata_assembly_list.to_string_lossy()).into(),
    ];
    if role == RuntimeRole::Client {
        args.push("-p:AcaciaEditor=true".into());
        if let Some(editor_dll) = &tools.editor_dll {
            args.push(msbuild_property_arg("AcaciaEditorAssembly", &editor_dll.to_string_lossy()).into());
        }
    }
    if !package_script_projects.is_empty() {
        let joined = package_script_projects
            .iter()
            .map(|path| path.to_string_lossy())
            .collect::<Vec<_>>()
            .join(";");
        args.push(msbuild_property_arg("AcaciaPackageScriptProjects", &joined).into());
    }
    args
}

/// The outcome of a client's build, with the metadata the editor loads from
/// the client's folder when the build made a script assembly.
pub(super) fn script_build_outcome(
    project_dir: &std::path::Path,
    output_dir: PathBuf,
    script_assembly_path: Option<PathBuf>,
    label: &str,
) -> Result<BuildOutcome, EditorProjectError> {
    let (behaviors, reference_metadata, descriptor_report) = if script_assembly_path.is_some() {
        let (behaviors, descriptor_status) = load_script_behavior_manifest(project_dir)?;
        let reference_metadata = load_reference_editor_metadata(project_dir)?;
        let report = descriptor_status_console(&descriptor_status, !behaviors.is_empty());
        (behaviors, reference_metadata, report)
    } else {
        (
            Vec::new(),
            SerializedReferenceEditorMetadata::from_field_map(&Default::default()),
            None,
        )
    };
    let descriptor_level = descriptor_report.as_ref().map(|(level, _)| *level);
    let descriptor_warning = descriptor_report.map(|(_, message)| message);
    Ok(BuildOutcome {
        info_message: format!("{label} built to {}.", output_dir.display()),
        output_dir,
        editor_metadata: Some(EditorScriptMetadata {
            behaviors,
            reference_metadata,
            descriptor_warning,
            descriptor_level,
        }),
        script_assembly_path,
    })
}

/// Synchronous script build: prepare params from `state`, run the blocking build,
/// and apply the result back into `state`. Reimplemented on top of the split
/// prepare/run/apply trio so the synchronous host route and the background job
/// share one code path with identical behavior. The state writes here mirror
/// [`EditorSession::apply_script_build_result`](crate::session::EditorSession::apply_script_build_result).
pub fn build_project_scripts(state: &mut EditorState) -> Result<(), EditorProjectError> {
    let params = prepare_build_scripts_params(state.project_path())?;
    // The synchronous host route is not user-cancellable; hand it a fresh,
    // never-tripped handle so it behaves exactly as before.
    let outcome = run_build_scripts_blocking(&params, &BuildCancelHandle::new(), |progress| {
        if let ScriptBuildProgress::Warning(warning) = progress {
            state.report_warn(warning, "scripting");
        }
    })?;
    apply_build_outcome(state, outcome)
}

/// Install what a script build produced into `state`: the console report and,
/// from a client's build, the reference metadata and behaviours it loaded and
/// a sweep of the open world's reference graphs against that metadata.
pub(super) fn apply_build_outcome(state: &mut EditorState, outcome: BuildOutcome) -> Result<(), EditorProjectError> {
    state.report_info(outcome.info_message, "scripting");
    let Some(metadata) = outcome.editor_metadata else {
        return Ok(());
    };
    BuildOutcome::report_descriptor_status(state, metadata.descriptor_level, metadata.descriptor_warning.as_deref());
    state.set_reference_editor_metadata(metadata.reference_metadata);
    state.set_script_behavior_manifest(metadata.behaviors, None);
    state.validate_and_sweep_reference_graphs()?;
    state.mark_scripts_saved();
    Ok(())
}
