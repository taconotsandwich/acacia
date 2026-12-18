use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

use acacia_asset::RuntimeRole;
use acacia_editor_protocol::build::BuildReport;
use acacia_project::{manifest::ProjectManifest, scaffold};

use crate::state::{ConsoleLevel, EditorState, ScriptBehaviorEntry};

use super::{
    EditorProjectError, descriptor_status_console, load_reference_editor_metadata, load_script_behavior_manifest,
    scripts::require_csharp_scripting_package,
};

#[path = "build/managed.rs"]
mod managed;
#[path = "build/platform.rs"]
mod platform;
#[path = "build/process.rs"]
mod process;
use acacia_scripting_build::msbuild_property_arg;
pub(in crate::project) use managed::load_metadata_assemblies;
#[cfg(test)]
pub(super) use managed::{
    EditorDotnetToolSource, lock_output_root, map_output_lock_error, require_script_metadata_artifacts,
    resolve_editor_dotnet_tools_from_candidates, resolve_editor_dotnet_tools_in,
};
use managed::{
    EditorDotnetTools, bundled_dotnet_dir, ensure_weaver_dll, prepare_sdk_dotnet, reset_metadata_assembly_list,
    resolve_editor_dotnet_tools, run_script_metadata_extraction,
};
pub(super) use managed::{
    ensure_editor_engine_dll, ensure_source_generator_dll, managed_packages_for_manifest,
    resolve_existing_package_script_projects,
};
#[cfg(test)]
pub(super) use platform::run_streaming_command;
pub use platform::{
    PlatformBuildError, PlatformBuildParams, PlatformBuildSummary, prepare_platform_build_params,
    run_platform_build_blocking,
};
pub use process::BuildCancelHandle;
pub(in crate::project) use process::run_cancellable_command;

fn dotnet_sdk() -> Result<acacia_scripting_build::DotnetSdk, EditorProjectError> {
    acacia_scripting_build::ensure_pinned_dotnet_sdk(&Default::default())
        .map_err(|error| EditorProjectError::DotnetUnavailable(error.to_string()))
}

/// Options for a player (game) build, mapped onto the `acacia build` CLI flags.
#[derive(Debug, Clone)]
pub struct PlayerBuildOptions {
    /// Build profile: `dev` or `release`.
    pub profile: String,
    /// Target platform (e.g. `linux`, `windows`, `web`); `None` builds for host.
    pub target: Option<String>,
    /// The client player, or the dedicated server.
    pub role: RuntimeRole,
    pub output_path: Option<PathBuf>,
    pub startup_node_asset: Option<String>,
    pub aot: Option<bool>,
}

impl Default for PlayerBuildOptions {
    fn default() -> Self {
        Self {
            profile: "dev".to_string(),
            target: None,
            role: RuntimeRole::Client,
            output_path: None,
            startup_node_asset: None,
            aot: None,
        }
    }
}

/// Build the `acacia build` argument vector for `project_dir`. Split out from the
/// subprocess launch so the flag wiring is unit-testable without spawning a
/// (multi-minute) native build.
pub fn player_build_args(project_dir: &str, options: &PlayerBuildOptions) -> Vec<String> {
    let mut args = vec![
        "build".to_string(),
        "--project".to_string(),
        project_dir.to_string(),
        "--profile".to_string(),
        options.profile.clone(),
    ];
    if let Some(target) = &options.target {
        args.push("--target".to_string());
        args.push(target.clone());
    }
    args.extend(["--role".to_string(), options.role.as_str().to_string()]);
    if let Some(path) = &options.output_path {
        args.extend(["--output-path".into(), path.to_string_lossy().into_owned()]);
    }
    if let Some(path) = &options.startup_node_asset {
        args.extend(["--startup-node-asset".into(), path.clone()]);
    }
    if let Some(aot) = options.aot {
        args.extend(["--aot".into(), aot.to_string()]);
    }
    args
}

