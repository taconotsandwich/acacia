use std::path::{Path, PathBuf};

pub(super) fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf()
}

/// In-repo directories probed, in order, for the managed engine assembly and
/// the managed build tools.
///
/// `acacia build` builds the IL weaver and the Roslyn source generator in
/// `Release` before it regenerates the project's `Directory.Build.props`, so
/// each tool's `Release` output is listed ahead of its `Debug` output: that is
/// the copy the build itself just produced. The `Debug` entries stay for a
/// developer who built either project by hand.
pub(super) fn engine_path_candidates(workspace_root: &Path) -> Vec<PathBuf> {
    vec![
        workspace_root.join("target/dotnet/bin/Acacia.Engine/Debug/net10.0"),
        workspace_root.join("target/dotnet/bin/Acacia.SourceGenerator/Release/netstandard2.0"),
        workspace_root.join("target/dotnet/bin/Acacia.SourceGenerator/Debug/netstandard2.0"),
        workspace_root.join("target/dotnet/bin/Acacia.Weaver/Release/net10.0"),
        workspace_root.join("target/dotnet/bin/Acacia.Weaver/Debug/net10.0"),
    ]
}

pub(super) fn resolve_engine_paths(
    exact_engine_dll: Option<PathBuf>,
) -> Option<acacia_project::scaffold::EnginePaths> {
    use acacia_project::scaffold::EnginePaths;

    let mut candidates: Vec<PathBuf> = Vec::new();

    if let Ok(dir) = std::env::var("ACACIA_ENGINE_DIR") {
        candidates.push(PathBuf::from(dir));
    }

    candidates.extend(engine_path_candidates(&workspace_root()));

    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe
            .parent()
            .and_then(|p| p.parent())
            .map(|p| p.join("lib/dotnet"))
    {
        candidates.push(dir);
    }

    let mut engine_dll = exact_engine_dll;
    if engine_dll.is_none() {
        for candidate in &candidates {
            let path = candidate.join("Acacia.Engine.dll");
            if path.exists() {
                engine_dll = Some(path);
                break;
            }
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

    let mut weaver_dll: Option<PathBuf> = None;
    for candidate in &candidates {
        let path = candidate.join("Acacia.Weaver.dll");
        if path.exists() {
            weaver_dll = Some(path);
            break;
        }
    }

    if weaver_dll.is_none() {
        eprintln!("warning: Acacia.Weaver.dll not found; the IL weave step will be skipped.");
    }

    Some(EnginePaths {
        editor_dll: acacia_project::scaffold::editor_dll_beside(&engine_dll),
        engine_dll,
        source_generator_dll,
        weaver_dll,
    })
}
