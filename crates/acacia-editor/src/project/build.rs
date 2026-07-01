use std::path::{Path, PathBuf};
use std::process::Command;

use acacia_project::{manifest::ProjectManifest, scaffold};

use crate::state::{EditorState, ScriptBehaviorEntry};

use super::{
    descriptor_status_console, load_script_behavior_manifest, EditorProjectError,
    EDITOR_SCRIPT_OUTPUT_DIR,
};

#[path = "build/platform.rs"]
mod platform;
#[path = "build/process.rs"]
mod process;
pub use platform::{
    prepare_platform_build_params, run_platform_build_blocking, PlatformBuildError,
    PlatformBuildParams, PlatformBuildSummary,
};
#[cfg(test)]
pub(super) use platform::{run_streaming_command, which_on_path};
pub(in crate::project) use process::run_cancellable_command;
pub use process::BuildCancelHandle;

pub(super) struct EditorDotnetTools {
    pub(super) engine_paths: scaffold::EnginePaths,
    pub(super) field_scanner_dll: Option<PathBuf>,
    pub(super) source: EditorDotnetToolSource,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum EditorDotnetToolSource {
    ExplicitEngineDir,
    AppBundle,
    Workspace,
}

impl EditorDotnetTools {
    pub(super) fn can_rebuild_workspace_projects(&self) -> bool {
        self.source == EditorDotnetToolSource::Workspace
    }
}

/// Options for a player (game) build, mapped onto the `acacia build` CLI flags.
#[derive(Debug, Clone)]
pub struct PlayerBuildOptions {
    /// Build profile: `dev` or `release`.
    pub profile: String,
    /// Target platform (e.g. `linux`, `windows`, `web`); `None` builds for host.
    pub target: Option<String>,
    /// Build a headless / server target.
    pub headless: bool,
}

impl Default for PlayerBuildOptions {
    fn default() -> Self {
        Self {
            profile: "dev".to_string(),
            target: None,
            headless: false,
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
    if options.headless {
        args.push("--headless".to_string());
    }
    args
}

/// Build a runnable player (game) for the open project by invoking the existing
/// `acacia build` pipeline as a subprocess — the same way [`build_project_scripts`]
/// shells out to `dotnet`. The editor binary *is* the `acacia` CLI, so it
/// self-invokes via `current_exe`. Returns the last line of the build's log
/// (which carries `build output: <dir>`), or the captured failure output.
pub fn build_project_player(
    state: &EditorState,
    options: &PlayerBuildOptions,
) -> Result<String, EditorProjectError> {
    if state.project_path().is_empty() {
        return Err(EditorProjectError::NoOpenProject);
    }
    let exe = std::env::current_exe()
        .map_err(|err| EditorProjectError::PlayerBuildUnavailable(err.to_string()))?;
    let args = player_build_args(state.project_path(), options);
    let output = Command::new(&exe)
        .args(&args)
        .output()
        .map_err(|err| EditorProjectError::PlayerBuildUnavailable(err.to_string()))?;
    let stderr = String::from_utf8_lossy(&output.stderr);
    if output.status.success() {
        let summary = stderr
            .lines()
            .rev()
            .find(|line| !line.trim().is_empty())
            .unwrap_or("player build complete")
            .to_string();
        Ok(summary)
    } else {
        Err(EditorProjectError::PlayerBuildFailed(
            stderr.trim().to_string(),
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
/// [`EditorState`] on the UI thread by [`EditorService::apply_script_build_result`].
/// Carries the data the old in-line body wrote to state — the console message,
/// the discovered script behaviors, and the output directory (for callers that
/// want it as a value) — so applying it is pure state mutation with no I/O.
#[derive(Clone, Debug, PartialEq)]
pub struct BuildOutcome {
    /// Directory the compiled scripts and behavior manifest were written to.
    pub output_dir: PathBuf,
    /// The compiled script behaviors discovered from the freshly built manifest.
    pub behaviors: Vec<ScriptBehaviorEntry>,
    /// The informational console line the build reports on success.
    pub info_message: String,
    /// A console warning to surface alongside the success line when the build
    /// produced behaviours but no usable script-field descriptors (the descriptor
    /// manifest is missing or broken), so the inspector will show header-only
    /// scripts. `None` when descriptors loaded cleanly or there is nothing to flag.
    pub descriptor_warning: Option<String>,
}

/// Gather the [`BuildScriptsParams`] for the open project. Pure with respect to
/// the project path: it only validates that a project is open (a non-empty path),
/// so it can run on the UI thread before handing the params to a build thread.
/// Anything the blocking run derives from the project dir (manifest, csproj,
/// output dir) is resolved inside [`run_build_scripts_blocking`], off-thread.
pub fn prepare_build_scripts_params(
    project_path: &str,
) -> Result<BuildScriptsParams, EditorProjectError> {
    if project_path.is_empty() {
        return Err(EditorProjectError::NoOpenProject);
    }
    Ok(BuildScriptsParams {
        project_dir: PathBuf::from(project_path),
    })
}

/// Run the blocking C# script build: scaffold/refresh build inputs, shell out to
/// `dotnet build`, run the field scanner, and load the resulting behavior
/// manifest. Takes no `EditorState`, so it is safe to call on a background
/// thread; the success data is returned as a [`BuildOutcome`] for the UI thread
/// to apply via [`EditorService::apply_script_build_result`].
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
    let package_defines = managed_package_defines_for_manifest(&manifest)?;
    // Raw workspace runs rebuild the editor-side .NET projects before compiling
    // user scripts. Bundled app runs consume the bundled DLLs instead; rebuilding
    // repo-hosted helper projects from an app process runs into macOS document
    // access boundaries and is not part of the packaged editor contract.
    let mut editor_dotnet_tools = resolve_editor_dotnet_tools();
    if editor_dotnet_tools
        .as_ref()
        .is_none_or(EditorDotnetTools::can_rebuild_workspace_projects)
    {
        ensure_source_generator_dll(cancel, project_dir)?;
        ensure_editor_engine_dll(cancel, project_dir)?;
        editor_dotnet_tools = resolve_editor_dotnet_tools();
    }
    refresh_directory_build_props(project_dir, editor_dotnet_tools.as_ref(), &package_defines)?;
    let csproj = scaffold::ensure_csproj(project_dir, &manifest.project.name)?;
    let output_dir = project_dir.join(EDITOR_SCRIPT_OUTPUT_DIR);
    std::fs::create_dir_all(&output_dir)?;

    let mut command = Command::new("dotnet");
    command
        .arg("build")
        .arg(&csproj)
        .arg("-c")
        .arg("Debug")
        .arg("-o")
        .arg(&output_dir)
        .arg("-p:UseSharedCompilation=false")
        .arg("-p:GenerateRuntimeConfigurationFiles=true")
        .arg(msbuild_property_arg(
            "AcaciaEnginePackageDefines",
            &package_defines,
        ))
        .current_dir(project_dir)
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

    run_field_scanner(
        &csproj,
        &output_dir,
        &project_dir.join(".acacia-cache/field-scanner/editor"),
        editor_dotnet_tools.as_ref(),
        cancel,
    )?;

    let (behaviors, descriptor_status) = load_script_behavior_manifest(project_dir)?;
    // The scanner just ran and would have failed the build above on a hard
    // descriptor-load error, but a behaviour-without-descriptor mismatch can still
    // slip through (e.g. a partial/older output). Surface it on the success line so
    // the user knows why the freshly built scripts show no inspector fields.
    let descriptor_warning =
        descriptor_status_console(&descriptor_status, !behaviors.is_empty()).map(|(_, msg)| msg);
    Ok(BuildOutcome {
        info_message: format!("C# scripts built to {}.", output_dir.display()),
        output_dir,
        behaviors,
        descriptor_warning,
    })
}

/// Synchronous script build: prepare params from `state`, run the blocking build,
/// and apply the result back into `state`. Reimplemented on top of the split
/// prepare/run/apply trio so the synchronous host route and the background job
/// share one code path with identical behavior. The state writes here mirror
/// [`EditorService::apply_script_build_result`].
pub fn build_project_scripts(state: &mut EditorState) -> Result<(), EditorProjectError> {
    let params = prepare_build_scripts_params(state.project_path())?;
    // The synchronous host route is not user-cancellable; hand it a fresh,
    // never-tripped handle so it behaves exactly as before.
    let outcome = run_build_scripts_blocking(&params, &BuildCancelHandle::new())?;
    state.report_info(outcome.info_message, "scripting");
    if let Some(warning) = outcome.descriptor_warning {
        state.report_warn(warning, "scripting");
    }
    state.set_script_behavior_manifest(outcome.behaviors, None);
    state.mark_scripts_saved();
    Ok(())
}

pub(super) fn write_directory_build_props_if_available(
    project_dir: &Path,
) -> Result<(), EditorProjectError> {
    let Some(paths) = resolve_engine_paths() else {
        return Ok(());
    };
    let manifest = ProjectManifest::load(project_dir)?;
    let package_defines = managed_package_defines_for_manifest(&manifest)?;
    scaffold::generate_directory_build_props(project_dir, &paths, &package_defines)?;
    Ok(())
}

fn refresh_directory_build_props(
    project_dir: &Path,
    tools: Option<&EditorDotnetTools>,
    package_defines: &str,
) -> Result<(), EditorProjectError> {
    if let Some(tools) = tools {
        scaffold::generate_directory_build_props(
            project_dir,
            &tools.engine_paths,
            package_defines,
        )?;
        return Ok(());
    }
    if project_dir.join("Directory.Build.props").exists() {
        return Ok(());
    }
    Err(EditorProjectError::EnginePathsUnavailable)
}

pub(super) fn resolve_engine_paths() -> Option<scaffold::EnginePaths> {
    resolve_editor_dotnet_tools().map(|tools| tools.engine_paths)
}

pub(super) fn managed_package_defines_for_manifest(
    manifest: &ProjectManifest,
) -> Result<String, EditorProjectError> {
    let packages = manifest.resolve_engine_packages()?;
    Ok(acacia_engine_packages::managed_engine_package_defines(
        &packages,
    ))
}

pub(super) fn msbuild_property_arg(name: &str, value: &str) -> String {
    format!("-p:{name}={}", msbuild_escape_property_value(value))
}

fn msbuild_escape_property_value(value: &str) -> String {
    value.replace('%', "%25").replace(';', "%3B")
}

fn resolve_editor_dotnet_tools() -> Option<EditorDotnetTools> {
    let workspace_candidates = workspace_dotnet_tool_candidates();

    if let Ok(dir) = std::env::var("ACACIA_ENGINE_DIR") {
        let mut candidates = vec![PathBuf::from(dir)];
        candidates.extend(workspace_candidates.iter().cloned());
        if let Some(tools) = resolve_editor_dotnet_tools_from_candidates(
            EditorDotnetToolSource::ExplicitEngineDir,
            &candidates,
        ) {
            return Some(tools);
        }
    }

    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe
            .parent()
            .and_then(Path::parent)
            .map(|path| path.join("lib/dotnet"))
        {
            if let Some(tools) = resolve_editor_dotnet_tools_from_candidates(
                EditorDotnetToolSource::AppBundle,
                &[dir],
            ) {
                return Some(tools);
            }
        }
    }

    if !workspace_candidates.is_empty() {
        return resolve_editor_dotnet_tools_from_candidates(
            EditorDotnetToolSource::Workspace,
            &workspace_candidates,
        );
    }

    None
}

fn workspace_dotnet_tool_candidates() -> Vec<PathBuf> {
    let Some(workspace) = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .map(Path::to_path_buf)
    else {
        return Vec::new();
    };
    vec![
        workspace.join("dotnet/Acacia/Engine/bin/Debug/net10.0"),
        workspace.join("dotnet/Acacia/SourceGenerator/bin/Debug/netstandard2.0"),
        workspace.join("dotnet/Acacia/FieldScanner/bin/Debug/net10.0"),
    ]
}

pub(super) fn resolve_editor_dotnet_tools_from_candidates(
    source: EditorDotnetToolSource,
    candidates: &[PathBuf],
) -> Option<EditorDotnetTools> {
    let engine_dll = candidates
        .iter()
        .map(|candidate| candidate.join("Acacia.Engine.dll"))
        .find(|path| path.exists())?;

    let source_generator_dll = candidates.iter().find_map(|candidate| {
        [
            candidate.join("Acacia.SourceGenerator.dll"),
            candidate.join("analyzers/Acacia.SourceGenerator.dll"),
        ]
        .into_iter()
        .find(|path| path.exists())
    });

    let field_scanner_dll = candidates
        .iter()
        .map(|candidate| candidate.join("FieldScanner.dll"))
        .find(|path| path.exists());

    Some(EditorDotnetTools {
        engine_paths: scaffold::EnginePaths {
            engine_dll,
            source_generator_dll,
        },
        field_scanner_dll,
        source,
    })
}

/// Rebuild the Acacia source generator from source so the prebuilt analyzer DLL
/// the script build consumes is up to date.
///
/// The editor's `Directory.Build.props` wires the generator in as a *prebuilt*
/// `<Analyzer Include="…/SourceGenerator/bin/Debug/netstandard2.0/Acacia.SourceGenerator.dll" />`
/// (see `acacia_project::scaffold::generate_directory_build_props`). MSBuild
/// treats that path as an opaque input and never builds the generator's csproj,
/// so an engine-side generator edit leaves a stale DLL emitting the old
/// behaviour-manifest schema. `dotnet build -c Debug` of the csproj rebuilds it
/// into exactly that `Debug/netstandard2.0` output the props file points at; the
/// build is incremental (~1s when already current), so running it every time is
/// cheap. Failures surface in the editor console like any other build failure.
///
/// In an installed/packaged editor with no source checkout the generator csproj
/// is absent — there is nothing to rebuild and the shipped DLL is authoritative,
/// so we skip silently (mirroring the NativeAOT builder's behaviour).
pub(super) fn ensure_source_generator_dll(
    cancel: &BuildCancelHandle,
    working_dir: &Path,
) -> Result<(), EditorProjectError> {
    if cancel.is_cancelled() {
        return Err(EditorProjectError::BuildCancelled);
    }
    let workspace = workspace_root();
    let generator_project =
        workspace.join("dotnet/Acacia/SourceGenerator/Acacia.SourceGenerator.csproj");
    if !generator_project.exists() {
        return Ok(());
    }

    let mut command = Command::new("dotnet");
    command
        .arg("build")
        .arg(&generator_project)
        .arg("-c")
        .arg("Debug")
        .arg("--nologo")
        .arg("-v")
        .arg("quiet")
        .current_dir(working_dir)
        .env("PWD", working_dir);
    let output = run_cancellable_command(command, cancel, |err| {
        EditorProjectError::DotnetUnavailable(err.to_string())
    })?;

    if output.status.success() {
        return Ok(());
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    Err(EditorProjectError::SourceGeneratorBuildFailed(format!(
        "stdout: {}; stderr: {}",
        stdout.trim(),
        stderr.trim()
    )))
}

/// Rebuild the editor-facing engine DLL so the scripts-native editor output
/// references an `Acacia.Engine.dll` that contains editor-only reload entry
/// points such as `ReloadBridge`.
fn ensure_editor_engine_dll(
    cancel: &BuildCancelHandle,
    working_dir: &Path,
) -> Result<(), EditorProjectError> {
    if cancel.is_cancelled() {
        return Err(EditorProjectError::BuildCancelled);
    }
    let workspace = workspace_root();
    let engine_project = workspace.join("dotnet/Acacia/Engine/Acacia.Engine.csproj");
    if !engine_project.exists() {
        return Ok(());
    }

    let mut command = Command::new("dotnet");
    command
        .arg("build")
        .arg(&engine_project)
        .arg("-c")
        .arg("Debug")
        .arg("--nologo")
        .arg("-v")
        .arg("quiet")
        .arg("-p:AcaciaEditor=true")
        .current_dir(working_dir)
        .env("PWD", working_dir);
    let output = run_cancellable_command(command, cancel, |err| {
        EditorProjectError::DotnetUnavailable(err.to_string())
    })?;

    if output.status.success() {
        return Ok(());
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    Err(EditorProjectError::EngineBuildFailed(format!(
        "stdout: {}; stderr: {}",
        stdout.trim(),
        stderr.trim()
    )))
}

fn run_field_scanner(
    csproj: &Path,
    output_dir: &Path,
    field_scan_output_dir: &Path,
    tools: Option<&EditorDotnetTools>,
    cancel: &BuildCancelHandle,
) -> Result<(), EditorProjectError> {
    if cancel.is_cancelled() {
        return Err(EditorProjectError::BuildCancelled);
    }
    let assembly = output_dir.join(format!("{}.dll", managed_assembly_name(csproj)));
    if !assembly.exists() {
        return Err(EditorProjectError::DotnetBuildFailed(format!(
            "compiled script assembly {} was not found",
            assembly.display()
        )));
    }

    std::fs::create_dir_all(field_scan_output_dir)?;
    let mut command = Command::new("dotnet");
    if let Some(scanner_dll) = tools.and_then(|tools| tools.field_scanner_dll.as_ref()) {
        command.arg(scanner_dll);
    } else {
        let workspace = workspace_root();
        let scanner_project = workspace.join("dotnet/Acacia/FieldScanner/FieldScanner.csproj");
        if !scanner_project.exists() {
            return Err(EditorProjectError::FieldScannerUnavailable(
                scanner_project.display().to_string(),
            ));
        }
        command
            .arg("run")
            .arg("--project")
            .arg(&scanner_project)
            .arg("--");
    }
    command
        .arg("--assembly")
        .arg(&assembly)
        .arg("--rust-output")
        .arg(field_scan_output_dir)
        .arg("--bin-output")
        .arg(output_dir)
        .current_dir(output_dir)
        .env("PWD", output_dir);
    let output = run_cancellable_command(command, cancel, |err| {
        EditorProjectError::DotnetUnavailable(err.to_string())
    })?;

    if output.status.success() {
        return Ok(());
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    Err(EditorProjectError::FieldScannerFailed(format!(
        "stdout: {}; stderr: {}",
        stdout.trim(),
        stderr.trim()
    )))
}

fn managed_assembly_name(csproj: &Path) -> String {
    let stem = csproj
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or("GameAssembly");
    let Ok(text) = std::fs::read_to_string(csproj) else {
        return stem.to_string();
    };
    let Some(start) = text.find("<AssemblyName>") else {
        return stem.to_string();
    };
    let value_start = start + "<AssemblyName>".len();
    let Some(relative_end) = text[value_start..].find("</AssemblyName>") else {
        return stem.to_string();
    };
    let value = text[value_start..value_start + relative_end].trim();
    if value.is_empty() {
        stem.to_string()
    } else {
        value.to_string()
    }
}

pub(super) fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf()
}
