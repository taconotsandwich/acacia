use std::path::Path;

use super::managed_metadata::reset_metadata_assembly_list;
use super::managed_msbuild::msbuild_property_arg;
use super::managed_source_generator::{inject_source_generator_targets, msbuild_absolute_path};
use super::CliError;

pub(super) fn build_coreclr_project(
    csproj: &Path,
    output_dir: &Path,
    configuration: &str,
    metadata_assembly_list: &Path,
    directory_build_props: Option<&Path>,
    package_defines: &str,
) -> Result<(), CliError> {
    let working_directory = managed_project_directory(csproj)?;
    std::fs::create_dir_all(output_dir)?;
    reset_metadata_assembly_list(metadata_assembly_list)?;
    let metadata_assembly_list = msbuild_absolute_path(metadata_assembly_list)?;
    let directory_build_props = directory_build_props
        .map(msbuild_absolute_path)
        .transpose()?;

    // The script csproj only needs to reference Acacia.Engine -- we silently
    // attach the source generator here so the user's project doesn't have
    // to know about engine-internal analyzers. The shipped metadata extractor
    // consumes the generated manifests embedded in the final woven assemblies.
    let injected_targets = inject_source_generator_targets(csproj)?;

    let dotnet = super::dotnet_sdk()?;
    let mut command = dotnet.command_in(working_directory);
    command
        .arg("build")
        .arg(csproj)
        .arg("-c")
        .arg(configuration)
        .arg("-o")
        .arg(output_dir)
        .arg("-p:GenerateRuntimeConfigurationFiles=true")
        .arg(msbuild_property_arg(
            "AcaciaMetadataAssemblyList",
            &metadata_assembly_list.to_string_lossy(),
        ));
    if let Some(props) = directory_build_props.as_deref() {
        command.arg(msbuild_property_arg(
            "DirectoryBuildPropsPath",
            &props.to_string_lossy(),
        ));
    }
    if !package_defines.is_empty() {
        command.arg(msbuild_property_arg(
            "AcaciaEnginePackageDefines",
            package_defines,
        ));
    }
    let build_status = command.output();

    // Always tear down the injected targets file before propagating errors.
    let _ = injected_targets.cleanup();

    let output =
        build_status.map_err(|e| CliError::Other(format!("failed to run dotnet build: {e}")))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        return Err(CliError::Other(format!(
            "dotnet build failed: stdout: {}\nstderr: {}",
            stdout.trim(),
            stderr.trim()
        )));
    }

    let runtime_config = output_dir.join(format!(
        "{}.runtimeconfig.json",
        acacia_project::scaffold::csproj_assembly_name(csproj)
    ));
    dotnet
        .write_hostfxr_marker(&runtime_config)
        .map_err(|error| {
            CliError::Other(format!(
                "record pinned hostfxr for {}: {error}",
                runtime_config.display()
            ))
        })?;

    Ok(())
}

