use std::path::Path;

use acacia_engine_packages::BundleArtifact;

use super::{
    file_ops::{copy_dir_contents, copy_file_to_dir, remove_dir_if_exists},
    process::run_prepared_status,
};

fn run_dotnet_status(root: &Path, args: &[String]) -> Result<(), String> {
    let dotnet = acacia_scripting_build::ensure_pinned_dotnet_sdk()
        .map_err(|error| format!("prepare pinned .NET SDK: {error}"))?;
    run_prepared_status("dotnet", dotnet.command_in(root), args)
}

fn msbuild_property_value(value: &str) -> String {
    value.replace(';', "%3B")
}

fn copy_managed_editor_bundle(editor_dir: &Path, bundle_dir: &Path) -> Result<(), String> {
    for name in [
        "Acacia.Editor.dll",
        "Acacia.Editor.deps.json",
        "Acacia.Editor.runtimeconfig.json",
    ] {
        copy_file_to_dir(&editor_dir.join(name), bundle_dir)?;
    }
    Ok(())
}

pub(super) fn clean_dotnet(
    root: &Path,
    dotnet_config: &str,
    artifacts: &[BundleArtifact],
) -> Result<(), String> {
    let mut projects = vec![
        "dotnet/Acacia/SourceGenerator/Acacia.SourceGenerator.csproj",
        "dotnet/Acacia/Engine/Acacia.Engine.csproj",
        "dotnet/Acacia/Weaver/Acacia.Weaver.csproj",
    ];
    if artifacts.contains(&BundleArtifact::ManagedEditor) {
        projects.push("dotnet/Acacia/Editor/Acacia.Editor.csproj");
    }
    for project in projects {
        run_dotnet_status(
            root,
            &[
                "clean".to_string(),
                root.join(project).display().to_string(),
                "-c".to_string(),
                dotnet_config.to_string(),
                "--nologo".to_string(),
                "-v".to_string(),
                "quiet".to_string(),
            ],
        )?;
    }
    Ok(())
}

pub(super) fn build_dotnet(
    root: &Path,
    dotnet_config: &str,
    managed_defines: &str,
    artifacts: &[BundleArtifact],
) -> Result<(), String> {
    let build_engine = artifacts.contains(&BundleArtifact::ManagedEngine)
        || artifacts.contains(&BundleArtifact::ManagedEditor);
    let build_editor = artifacts.contains(&BundleArtifact::ManagedEditor);
    if !build_engine {
        return Ok(());
    }

    run_dotnet_status(
        root,
        &[
            "build".to_string(),
            root.join("dotnet/Acacia/SourceGenerator/Acacia.SourceGenerator.csproj")
                .display()
                .to_string(),
            "-c".to_string(),
            dotnet_config.to_string(),
            "--nologo".to_string(),
            "-v".to_string(),
            "quiet".to_string(),
        ],
    )?;
    for project in ["dotnet/Acacia/Engine/Acacia.Engine.csproj"]
        .into_iter()
        .chain(build_editor.then_some("dotnet/Acacia/Editor/Acacia.Editor.csproj"))
    {
        let mut args = vec![
            "build".to_string(),
            root.join(project).display().to_string(),
            "-c".to_string(),
            dotnet_config.to_string(),
            "--nologo".to_string(),
            "-v".to_string(),
            "quiet".to_string(),
        ];
        if build_editor {
            args.push("-p:AcaciaEditor=true".to_string());
        }
        if !managed_defines.is_empty() {
            args.push(format!(
                "-p:AcaciaEnginePackageDefines={}",
                msbuild_property_value(managed_defines)
            ));
        }
        run_dotnet_status(root, &args)?;
    }
    run_dotnet_status(
        root,
        &[
            "build".to_string(),
            root.join("dotnet/Acacia/Weaver/Acacia.Weaver.csproj")
                .display()
                .to_string(),
            "-c".to_string(),
            dotnet_config.to_string(),
            "--nologo".to_string(),
            "-v".to_string(),
            "quiet".to_string(),
        ],
    )
}

pub(super) fn copy_dotnet_bundle(
    root: &Path,
    bundle_dir: &Path,
    dotnet_config: &str,
    artifacts: &[BundleArtifact],
) -> Result<(), String> {
    let copy_engine = artifacts.contains(&BundleArtifact::ManagedEngine)
        || artifacts.contains(&BundleArtifact::ManagedEditor);
    let copy_editor = artifacts.contains(&BundleArtifact::ManagedEditor);
    if !copy_engine {
        return Ok(());
    }

    remove_dir_if_exists(bundle_dir)?;
    std::fs::create_dir_all(bundle_dir)
        .map_err(|err| format!("create {}: {err}", bundle_dir.display()))?;
    let engine_dir = root
        .join("dotnet/Acacia/Engine/bin")
        .join(dotnet_config)
        .join("net10.0");
    let editor_dir = root
        .join("dotnet/Acacia/Editor/bin")
        .join(dotnet_config)
        .join("net10.0");
    let source_generator_dir = root
        .join("dotnet/Acacia/SourceGenerator/bin")
        .join(dotnet_config)
        .join("netstandard2.0");
    let weaver_dir = root
        .join("dotnet/Acacia/Weaver/bin")
        .join(dotnet_config)
        .join("net10.0");
    let files = vec![
        engine_dir.join("Acacia.Engine.dll"),
        source_generator_dir.join("Acacia.SourceGenerator.dll"),
    ];
    for file in files {
        copy_file_to_dir(&file, bundle_dir)?;
    }
    if copy_editor {
        copy_managed_editor_bundle(&editor_dir, bundle_dir)?;
    }
    copy_dir_contents(&weaver_dir, bundle_dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn managed_editor_bundle_does_not_copy_the_build_machine_hostfxr_marker() {
        let temp = tempfile::tempdir().unwrap();
        let editor_dir = temp.path().join("managed-editor");
        let bundle_dir = temp.path().join("bundle");
        std::fs::create_dir_all(&editor_dir).unwrap();
        for name in [
            "Acacia.Editor.dll",
            "Acacia.Editor.deps.json",
            "Acacia.Editor.runtimeconfig.json",
        ] {
            std::fs::write(editor_dir.join(name), name).unwrap();
        }
        std::fs::write(
            editor_dir.join(acacia_scripting_core::DOTNET_HOSTFXR_MARKER_FILE),
            "/build-machine/private/libhostfxr\n",
        )
        .unwrap();

        copy_managed_editor_bundle(&editor_dir, &bundle_dir).unwrap();

        assert!(bundle_dir
            .join("Acacia.Editor.runtimeconfig.json")
            .is_file());
        assert!(!bundle_dir
            .join(acacia_scripting_core::DOTNET_HOSTFXR_MARKER_FILE)
            .exists());
    }
}
