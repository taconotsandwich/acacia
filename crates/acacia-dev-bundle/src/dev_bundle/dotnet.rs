use std::path::{Path, PathBuf};

use acacia_engine_packages::BundleArtifact;

use super::{
    file_ops::{copy_dir_contents, copy_file_to_dir, remove_dir_if_exists},
    process::run_prepared_status,
};

fn run_dotnet_status(root: &Path, args: &[String]) -> Result<(), String> {
    let dotnet = acacia_scripting_build::ensure_pinned_dotnet_sdk(&Default::default())
        .map_err(|error| format!("prepare pinned .NET SDK: {error}"))?;
    run_prepared_status("dotnet", dotnet.command_in(root), args)
}

fn msbuild_property_value(value: &str) -> String {
    value.replace(';', "%3B")
}

/// The managed build a bundle takes: its configuration, and the package
/// selection's defines, empty for the whole engine.
#[derive(Clone, Copy)]
pub(super) struct ManagedBuild<'a> {
    pub(super) config: &'a str,
    pub(super) defines: &'a str,
}

impl ManagedBuild<'_> {
    /// Where the repository's `Directory.Build.props` puts the engine and
    /// the editor this build compiles: a package selection's build writes
    /// apart from the whole engine's, which tests read without building.
    fn output_root(&self, root: &Path) -> PathBuf {
        if self.defines.is_empty() {
            root.join("target/dotnet")
        } else {
            root.join("target/dotnet/filtered")
        }
    }

    /// The selection's defines, as one MSBuild property argument.
    fn defines_arg(&self) -> Option<String> {
        (!self.defines.is_empty())
            .then(|| format!("-p:AcaciaEnginePackageDefines={}", msbuild_property_value(self.defines)))
    }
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

pub(super) fn clean_dotnet(root: &Path, managed: ManagedBuild<'_>, artifacts: &[BundleArtifact]) -> Result<(), String> {
    // The tools build without the selection's defines; the engine and the
    // editor with them, so their clean finds the outputs the build wrote.
    let mut projects = vec![
        ("dotnet/Acacia/SourceGenerator/Acacia.SourceGenerator.csproj", false),
        ("dotnet/Acacia/Engine/Acacia.Engine.csproj", true),
        ("dotnet/Acacia/Weaver/Acacia.Weaver.csproj", false),
    ];
    if artifacts.contains(&BundleArtifact::ManagedEditor) {
        projects.push(("dotnet/Acacia/Editor/Acacia.Editor.csproj", true));
    }
    for (project, selected) in projects {
        let mut args = vec![
            "clean".to_string(),
            root.join(project).display().to_string(),
            "-c".to_string(),
            managed.config.to_string(),
            "--nologo".to_string(),
            "-v".to_string(),
            "quiet".to_string(),
        ];
        args.extend(managed.defines_arg().filter(|_| selected));
        run_dotnet_status(root, &args)?;
    }
    Ok(())
}

pub(super) fn build_dotnet(root: &Path, managed: ManagedBuild<'_>, artifacts: &[BundleArtifact]) -> Result<(), String> {
    let build_engine =
        artifacts.contains(&BundleArtifact::ManagedEngine) || artifacts.contains(&BundleArtifact::ManagedEditor);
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
            managed.config.to_string(),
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
            managed.config.to_string(),
            "--nologo".to_string(),
            "-v".to_string(),
            "quiet".to_string(),
        ];
        if build_editor {
            args.push("-p:AcaciaEditor=true".to_string());
        }
        args.extend(managed.defines_arg());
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
            managed.config.to_string(),
            "--nologo".to_string(),
            "-v".to_string(),
            "quiet".to_string(),
        ],
    )
}

pub(super) fn copy_dotnet_bundle(
    root: &Path,
    bundle_dir: &Path,
    managed: ManagedBuild<'_>,
    artifacts: &[BundleArtifact],
) -> Result<(), String> {
    let copy_engine =
        artifacts.contains(&BundleArtifact::ManagedEngine) || artifacts.contains(&BundleArtifact::ManagedEditor);
    let copy_editor = artifacts.contains(&BundleArtifact::ManagedEditor);
    if !copy_engine {
        return Ok(());
    }

    remove_dir_if_exists(bundle_dir)?;
    std::fs::create_dir_all(bundle_dir).map_err(|err| format!("create {}: {err}", bundle_dir.display()))?;
    let selected = managed.output_root(root);
    let engine_dir = selected.join("bin/Acacia.Engine").join(managed.config).join("net10.0");
    let editor_dir = selected.join("bin/Acacia.Editor").join(managed.config).join("net10.0");
    let source_generator_dir = root
        .join("target/dotnet/bin/Acacia.SourceGenerator")
        .join(managed.config)
        .join("netstandard2.0");
    let weaver_dir = root
        .join("target/dotnet/bin/Acacia.Weaver")
        .join(managed.config)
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
#[path = "../tests/dev_bundle/dotnet/mod.rs"]
mod tests;