/// Publish the game's C# scripts as a self-contained CoreCLR (JIT) payload for a
/// desktop release build.
///
/// Unlike the framework-dependent dev build, this bundles the entire .NET
/// runtime - CoreCLR, `libhostfxr`, and the framework assemblies - next to the
/// game assembly, so a shipped game needs nothing installed on the player's
/// machine, and precompiles the framework with ReadyToRun (crossgen2) to cut
/// JIT startup cost. The runtime resolves this bundled `libhostfxr` because it
/// sits in the same directory as the game's `*.runtimeconfig.json`.
///
/// `GenerateRuntimeConfigurationFiles=true` is required: a class-library project
/// emits no `*.runtimeconfig.json` by default, but on a `--self-contained`
/// publish the generated config carries `includedFrameworks`, which tells the
/// bundled hostfxr to resolve CoreCLR from this directory rather than a shared
/// framework. The runtime loader keys managed hosting on that config's presence.
///
/// Like a CoreCLR build, the published `GameAssembly.dll` is still IL (ReadyToRun
/// adds precompiled native code alongside it, it does not strip the IL), so its
/// exact Release graph can be harvested without a second build.
///
/// This is the DEFAULT desktop shipping path (NativeAOT is opt-in), so it carries
/// the size-focused publish knobs. They live in the injected
/// `Directory.Build.targets` (see `inject_source_generator_targets`), gated on the
/// `AcaciaSelfContainedPublish` global property this function sets, so each stays
/// overridable from the game's script csproj: `InvariantGlobalization=true` drops
/// the app-local ICU payload; `DebuggerSupport`/`UseSystemResourceKeys` and the
/// standard shipping feature switches harden the emitted `runtimeconfig.json`; and
/// `AcaciaPublishReadyToRun` (default true) lets a game opt out of ReadyToRun for a
/// smaller-but-slower-startup payload.
pub(super) fn publish_coreclr_self_contained(
    csproj: &Path,
    output_dir: &Path,
    rid: &str,
    metadata_assembly_list: &Path,
    directory_build_props: Option<&Path>,
    package_defines: &str,
) -> Result<(), CliError> {
    let working_directory = managed_project_directory(csproj)?;
    if output_dir.exists() {
        std::fs::remove_dir_all(output_dir)?;
    }
    std::fs::create_dir_all(output_dir)?;
    reset_metadata_assembly_list(metadata_assembly_list)?;
    let metadata_assembly_list = msbuild_absolute_path(metadata_assembly_list)?;
    let directory_build_props = directory_build_props
        .map(msbuild_absolute_path)
        .transpose()?;

    // Attach the Acacia source generator (GeneratedRuntimeBootstrap + the ECS
    // field manifest the metadata extractor needs), exactly as the dev CoreCLR build
    // does. Without it the user assembly has no managed hosting surface.
    let injected_targets = inject_source_generator_targets(csproj)?;

    let dotnet = super::dotnet_sdk()?;
    let mut command = dotnet.command_in(working_directory);
    command
        .arg("publish")
        .arg(csproj)
        .arg("-c")
        .arg("Release")
        .arg("-r")
        .arg(rid)
        .arg("--self-contained")
        .arg("true")
        // Activate the size-focused knob block in the injected
        // Directory.Build.targets (InvariantGlobalization, the release
        // feature switches, and the ReadyToRun opt-out). ReadyToRun is no longer
        // forced with a `-p:PublishReadyToRun=true` global: the targets file drives
        // it from AcaciaPublishReadyToRun (default true, so R2R stays on) precisely
        // so a game can opt out with `<AcaciaPublishReadyToRun>false</...>` -- a
        // command-line global would override any csproj value and make the opt-out
        // impossible.
        .arg("-p:AcaciaSelfContainedPublish=true")
        .arg("-p:GenerateRuntimeConfigurationFiles=true")
        .arg("-o")
        .arg(output_dir)
        .arg(msbuild_property_arg(
            "AcaciaMetadataAssemblyList",
            &metadata_assembly_list.to_string_lossy(),
        ));
    if let Some(props) = directory_build_props.as_deref() {
        command.arg(msbuild_property_arg(
            "DirectoryBuildPropsPath",
            &props.to_string_lossy(),
        ));
    }
    if !package_defines.is_empty() {
        command.arg(msbuild_property_arg(
            "AcaciaEnginePackageDefines",
            package_defines,
        ));
    }
    let publish_status = command.output();

    // Always tear down the injected targets file before propagating errors so a
    // cleanup failure can't mask the actual publish error.
    let _ = injected_targets.cleanup();

    let output = publish_status
        .map_err(|e| CliError::Other(format!("failed to run dotnet publish: {e}")))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        return Err(CliError::Other(format!(
            "dotnet publish (self-contained CoreCLR) failed: stdout: {}\nstderr: {}",
            stdout.trim(),
            stderr.trim()
        )));
    }

    Ok(())
}

fn managed_project_directory(csproj: &Path) -> Result<&Path, CliError> {
    csproj
        .parent()
        .filter(|directory| !directory.as_os_str().is_empty())
        .ok_or_else(|| {
            CliError::Other(format!(
                "managed project has no owning directory: {}",
                csproj.display()
            ))
        })
}
