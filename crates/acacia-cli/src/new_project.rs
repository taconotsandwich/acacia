use std::path::{Path, PathBuf};

use acacia_project::scaffold::ScaffoldOptions;

use crate::error::CliError;

pub fn cmd_new(name: &str, force: bool, template: &str, no_git: bool) -> Result<(), CliError> {
    let template_id = template_id_arg(template);
    let engine_paths = resolve_engine_paths();
    let project_dir = Path::new(name);
    let project_name = project_dir
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(name);
    let options = ScaffoldOptions {
        force,
        template_id,
        skip_git_init: no_git,
        engine_paths: engine_paths.as_ref(),
    };
    acacia_project::scaffold::create_project(project_dir, project_name, options)
        .map_err(|e| CliError::Other(e.to_string()))?;

    if engine_paths.is_none() {
        eprintln!("warning: engine DLLs not found. Set ACACIA_ENGINE_DIR or build the engine to enable C# scripting.");
    }

    Ok(())
}

/// Map the `--template` flag to a scaffold template id. Empty or "default"
/// (clap's `default_value`) select the scaffold layer's own default
/// (`acacia_engine_packages::default_template_id`); any other value is
/// passed straight through and validated by `acacia_project::scaffold::create_project`,
/// whose error lists the live ids from `acacia_engine_packages::bundled_template_presets`.
fn template_id_arg(template: &str) -> Option<String> {
    let trimmed = template.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("default") {
        None
    } else {
        Some(trimmed.to_lowercase())
    }
}

