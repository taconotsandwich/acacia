use std::path::{Path, PathBuf};

use acacia_paths::install::{Bundle, InstallLayout};
use acacia_project::{manifest::ProjectManifest, scaffold};

use crate::project::EditorProjectError;

use super::process::{BuildCancelHandle, run_cancellable_command};

pub(in crate::project) struct EditorDotnetTools {
    pub(in crate::project) engine_paths: scaffold::EnginePaths,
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
    let packages = managed_packages_for_manifest(&manifest)?;
    let package_script_projects = resolve_existing_package_script_projects(project_dir, &manifest)?;
    let entry_csproj = resolve_entry_game_csproj(project_dir, &manifest);
    scaffold::generate_directory_build_props(
        project_dir,
        &paths,
        &packages,
        entry_csproj.as_deref(),
        &package_script_projects,
    )?;
    Ok(())
}

pub(super) fn refresh_directory_build_props(
    project_dir: &Path,
    tools: Option<&EditorDotnetTools>,
    packages: &acacia_engine_packages::ResolvedEnginePackages,
    entry_csproj: Option<&Path>,
) -> Result<(), EditorProjectError> {
    let manifest = ProjectManifest::load(project_dir)?;
    let package_script_projects = resolve_existing_package_script_projects(project_dir, &manifest)?;
    if let Some(tools) = tools {
        scaffold::generate_directory_build_props(
            project_dir,
            &tools.engine_paths,
            packages,
            entry_csproj,
            &package_script_projects,
        )?;
        return Ok(());
    }
    if project_dir.join("Directory.Build.props").exists() && package_script_projects.is_empty() {
        return Ok(());
    }
    Err(EditorProjectError::EnginePathsUnavailable)
}

pub(in crate::project) fn resolve_existing_package_script_projects(
    project_dir: &Path,
    manifest: &ProjectManifest,
) -> Result<Vec<PathBuf>, EditorProjectError> {
    let mut package_dirs = std::collections::BTreeMap::<String, PathBuf>::new();
    let mut unresolved = std::collections::BTreeSet::<String>::new();
    let lockfile_path = project_dir.join("packages.lock");
    if lockfile_path.is_file() {
        let text = std::fs::read_to_string(&lockfile_path)?;
        let lockfile = acacia_pkg::lockfile::Lockfile::from_toml(&text)
            .map_err(|error| EditorProjectError::PackageScriptsInvalid(error.to_string()))?;
        let checkouts = acacia_pkg::checkout::Checkout::new(project_dir);
        for package in lockfile.packages {
            let checkout = checkouts.checkout_dir(&package.name);
            if checkout.is_dir() {
                package_dirs.insert(package.name, checkout);
            } else {
                unresolved.insert(package.name);
            }
        }
    }

    let overrides = acacia_pkg::local_overrides::LocalOverrides::load(project_dir)
        .map_err(|error| EditorProjectError::PackageScriptsInvalid(error.to_string()))?;
    for (name, dependency) in &manifest.packages {
        let path = overrides
            .get(name)
            .map(Path::to_path_buf)
            .or_else(|| dependency.path.as_ref().map(PathBuf::from));
        let Some(path) = path else {
            continue;
        };
        let path = if path.is_absolute() {
            path
        } else {
            project_dir.join(path)
        };
        if path.is_dir() {
            package_dirs.insert(name.clone(), path);
            unresolved.remove(name);
        } else {
            return Err(EditorProjectError::PackageScriptsInvalid(format!(
                "package '{name}' resolves to missing directory {}; run an Acacia package build/install before Build Scripts",
                path.display()
            )));
        }
    }

    for name in manifest.packages.keys() {
        if !package_dirs.contains_key(name) {
            unresolved.insert(name.clone());
        }
    }
    if !unresolved.is_empty() {
        return Err(EditorProjectError::PackageScriptsInvalid(format!(
            "package sources are unavailable for {}; run an Acacia package build/install before Build Scripts",
            unresolved.into_iter().collect::<Vec<_>>().join(", ")
        )));
    }

    acacia_pkg::csharp::resolve_package_script_projects(
        &package_dirs.into_iter().collect::<Vec<_>>(),
    )
    .map(|projects| {
        projects
            .into_iter()
            .map(|project| project.project_path)
            .collect()
    })
    .map_err(|error| EditorProjectError::PackageScriptsInvalid(error.to_string()))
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
        &project_dir.join("assets/scripts/csharp"),
        manifest.scripting.entry_assembly.as_deref(),
    )
    .ok()
    .map(|path| path.canonicalize().unwrap_or(path))
}

