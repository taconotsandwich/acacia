use std::path::{Path, PathBuf};

use acacia_paths::install::InstallLayout;
use acacia_project::scaffold::ScaffoldOptions;

use crate::error::CliError;

pub fn cmd_new(name: &str, force: bool, template: &str, no_git: bool) -> Result<(), CliError> {
    let engine_paths =
        resolve_engine_paths(std::env::var("ACACIA_ENGINE_DIR").ok().map(PathBuf::from));
    let project_dir = Path::new(name);
    let project_name = project_dir
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(name);
    let options = ScaffoldOptions {
        force,
        template_id: template.to_string(),
        skip_git_init: no_git,
        engine_paths: engine_paths.as_ref(),
    };
    acacia_project::scaffold::create_project(project_dir, project_name, options)
        .map_err(|e| CliError::Other(e.to_string()))?;

    if engine_paths.is_none() {
        eprintln!(
            "warning: engine DLLs not found. Set ACACIA_ENGINE_DIR or build the engine to enable C# scripting."
        );
    }

    Ok(())
}

/// Resolve paths to engine DLLs (Acacia.Engine.dll, Acacia.SourceGenerator.dll).
///
/// Resolution order for engine DLL:
/// 1. `engine_dir`, which `acacia new` takes from `ACACIA_ENGINE_DIR`
/// 2. The install's own `lib/dotnet` when the CLI runs from one, otherwise
///    the workspace debug build of the source checkout it was built from
///
/// Source generator is searched in the same directories plus an `analyzers/` subdirectory.
pub(crate) fn resolve_engine_paths(
    engine_dir: Option<PathBuf>,
) -> Option<acacia_project::scaffold::EnginePaths> {
    use acacia_project::scaffold::EnginePaths;

    let mut candidates: Vec<PathBuf> = engine_dir.into_iter().collect();

    let layout = InstallLayout::current();
    let workspace_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .map(|p| p.to_path_buf());
    if let Some(bundle) = layout.as_ref().and_then(InstallLayout::bundle) {
        candidates.push(bundle.dotnet_dir());
    } else if let Some(ws) = workspace_path {
        candidates.push(ws.join("target/dotnet/bin/Acacia.Engine/Debug/net10.0"));
        // `acacia build` builds the source generator in Release, so that output
        // is the current one; Debug stays for a hand-built generator.
        candidates.push(ws.join("target/dotnet/bin/Acacia.SourceGenerator/Release/netstandard2.0"));
        candidates.push(ws.join("target/dotnet/bin/Acacia.SourceGenerator/Debug/netstandard2.0"));
    }

    let mut engine_dll: Option<PathBuf> = None;
    for candidate in &candidates {
        let path = candidate.join("Acacia.Engine.dll");
        if path.exists() {
            engine_dll = Some(path);
            break;
        }
    }

    let engine_dll = engine_dll?;

    let mut source_generator_dll: Option<PathBuf> = None;
    for candidate in &candidates {
        for sub in &[
            "Acacia.SourceGenerator.dll",
            "analyzers/Acacia.SourceGenerator.dll",
        ] {
            let path = candidate.join(sub);
            if path.exists() {
                source_generator_dll = Some(path);
                break;
            }
        }
        if source_generator_dll.is_some() {
            break;
        }
    }

    if source_generator_dll.is_none() {
        eprintln!(
            "warning: Acacia.SourceGenerator.dll not found; source generator will not be available."
        );
    }

    Some(EnginePaths {
        editor_dll: acacia_project::scaffold::editor_dll_beside(&engine_dll),
        engine_dll,
        source_generator_dll,
        // Scaffolding runs before anything is built, and `acacia build` /
        // editor-open regenerate Directory.Build.props with the weave target
        // wired in, so the initial scaffold omits it.
        weaver_dll: None,
    })
}

#[cfg(test)]
#[path = "tests/new_project/mod.rs"]
mod tests;