/// Resolve paths to engine DLLs (Acacia.Engine.dll, Acacia.SourceGenerator.dll).
///
/// Resolution order for engine DLL:
/// 1. `ACACIA_ENGINE_DIR` environment variable
/// 2. Workspace debug build when running from a source checkout
/// 3. Relative to executable: `<exe_dir>/../lib/dotnet/`
///
/// Source generator is searched in the same directories plus an `analyzers/` subdirectory.
pub(crate) fn resolve_engine_paths() -> Option<acacia_project::scaffold::EnginePaths> {
    use acacia_project::scaffold::EnginePaths;

    let mut candidates: Vec<PathBuf> = Vec::new();

    if let Ok(dir) = std::env::var("ACACIA_ENGINE_DIR") {
        candidates.push(PathBuf::from(dir));
    }

    let workspace_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .map(|p| p.to_path_buf());
    if let Some(ws) = workspace_path {
        candidates.push(ws.join("dotnet/Acacia/Engine/bin/Debug/net10.0"));
        candidates.push(ws.join("dotnet/Acacia/SourceGenerator/bin/Debug/netstandard2.0"));
    }

    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe
            .parent()
            .and_then(|p| p.parent())
            .map(|p| p.join("lib/dotnet"))
        {
            candidates.push(dir);
        }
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
        eprintln!("warning: Acacia.SourceGenerator.dll not found; source generator will not be available.");
    }

    Some(EnginePaths {
        engine_dll,
        source_generator_dll,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_project_structure() {
        let dir = tempfile::tempdir().unwrap();
        let project_name = dir.path().join("test-project");

        cmd_new(project_name.to_str().unwrap(), false, "default", true).unwrap();

        assert!(project_name.join("acacia.toml").exists());
        assert!(project_name.join("assets/worlds/main.acacia").exists());
    }

    #[test]
    fn manifest_is_parseable() {
        let dir = tempfile::tempdir().unwrap();
        let project_name = dir.path().join("parse-test");

        cmd_new(project_name.to_str().unwrap(), false, "default", true).unwrap();

        let manifest = crate::manifest::ProjectManifest::load(&project_name).unwrap();
        assert_eq!(
            manifest.build.startup_world.as_deref(),
            Some("assets/worlds/main.acacia")
        );
    }

    #[test]
    fn existing_dir_without_force_fails() {
        let dir = tempfile::tempdir().unwrap();
        let project_name = dir.path().join("existing");
        std::fs::create_dir_all(&project_name).unwrap();

        let result = cmd_new(project_name.to_str().unwrap(), false, "default", true);
        assert!(result.is_err());
    }

    #[test]
    fn force_flag_allows_overwrite() {
        let dir = tempfile::tempdir().unwrap();
        let project_name = dir.path().join("force-test");
        std::fs::create_dir_all(&project_name).unwrap();

        let result = cmd_new(project_name.to_str().unwrap(), true, "default", true);
        assert!(result.is_ok());
        assert!(project_name.join("acacia.toml").exists());
    }

    #[test]
    fn template_2d_scaffolds_the_2d_flavored_package_set() {
        let dir = tempfile::tempdir().unwrap();
        let project_name = dir.path().join("two-d-project");

        cmd_new(project_name.to_str().unwrap(), false, "2d", true).unwrap();

        let manifest = crate::manifest::ProjectManifest::load(&project_name).unwrap();
        assert!(manifest
            .engine
            .packages
            .enabled
            .iter()
            .any(|id| id == "acacia-render2d"));
        assert!(!manifest
            .engine
            .packages
            .enabled
            .iter()
            .any(|id| id == "acacia-render3d"));
    }

    #[test]
    fn templates_seed_the_host_platform_target_and_no_other() {
        let host_platform = if cfg!(target_os = "windows") {
            "acacia-platform-windows"
        } else if cfg!(target_os = "macos") {
            "acacia-platform-macos"
        } else {
            "acacia-platform-linux"
        };

        for template in ["2d", "3d"] {
            let dir = tempfile::tempdir().unwrap();
            let project_name = dir.path().join(format!("host-platform-{template}"));

            cmd_new(project_name.to_str().unwrap(), false, template, true).unwrap();

            let manifest = crate::manifest::ProjectManifest::load(&project_name).unwrap();
            let enabled = &manifest.engine.packages.enabled;
            assert!(
                enabled.iter().any(|id| id == host_platform),
                "template '{template}' should seed {host_platform}"
            );
            assert!(
                !enabled.iter().any(|id| {
                    id.starts_with("acacia-platform-")
                        && id != host_platform
                        && id != "acacia-platform-build"
                }),
                "template '{template}' seeded a non-host platform target: {enabled:?}"
            );
        }
    }

    #[test]
    fn unknown_template_is_rejected_with_a_helpful_message() {
        let dir = tempfile::tempdir().unwrap();
        let project_name = dir.path().join("bogus-template-project");

        let result = cmd_new(
            project_name.to_str().unwrap(),
            false,
            "does-not-exist",
            true,
        );

        let err = result.unwrap_err().to_string();
        assert!(err.contains("does-not-exist"));
        assert!(!project_name.exists());
    }

    #[test]
    fn template_flag_is_case_insensitive() {
        let dir = tempfile::tempdir().unwrap();
        let project_name = dir.path().join("upper-case-template");

        cmd_new(project_name.to_str().unwrap(), false, "2D", true).unwrap();

        let manifest = crate::manifest::ProjectManifest::load(&project_name).unwrap();
        assert!(manifest
            .engine
            .packages
            .enabled
            .iter()
            .any(|id| id == "acacia-render2d"));
    }

    #[test]
    fn env_var_resolution() {
        let dir = tempfile::tempdir().unwrap();
        let lib_dir = dir.path().join("engine-libs");
        std::fs::create_dir_all(&lib_dir).unwrap();
        std::fs::write(lib_dir.join("Acacia.Engine.dll"), b"fake").unwrap();
        std::fs::write(lib_dir.join("Acacia.SourceGenerator.dll"), b"fake-gen").unwrap();

        // Safety: This test does not run in parallel with other tests that read
        // ACACIA_ENGINE_DIR.
        unsafe {
            std::env::set_var("ACACIA_ENGINE_DIR", lib_dir.to_str().unwrap());
        }
        let result = resolve_engine_paths();
        unsafe {
            std::env::remove_var("ACACIA_ENGINE_DIR");
        }

        assert!(result.is_some());
        let paths = result.unwrap();
        assert!(paths.engine_dll.exists());
        assert!(paths.source_generator_dll.is_some());
    }
}