pub(in crate::project) fn resolve_engine_paths() -> Option<scaffold::EnginePaths> {
    resolve_editor_dotnet_tools().map(|tools| tools.engine_paths)
}

pub(in crate::project) fn managed_packages_for_manifest(
    manifest: &ProjectManifest,
) -> Result<acacia_engine_packages::ResolvedEnginePackages, EditorProjectError> {
    Ok(manifest.resolve_engine_packages()?)
}

pub(in crate::project) fn msbuild_property_arg(name: &str, value: &str) -> String {
    format!("-p:{name}={}", msbuild_escape_property_value(value))
}

fn msbuild_escape_property_value(value: &str) -> String {
    value.replace('%', "%25").replace(';', "%3B")
}

pub(super) fn resolve_editor_dotnet_tools() -> Option<EditorDotnetTools> {
    let bundled = bundled_dotnet_dir();
    let (workspace, editor_dir) = match bundled {
        Some(_) => (Vec::new(), None),
        None => (
            workspace_dotnet_tool_candidates(),
            crate::project::resolve_editor_dotnet_dir(),
        ),
    };
    resolve_editor_dotnet_tools_in(
        std::env::var_os("ACACIA_ENGINE_DIR").map(PathBuf::from),
        bundled,
        &workspace,
        editor_dir.as_deref(),
    )
}

/// The managed assemblies the running editor's install ships, or `None` when
/// the editor runs out of cargo output.
pub(super) fn bundled_dotnet_dir() -> Option<PathBuf> {
    InstallLayout::current()?.bundle().map(Bundle::dotnet_dir)
}

/// An install consumes only the assemblies it ships. Only an editor run out
/// of cargo output falls back to the repository's own `target/dotnet`, the
/// output the build rebuilds before it compiles scripts. That engine output
/// holds no `Acacia.Editor.dll`, so such an editor references the one in
/// `editor_dir`, the managed editor build it loads the scripts beside.
pub(in crate::project) fn resolve_editor_dotnet_tools_in(
    engine_dir: Option<PathBuf>,
    bundled: Option<PathBuf>,
    workspace: &[PathBuf],
    editor_dir: Option<&Path>,
) -> Option<EditorDotnetTools> {
    if let Some(dir) = engine_dir {
        let mut candidates = vec![dir];
        candidates.extend(workspace.iter().cloned());
        if let Some(tools) = resolve_editor_dotnet_tools_from_candidates(
            EditorDotnetToolSource::ExplicitEngineDir,
            &candidates,
        ) {
            return Some(tools);
        }
    }
    match bundled {
        Some(dir) => {
            resolve_editor_dotnet_tools_from_candidates(EditorDotnetToolSource::AppBundle, &[dir])
        }
        None => {
            let mut tools = resolve_editor_dotnet_tools_from_candidates(
                EditorDotnetToolSource::Workspace,
                workspace,
            )?;
            if tools.engine_paths.editor_dll.is_none() {
                tools.engine_paths.editor_dll = editor_dir.map(|dir| dir.join("Acacia.Editor.dll"));
            }
            Some(tools)
        }
    }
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
        workspace.join("target/dotnet/bin/Acacia.Engine/Debug/net10.0"),
        workspace.join("target/dotnet/bin/Acacia.SourceGenerator/Debug/netstandard2.0"),
        workspace.join("target/dotnet/bin/Acacia.Weaver/Release/net10.0"),
        workspace.join("target/dotnet/bin/Acacia.Weaver/Debug/net10.0"),
    ]
}

