use std::{path::Path, process::Command};

use acacia_engine_packages::BundleArtifact;
use acacia_scripting_build::{EngineBuildSettings, WHOLE_ENGINE, lock_engine_output_root};

use super::{
    BundleError,
    file_ops::{copy_dir_contents, copy_file_to_dir, remove_dir_if_exists},
    process::run_prepared_status,
};

/// Starts `dotnet` in a working directory. A bundle build starts the pinned
/// SDK's; tests start a stand-in.
pub(super) type DotnetLauncher<'a> = &'a dyn Fn(&Path) -> Result<Command, BundleError>;

/// The pinned .NET SDK's `dotnet`, installed on first use.
pub(super) fn pinned_dotnet(root: &Path) -> Result<Command, BundleError> {
    let dotnet = acacia_scripting_build::ensure_pinned_dotnet_sdk(&Default::default())?;
    Ok(dotnet.command_in(root))
}

/// Run `dotnet` on a project that builds `settings`, whose outputs go under
/// the settings' root inside `engine_output_root`, holding the root's lock so
/// a build that shares the root waits for this one.
fn run_dotnet_status(
    launch: DotnetLauncher<'_>,
    root: &Path,
    engine_output_root: &Path,
    settings: &EngineBuildSettings<'_>,
    args: &[String],
) -> Result<(), BundleError> {
    let dotnet = launch(root)?;
    let output_root = settings.output_root(engine_output_root);
    let _lock = lock_engine_output_root(&output_root, None, &|| false)?;
    let mut args = args.to_vec();
    args.extend(settings.msbuild_arguments(&output_root));
    run_prepared_status("dotnet", dotnet, &args)
}

/// The managed build a bundle takes: its configuration, and the package
/// selection's defines, empty for the whole engine.
#[derive(Clone, Copy)]
pub(super) struct ManagedBuild<'a> {
    pub(super) config: &'a str,
    pub(super) defines: &'a str,
}

impl ManagedBuild<'_> {
    /// The engine, and the editor when `editor`, this build compiles. Their
    /// root is the one `acacia-scripting-build` names for these settings, apart
    /// from the whole engine's plain editor build, which tests read without
    /// building.
    pub(super) fn engine_settings(&self, editor: bool) -> EngineBuildSettings<'_> {
        EngineBuildSettings {
            package_defines: self.defines,
            editor,
            browser: false,
            native_aot: false,
        }
    }
}

fn copy_managed_editor_bundle(editor_dir: &Path, bundle_dir: &Path) -> Result<(), BundleError> {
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
    launch: DotnetLauncher<'_>,
    root: &Path,
    managed: ManagedBuild<'_>,
    artifacts: &[BundleArtifact],
) -> Result<(), BundleError> {
    // The tools build as the whole engine's plain build; the engine and the
    // editor as the selection's, so their clean finds the outputs the build
    // wrote.
    let editor = artifacts.contains(&BundleArtifact::ManagedEditor);
    let engine_output_root = acacia_paths::engine_output_root(root)?;
    let mut projects = vec![
        ("dotnet/Acacia/SourceGenerator/Acacia.SourceGenerator.csproj", false),
        ("dotnet/Acacia/Engine/Acacia.Engine.csproj", true),
        ("dotnet/Acacia/Testing/Acacia.Testing.csproj", true),
        ("dotnet/Acacia/Weaver/Acacia.Weaver.csproj", false),
        ("dotnet/Acacia/Sdk/Acacia.Sdk.csproj", false),
    ];
    if editor {
        projects.push(("dotnet/Acacia/Editor/Acacia.Editor.csproj", true));
    }
    for (project, selected) in projects {
        let args = vec![
            "clean".to_string(),
            root.join(project).display().to_string(),
            "-c".to_string(),
            managed.config.to_string(),
            "--nologo".to_string(),
            "-v".to_string(),
            "quiet".to_string(),
        ];
        let settings = if selected {
            managed.engine_settings(editor)
        } else {
            WHOLE_ENGINE
        };
        run_dotnet_status(launch, root, &engine_output_root, &settings, &args)?;
    }
    Ok(())
}