/// Build the `acacia clean` argument vector that removes the products
/// `options` names: its role, target and profile.
pub fn player_clean_args(project_dir: &str, options: &PlayerBuildOptions) -> Vec<String> {
    let mut args = vec![
        "clean".to_string(),
        "--project".to_string(),
        project_dir.to_string(),
        "--role".to_string(),
        options.role.as_str().to_string(),
        "--profile".to_string(),
        options.profile.clone(),
    ];
    if let Some(target) = &options.target {
        args.extend(["--target".to_string(), target.clone()]);
    }
    args
}

/// Remove the products and caches of the player build `options` names for
/// the project at `project_dir`, through the `acacia clean` command.
pub fn clean_project_player(project_dir: &str, options: &PlayerBuildOptions) -> Result<(), EditorProjectError> {
    if project_dir.is_empty() {
        return Err(EditorProjectError::NoOpenProject);
    }
    let cli =
        platform::resolve_acacia_binary().map_err(|err| EditorProjectError::PlayerBuildUnavailable(err.to_string()))?;
    let output = Command::new(&cli)
        .args(player_clean_args(project_dir, options))
        .output()
        .map_err(|err| EditorProjectError::PlayerBuildUnavailable(err.to_string()))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(EditorProjectError::PlayerBuildFailed(
            String::from_utf8_lossy(&output.stderr).trim().to_string(),
        ))
    }
}

/// Build a runnable player (game) for the open project by invoking the existing
/// `acacia build` pipeline as a subprocess — the same way [`build_project_scripts`]
/// shells out to `dotnet`. The host process is not itself the CLI — the shipped
/// editor is `acacia-editor-app` — so the CLI is located with the same
/// bundle-aware lookup File > Build uses. Returns the [`BuildReport`] the CLI
/// prints with `--json`, or the captured failure output.
pub fn build_project_player(
    state: &EditorState,
    options: &PlayerBuildOptions,
) -> Result<BuildReport, EditorProjectError> {
    if state.project_path().is_empty() {
        return Err(EditorProjectError::NoOpenProject);
    }
    let cli =
        platform::resolve_acacia_binary().map_err(|err| EditorProjectError::PlayerBuildUnavailable(err.to_string()))?;
    let mut args = player_build_args(state.project_path(), options);
    args.push("--json".to_string());
    let output = Command::new(&cli)
        .args(&args)
        .output()
        .map_err(|err| EditorProjectError::PlayerBuildUnavailable(err.to_string()))?;
    if output.status.success() {
        serde_json::from_slice(&output.stdout)
            .map_err(|err| EditorProjectError::PlayerBuildFailed(format!("the build report did not parse: {err}")))
    } else {
        Err(EditorProjectError::PlayerBuildFailed(
            String::from_utf8_lossy(&output.stderr).trim().to_string(),
        ))
    }
}

/// Everything the blocking script build needs, gathered on the UI thread so the
/// off-thread [`run_build_scripts_blocking`] never touches `EditorState`. The only
/// state input to a script build is the open project's directory, so this is just
/// that path — but keeping it in a struct lets the worker carry it across the
/// thread boundary by value and leaves room to grow without re-threading callers.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BuildScriptsParams {
    /// Absolute path to the open project's root directory.
    pub project_dir: PathBuf,
}

