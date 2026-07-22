use std::path::{Path, PathBuf};

pub(super) fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf()
}

pub(super) fn resolve_engine_paths(
    exact_engine_dll: Option<PathBuf>,
) -> Option<acacia_project::scaffold::EnginePaths> {
    use acacia_project::scaffold::EnginePaths;

    let mut candidates: Vec<PathBuf> = Vec::new();

    if let Ok(dir) = std::env::var("ACACIA_ENGINE_DIR") {
        candidates.push(PathBuf::from(dir));
    }

    let workspace_root = workspace_root();
    candidates.push(workspace_root.join("dotnet/Acacia/Engine/bin/Debug/net10.0"));
    candidates.push(workspace_root.join("dotnet/Acacia/SourceGenerator/bin/Debug/netstandard2.0"));
    candidates.push(workspace_root.join("dotnet/Acacia/Weaver/bin/Release/net10.0"));
    candidates.push(workspace_root.join("dotnet/Acacia/Weaver/bin/Debug/net10.0"));

    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe
            .parent()
            .and_then(|p| p.parent())
            .map(|p| p.join("lib/dotnet"))
        {
            candidates.push(dir);
        }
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
        eprintln!("warning: Acacia.SourceGenerator.dll not found; source generator will not be available.");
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
        engine_dll,
        source_generator_dll,
        weaver_dll,
    })
}