pub(super) fn build_dotnet(
    launch: DotnetLauncher<'_>,
    root: &Path,
    managed: ManagedBuild<'_>,
    artifacts: &[BundleArtifact],
) -> Result<(), BundleError> {
    let build_engine =
        artifacts.contains(&BundleArtifact::ManagedEngine) || artifacts.contains(&BundleArtifact::ManagedEditor);
    let build_editor = artifacts.contains(&BundleArtifact::ManagedEditor);
    if !build_engine {
        return Ok(());
    }

    let engine_output_root = acacia_paths::engine_output_root(root)?;
    let selected = managed.engine_settings(build_editor);
    run_dotnet_status(
        launch,
        root,
        &engine_output_root,
        &WHOLE_ENGINE,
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
        let args = vec![
            "build".to_string(),
            root.join(project).display().to_string(),
            "-c".to_string(),
            managed.config.to_string(),
            "--nologo".to_string(),
            "-v".to_string(),
            "quiet".to_string(),
        ];
        run_dotnet_status(launch, root, &engine_output_root, &selected, &args)?;
    }
    let engine_dll = selected
        .output_root(&engine_output_root)
        .join("bin/Acacia.Engine")
        .join(managed.config)
        .join("net10.0/Acacia.Engine.dll");
    run_dotnet_status(
        launch,
        root,
        &engine_output_root,
        &selected,
        &[
            "build".to_string(),
            root.join("dotnet/Acacia/Testing/Acacia.Testing.csproj")
                .display()
                .to_string(),
            "-c".to_string(),
            managed.config.to_string(),
            "--nologo".to_string(),
            "-v".to_string(),
            "quiet".to_string(),
            acacia_scripting_build::msbuild_property_arg("AcaciaTestingEngineDll", &engine_dll.to_string_lossy()),
        ],
    )?;
    run_dotnet_status(
        launch,
        root,
        &engine_output_root,
        &WHOLE_ENGINE,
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
    )?;
    let nuget_out = WHOLE_ENGINE.output_root(&engine_output_root).join("nuget");
    std::fs::create_dir_all(&nuget_out).map_err(|source| BundleError::IO {
        action: "create",
        path: nuget_out.clone(),
        source,
    })?;
    run_dotnet_status(
        launch,
        root,
        &engine_output_root,
        &WHOLE_ENGINE,
        &[
            "pack".to_string(),
            root.join("dotnet/Acacia/Sdk/Acacia.Sdk.csproj").display().to_string(),
            "-c".to_string(),
            managed.config.to_string(),
            "--nologo".to_string(),
            "-v".to_string(),
            "quiet".to_string(),
            "-o".to_string(),
            nuget_out.display().to_string(),
            format!("-p:Version={}", acacia_engine_identity::ENGINE_VERSION),
        ],
    )
}

/// Copies the managed assemblies and tools `artifacts` take into the managed
/// directory `bundle_dir`, with `test_runtime`, the engine library built for
/// tests, beside `Acacia.Testing`.
pub(super) fn copy_dotnet_bundle(
    root: &Path,
    bundle_dir: &Path,
    managed: ManagedBuild<'_>,
    artifacts: &[BundleArtifact],
    test_runtime: &Path,
) -> Result<(), BundleError> {
    let copy_engine =
        artifacts.contains(&BundleArtifact::ManagedEngine) || artifacts.contains(&BundleArtifact::ManagedEditor);
    let copy_editor = artifacts.contains(&BundleArtifact::ManagedEditor);
    if !copy_engine {
        return Ok(());
    }

    let engine_output_root = acacia_paths::engine_output_root(root)?;
    remove_dir_if_exists(bundle_dir)?;
    std::fs::create_dir_all(bundle_dir).map_err(|source| BundleError::IO {
        action: "create",
        path: bundle_dir.to_path_buf(),
        source,
    })?;
    let selected = managed.engine_settings(copy_editor).output_root(&engine_output_root);
    let tools = WHOLE_ENGINE.output_root(&engine_output_root);
    let engine_dir = selected.join("bin/Acacia.Engine").join(managed.config).join("net10.0");
    let testing_dir = selected.join("bin/Acacia.Testing").join(managed.config).join("net10.0");
    let editor_dir = selected.join("bin/Acacia.Editor").join(managed.config).join("net10.0");
    let source_generator_dir = tools
        .join("bin/Acacia.SourceGenerator")
        .join(managed.config)
        .join("netstandard2.0");
    let weaver_dir = tools.join("bin/Acacia.Weaver").join(managed.config).join("net10.0");
    let sdk_nupkg = tools.join("nuget").join(acacia_scripting_build::acacia_sdk_nupkg_name(
        acacia_engine_identity::ENGINE_VERSION,
    ));
    let files = vec![
        engine_dir.join("Acacia.Engine.dll"),
        testing_dir.join("Acacia.Testing.dll"),
        source_generator_dir.join("Acacia.SourceGenerator.dll"),
        test_runtime.to_path_buf(),
    ];
    for file in files {
        copy_file_to_dir(&file, bundle_dir)?;
    }
    if copy_editor {
        copy_managed_editor_bundle(&editor_dir, bundle_dir)?;
    }
    copy_file_to_dir(&sdk_nupkg, &bundle_dir.join("nuget"))?;
    copy_dir_contents(&weaver_dir, bundle_dir)
}

#[cfg(test)]
#[path = "../tests/dev_bundle/dotnet/mod.rs"]
mod tests;