/// What a successful blocking build produced, to be applied back into
/// [`EditorState`] on the UI thread by
/// [`EditorSession::apply_script_build_result`](crate::session::EditorSession::apply_script_build_result).
/// Carries the data the old in-line body wrote to state — the console message,
/// the discovered script behaviors, and the output directory (for callers that
/// want it as a value) — so applying it is pure state mutation with no I/O.
#[derive(Clone, Debug, PartialEq)]
pub struct BuildOutcome {
    /// Directory the compiled scripts and behavior manifest were written to.
    pub output_dir: PathBuf,
    /// The compiled script behaviors discovered from the freshly built manifest.
    pub behaviors: Vec<ScriptBehaviorEntry>,
    pub reference_metadata: crate::state::SerializedReferenceEditorMetadata,
    /// The informational console line the build reports on success.
    pub info_message: String,
    /// The descriptor message also used by the shell's build-success toast.
    pub descriptor_warning: Option<String>,
    pub descriptor_level: Option<ConsoleLevel>,
    /// Path to the freshly built game script assembly (`<output_dir>/<AssemblyName>.dll`),
    /// resolved from the same csproj the build just compiled. Lets a caller treat the
    /// project's own compiled scripts as a Managed-editor plugin assembly (editor
    /// extensions authored in the project can only be loaded once their assembly
    /// is on disk) without re-deriving the assembly name convention. Rust-only
    /// editor builds have no managed assembly.
    pub script_assembly_path: Option<PathBuf>,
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

/// Gather the [`BuildScriptsParams`] for the open project. Pure with respect to
/// the project path: it only validates that a project is open (a non-empty path),
/// so it can run on the UI thread before handing the params to a build thread.
/// Anything the blocking run derives from the project dir (manifest, csproj,
/// output dir) is resolved inside [`run_build_scripts_blocking`], off-thread.
pub fn prepare_build_scripts_params(project_path: &str) -> Result<BuildScriptsParams, EditorProjectError> {
    if project_path.is_empty() {
        return Err(EditorProjectError::NoOpenProject);
    }
    Ok(BuildScriptsParams {
        project_dir: PathBuf::from(project_path),
    })
}

/// Run the blocking C# script build: scaffold/refresh build inputs, shell out to
/// `dotnet build`, extract shipped metadata, and load the resulting behavior
/// manifest. Takes no `EditorState`, so it is safe to call on a background
/// thread; the success data is returned as a [`BuildOutcome`] for the UI thread
/// to apply via
/// [`EditorSession::apply_script_build_result`](crate::session::EditorSession::apply_script_build_result).
///
/// `cancel` lets the UI abort the build: it is checked between stages and used
/// to kill the live `dotnet` process (see [`BuildCancelHandle`]). A cancelled
/// build returns [`EditorProjectError::BuildCancelled`], distinct from a real
/// failure, so callers can flip the job to `Cancelled` instead of `Failed`.
pub fn run_build_scripts_blocking(
    params: &BuildScriptsParams,
    cancel: &BuildCancelHandle,
) -> Result<BuildOutcome, EditorProjectError> {
    let project_dir = &params.project_dir;
    if cancel.is_cancelled() {
        return Err(EditorProjectError::BuildCancelled);
    }
    let manifest = ProjectManifest::load(project_dir)?;
    if !manifest.resolve_engine_packages()?.contains("acacia-script-cs") && !manifest.editor_plugins.is_empty() {
        build_editor_plugins(project_dir, &manifest, cancel)?;
        return script_build_outcome(
            project_dir,
            acacia_project::native_plugins::editor_image::image_root(project_dir),
            None,
            "Rust editor plugins",
        );
    }
    require_csharp_scripting_package(&manifest)?;
    // On every build, not only when scaffolding a csproj: a pin an older
    // engine wrote must move to this engine's SDK before `dotnet` reads it.
    scaffold::write_dotnet_global_json(project_dir)?;
    let packages = managed_packages_for_manifest(&manifest)?;
    let package_defines = acacia_engine_packages::managed_engine_package_defines(&packages);
    // Raw workspace runs rebuild the editor-side .NET projects before compiling
    // user scripts. Bundled app runs consume the bundled DLLs instead; rebuilding
    // repo-hosted helper projects from an app process runs into macOS document
    // access boundaries and is not part of the packaged editor contract.
    let mut editor_dotnet_tools = resolve_editor_dotnet_tools();
    if editor_dotnet_tools.is_none()
        && let Some(dir) = bundled_dotnet_dir()
    {
        return Err(EditorProjectError::BundledEngineMissing(dir.display().to_string()));
    }
    if editor_dotnet_tools
        .as_ref()
        .is_none_or(EditorDotnetTools::can_rebuild_workspace_projects)
    {
        ensure_source_generator_dll(cancel)?;
        ensure_editor_engine_dll(cancel, None)?;
        ensure_weaver_dll(cancel)?;
        editor_dotnet_tools = resolve_editor_dotnet_tools();
        if let Some(tools) = editor_dotnet_tools.as_mut() {
            tools.engine_paths.engine_dll = ensure_editor_engine_dll(cancel, Some(&package_defines))?;
        }
    }
    let Some(tools) = editor_dotnet_tools else {
        return Err(EditorProjectError::EnginePathsUnavailable);
    };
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
    let output_dir = acacia_paths::editor_scripts_native_dir(project_dir);
    std::fs::create_dir_all(&output_dir)?;
    let metadata_assembly_list = acacia_paths::editor_script_metadata_assembly_list(project_dir);
    reset_metadata_assembly_list(&metadata_assembly_list)?;

    let dotnet = prepare_sdk_dotnet(cancel, &dotnet_sdk()?)?;
    let mut command = dotnet.command_in(project_dir);
    command
        .args(editor_script_build_args(
            &csproj,
            &output_dir,
            &tools.engine_paths.engine_dll,
            tools.engine_paths.editor_dll.as_deref(),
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

    let script_assembly_path =
        run_script_metadata_extraction(&csproj, &output_dir, &metadata_assembly_list, Some(&tools), cancel)?;

    build_editor_plugins(project_dir, &manifest, cancel)?;
    script_build_outcome(project_dir, output_dir, Some(script_assembly_path), "C# scripts")
}

/// The `dotnet` arguments for building scripts in the editor, including
/// `AcaciaEditor=true` to define `ACACIA_EDITOR` and reference `Acacia.Editor`.
pub(super) fn editor_script_build_args(
    csproj: &Path,
    output_dir: &Path,
    engine_assembly: &Path,
    editor_assembly: Option<&Path>,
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
        "-p:AcaciaEditor=true".into(),
        msbuild_property_arg("AcaciaEngineAssembly", &engine_assembly.to_string_lossy()).into(),
        msbuild_property_arg("AcaciaEntryProject", &csproj.to_string_lossy()).into(),
        msbuild_property_arg("AcaciaEnginePackageDefines", package_defines).into(),
        msbuild_property_arg("AcaciaMetadataAssemblyList", &metadata_assembly_list.to_string_lossy()).into(),
    ];
    if let Some(editor_dll) = editor_assembly {
        args.push(msbuild_property_arg("AcaciaEditorAssembly", &editor_dll.to_string_lossy()).into());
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

fn build_editor_plugins(
    project_dir: &std::path::Path,
    manifest: &ProjectManifest,
    cancel: &BuildCancelHandle,
) -> Result<(), EditorProjectError> {
    acacia_project::native_plugins::editor_image::build(project_dir, manifest, &|| cancel.is_cancelled())
        .map(|_| ())
        .map_err(|error| {
            if cancel.is_cancelled() {
                EditorProjectError::BuildCancelled
            } else {
                EditorProjectError::RustEditorBuildFailed(error.to_string())
            }
        })
}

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
            crate::state::SerializedReferenceEditorMetadata::from_field_map(
                &acacia_script_fields::field_map::FieldMapResource::new(),
            ),
            None,
        )
    };
    let descriptor_level = descriptor_report.as_ref().map(|(level, _)| *level);
    let descriptor_warning = descriptor_report.map(|(_, message)| message);
    Ok(BuildOutcome {
        info_message: format!("{label} built to {}.", output_dir.display()),
        output_dir,
        behaviors,
        reference_metadata,
        descriptor_warning,
        descriptor_level,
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
    let outcome = run_build_scripts_blocking(&params, &BuildCancelHandle::new())?;
    apply_build_outcome(state, outcome)
}

/// Install what a script build produced into `state`: the console report, the
/// reference metadata and behaviours it loaded, and a sweep of the open
/// world's reference graphs against that metadata.
pub(super) fn apply_build_outcome(state: &mut EditorState, outcome: BuildOutcome) -> Result<(), EditorProjectError> {
    let descriptor_level = outcome.descriptor_level;
    let descriptor_message = outcome.descriptor_warning.clone();
    state.report_info(outcome.info_message, "scripting");
    BuildOutcome::report_descriptor_status(state, descriptor_level, descriptor_message.as_deref());
    state.set_reference_editor_metadata(outcome.reference_metadata);
    state.set_script_behavior_manifest(outcome.behaviors, None);
    state.validate_and_sweep_reference_graphs()?;
    state.mark_scripts_saved();
    Ok(())
}
