use std::path::{Path, PathBuf};
use std::process::Command;

use acacia_project::{manifest::ProjectManifest, scaffold};

use crate::project::EditorProjectError;

use super::process::{run_cancellable_command, BuildCancelHandle};

pub(in crate::project) struct EditorDotnetTools {
    pub(in crate::project) engine_paths: scaffold::EnginePaths,
    pub(in crate::project) field_scanner_dll: Option<PathBuf>,
    pub(in crate::project) source: EditorDotnetToolSource,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::project) enum EditorDotnetToolSource {
    ExplicitEngineDir,
    AppBundle,
    Workspace,
}

impl EditorDotnetTools {
    pub(in crate::project) fn can_rebuild_workspace_projects(&self) -> bool {
        self.source == EditorDotnetToolSource::Workspace
    }
}

pub(in crate::project) fn write_directory_build_props_if_available(
    project_dir: &Path,
) -> Result<(), EditorProjectError> {
    let Some(paths) = resolve_engine_paths() else {
        return Ok(());
    };
    let manifest = ProjectManifest::load(project_dir)?;
    let package_defines = managed_package_defines_for_manifest(&manifest)?;
    let entry_csproj = resolve_entry_game_csproj(project_dir, &manifest);
    scaffold::generate_directory_build_props(
        project_dir,
        &paths,
        &package_defines,
        entry_csproj.as_deref(),
    )?;
    Ok(())
}

pub(super) fn refresh_directory_build_props(
    project_dir: &Path,
    tools: Option<&EditorDotnetTools>,
    package_defines: &str,
    entry_csproj: Option<&Path>,
) -> Result<(), EditorProjectError> {
    if let Some(tools) = tools {
        scaffold::generate_directory_build_props(
            project_dir,
            &tools.engine_paths,
            package_defines,
            entry_csproj,
        )?;
        return Ok(());
    }
    if project_dir.join("Directory.Build.props").exists() {
        return Ok(());
    }
    Err(EditorProjectError::EnginePathsUnavailable)
}

/// Best-effort resolution of the entry game csproj for props generation. Returns
/// `None` when scripts are absent or the entry is ambiguous; in the ambiguous
/// case the build step itself surfaces the loud error, so props generation stays
/// non-fatal here (it only omits the entry-assembly gating).
pub(in crate::project) fn resolve_entry_game_csproj(
    project_dir: &Path,
    manifest: &ProjectManifest,
) -> Option<PathBuf> {
    scaffold::resolve_entry_csproj(
        &project_dir.join("assets/scripts"),
        manifest.scripting.entry_assembly.as_deref(),
    )
    .ok()
    .map(|path| path.canonicalize().unwrap_or(path))
}

pub(in crate::project) fn resolve_engine_paths() -> Option<scaffold::EnginePaths> {
    resolve_editor_dotnet_tools().map(|tools| tools.engine_paths)
}

pub(in crate::project) fn managed_package_defines_for_manifest(
    manifest: &ProjectManifest,
) -> Result<String, EditorProjectError> {
    let packages = manifest.resolve_engine_packages()?;
    Ok(acacia_engine_packages::managed_engine_package_defines(
        &packages,
    ))
}

pub(in crate::project) fn msbuild_property_arg(name: &str, value: &str) -> String {
    format!("-p:{name}={}", msbuild_escape_property_value(value))
}

fn msbuild_escape_property_value(value: &str) -> String {
    value.replace('%', "%25").replace(';', "%3B")
}

pub(super) fn resolve_editor_dotnet_tools() -> Option<EditorDotnetTools> {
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
        workspace.join("dotnet/Acacia/Weaver/bin/Release/net10.0"),
        workspace.join("dotnet/Acacia/Weaver/bin/Debug/net10.0"),
    ]
}

pub(in crate::project) fn resolve_editor_dotnet_tools_from_candidates(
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

    let weaver_dll = candidates
        .iter()
        .map(|candidate| candidate.join("Acacia.Weaver.dll"))
        .find(|path| path.exists());

    Some(EditorDotnetTools {
        engine_paths: scaffold::EnginePaths {
            engine_dll,
            source_generator_dll,
            weaver_dll,
        },
        field_scanner_dll,
        source,
    })
}

/// Rebuild the Acacia source generator from source so the prebuilt analyzer DLL
/// the script build consumes is up to date. Installed app bundles skip this and
/// consume their bundled DLLs as authoritative build inputs.
pub(in crate::project) fn ensure_source_generator_dll(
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

/// Build the Acacia IL weaver from source so the weave target injected into the
/// project's `Directory.Build.props` has a binary to invoke. Mirrors
/// [`ensure_source_generator_dll`]; installed app bundles consume their bundled
/// `Acacia.Weaver.dll` instead of rebuilding. Built in `Release` to match the
/// path [`resolve_editor_dotnet_tools_from_candidates`] probes first.
pub(in crate::project) fn ensure_weaver_dll(
    cancel: &BuildCancelHandle,
    working_dir: &Path,
) -> Result<(), EditorProjectError> {
    if cancel.is_cancelled() {
        return Err(EditorProjectError::BuildCancelled);
    }
    let workspace = workspace_root();
    let weaver_project = workspace.join("dotnet/Acacia/Weaver/Acacia.Weaver.csproj");
    if !weaver_project.exists() {
        return Ok(());
    }

    let mut command = Command::new("dotnet");
    command
        .arg("build")
        .arg(&weaver_project)
        .arg("-c")
        .arg("Release")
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
    Err(EditorProjectError::WeaverBuildFailed(format!(
        "stdout: {}; stderr: {}",
        stdout.trim(),
        stderr.trim()
    )))
}

pub(super) fn ensure_editor_engine_dll(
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

/// Runs the field scanner over the just-built script assembly and returns its
/// resolved path, so callers (namely [`super::run_build_scripts_blocking`]) can
/// report the exact assembly the build produced without re-deriving the
/// `AssemblyName` convention a second time.
pub(super) fn run_field_scanner(
    csproj: &Path,
    output_dir: &Path,
    field_scan_output_dir: &Path,
    tools: Option<&EditorDotnetTools>,
    cancel: &BuildCancelHandle,
) -> Result<PathBuf, EditorProjectError> {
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
        return Ok(assembly);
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

pub(in crate::project) fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf()
}