pub(in crate::project) fn resolve_editor_dotnet_tools_from_candidates(
    source: EditorDotnetToolSource,
    candidates: &[PathBuf],
) -> Option<EditorDotnetTools> {
    let engine_dll = candidates
        .iter()
        .map(|candidate| candidate.join("Acacia.Engine.dll"))
        .find(|path| acacia_engine_packages::is_editor_managed_engine_assembly(path))?;

    let source_generator_dll = candidates.iter().find_map(|candidate| {
        [
            candidate.join("Acacia.SourceGenerator.dll"),
            candidate.join("analyzers/Acacia.SourceGenerator.dll"),
        ]
        .into_iter()
        .find(|path| path.exists())
    });

    let weaver_dll = candidates
        .iter()
        .map(|candidate| candidate.join("Acacia.Weaver.dll"))
        .find(|path| path.exists());

    Some(EditorDotnetTools {
        engine_paths: scaffold::EnginePaths {
            editor_dll: scaffold::editor_dll_beside(&engine_dll),
            engine_dll,
            source_generator_dll,
            weaver_dll,
        },
        source,
    })
}

/// Rebuild the Acacia source generator from source so the prebuilt analyzer DLL
/// the script build consumes is up to date. Installed app bundles skip this and
/// consume their bundled DLLs as authoritative build inputs.
pub(in crate::project) fn ensure_source_generator_dll(
    cancel: &BuildCancelHandle,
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

    let dotnet = super::dotnet_sdk()?;
    let mut command = dotnet.command_in(&workspace);
    command
        .arg("build")
        .arg(&generator_project)
        .arg("-c")
        .arg("Debug")
        .arg("--nologo")
        .arg("-v")
        .arg("quiet")
        .env("PWD", &workspace);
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
) -> Result<(), EditorProjectError> {
    if cancel.is_cancelled() {
        return Err(EditorProjectError::BuildCancelled);
    }
    let workspace = workspace_root();
    let weaver_project = workspace.join("dotnet/Acacia/Weaver/Acacia.Weaver.csproj");
    if !weaver_project.exists() {
        return Ok(());
    }

    let dotnet = super::dotnet_sdk()?;
    let mut command = dotnet.command_in(&workspace);
    command
        .arg("build")
        .arg(&weaver_project)
        .arg("-c")
        .arg("Release")
        .arg("--nologo")
        .arg("-v")
        .arg("quiet")
        .env("PWD", &workspace);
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
    package_defines: Option<&str>,
) -> Result<PathBuf, EditorProjectError> {
    if cancel.is_cancelled() {
        return Err(EditorProjectError::BuildCancelled);
    }
    let workspace = workspace_root();
    let engine_project = workspace.join("dotnet/Acacia/Engine/Acacia.Engine.csproj");
    if !engine_project.exists() {
        return Err(EditorProjectError::EnginePathsUnavailable);
    }

    let dotnet = super::dotnet_sdk()?;
    let mut command = dotnet.command_in(&workspace);
    command
        .arg("build")
        .arg(&engine_project)
        .arg("-c")
        .arg("Debug")
        .arg("--nologo")
        .arg("-v")
        .arg("quiet")
        .arg("-p:AcaciaEditor=true")
        .env("PWD", &workspace);
    let engine_dll = if let Some(defines) = package_defines {
        let key = acacia_asset::hash_bytes(defines.as_bytes());
        let artifacts = workspace.join("target/dotnet/packages").join(key.as_str());
        let output_dir = artifacts.join("engine");
        command
            .arg(msbuild_property_arg("AcaciaEnginePackageDefines", defines))
            .arg("--artifacts-path")
            .arg(&artifacts)
            .arg("-o")
            .arg(&output_dir);
        output_dir.join("Acacia.Engine.dll")
    } else {
        workspace.join("target/dotnet/bin/Acacia.Engine/Debug/net10.0/Acacia.Engine.dll")
    };
    let output = run_cancellable_command(command, cancel, |err| {
        EditorProjectError::DotnetUnavailable(err.to_string())
    })?;

    if output.status.success() {
        return Ok(engine_dll);
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    Err(EditorProjectError::EngineBuildFailed(format!(
        "stdout: {}; stderr: {}",
        stdout.trim(),
        stderr.trim()
    )))
}

/// Extracts shipped metadata from the exact post-weave assembly graph and returns its
/// resolved path, so callers (namely [`super::run_build_scripts_blocking`]) can
/// report the exact assembly the build produced without re-deriving the
/// `AssemblyName` convention a second time.
pub(super) fn run_script_metadata_extraction(
    csproj: &Path,
    output_dir: &Path,
    metadata_assembly_list: &Path,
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

    let weaver_dll = tools
        .and_then(|resolved| resolved.engine_paths.weaver_dll.as_deref())
        .ok_or_else(|| EditorProjectError::WeaverUnavailable("Acacia.Weaver.dll".to_string()))?;
    let assemblies = load_metadata_assemblies(metadata_assembly_list)?;
    let dotnet = super::dotnet_sdk()?;
    let mut command = dotnet.command_in(output_dir);
    command.arg(weaver_dll).arg("--metadata");
    for assembly in &assemblies {
        command.arg("--assembly").arg(assembly);
    }
    command
        .arg("--rust-output-dir")
        .arg(output_dir)
        .arg("--binary-output-dir")
        .arg(output_dir)
        .env("PWD", output_dir);
    let output = run_cancellable_command(command, cancel, |err| {
        EditorProjectError::DotnetUnavailable(err.to_string())
    })?;

    if output.status.success() {
        require_script_metadata_artifacts(output_dir)?;
        return Ok(assembly);
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    Err(EditorProjectError::ScriptMetadataFailed(format!(
        "stdout: {}; stderr: {}",
        stdout.trim(),
        stderr.trim()
    )))
}

/// Refuses an extraction that left out a file the editor reads afterwards.
pub(in crate::project) fn require_script_metadata_artifacts(
    output_dir: &Path,
) -> Result<(), EditorProjectError> {
    for artifact in [
        "script_fields.rs",
        "field_map.bin",
        "behavior_manifest.json",
        "data_manifest.json",
        "descriptor_manifest.json",
        "behavior_task_manifest.json",
    ] {
        let path = output_dir.join(artifact);
        if !path.is_file() {
            return Err(EditorProjectError::ScriptMetadataFailed(format!(
                "Acacia.Weaver did not produce {}",
                path.display()
            )));
        }
    }
    Ok(())
}

pub(super) fn reset_metadata_assembly_list(path: &Path) -> Result<(), EditorProjectError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    if path.exists() {
        std::fs::remove_file(path)?;
    }
    Ok(())
}

pub(in crate::project) fn load_metadata_assemblies(
    path: &Path,
) -> Result<Vec<PathBuf>, EditorProjectError> {
    let text = std::fs::read_to_string(path).map_err(|error| {
        EditorProjectError::ScriptMetadataFailed(format!(
            "managed build did not produce metadata assembly list {}: {error}",
            path.display()
        ))
    })?;
    let mut assemblies = Vec::new();
    for raw in text.lines() {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let assembly = PathBuf::from(trimmed);
        if assembly.extension().and_then(|value| value.to_str()) != Some("dll") {
            return Err(EditorProjectError::ScriptMetadataFailed(format!(
                "metadata assembly list contains a non-DLL path: {}",
                assembly.display()
            )));
        }
        assemblies.push(assembly.canonicalize().map_err(|error| {
            EditorProjectError::ScriptMetadataFailed(format!(
                "metadata assembly {} is unavailable: {error}",
                assembly.display()
            ))
        })?);
    }
    assemblies.sort();
    assemblies.dedup();
    if assemblies.is_empty() {
        return Err(EditorProjectError::ScriptMetadataFailed(
            "managed build metadata assembly list was empty".to_string(),
        ));
    }
    Ok(assemblies)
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
