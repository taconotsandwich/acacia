use std::path::Path;

use acacia_scripting_build::DotnetSdk;

use super::CliError;
use super::dotnet_output::{DotnetOutput, game_engine_settings, script_engine_settings};
use super::managed::ManagedSdkBuildProps;
use super::managed_metadata::reset_metadata_assembly_list;

pub(super) fn build_coreclr_project(
    ctx: &super::BuildContext,
    dotnet: &DotnetSdk,
    csproj: &Path,
    output_dir: &Path,
    configuration: &str,
    sdk_props: &ManagedSdkBuildProps<'_>,
) -> Result<(), CliError> {
    let working_directory = managed_project_directory(csproj)?;
    let settings = script_engine_settings(sdk_props.package_defines, ctx.test_host);
    let dotnet_output = DotnetOutput::acquire(ctx, &settings)?;
    std::fs::create_dir_all(output_dir)?;
    reset_metadata_assembly_list(sdk_props.metadata_assembly_list)?;
    let sdk_args = sdk_props.msbuild_arguments()?;

    let mut command = dotnet.command_in(working_directory);
    command
        .arg("build")
        .arg(csproj)
        .arg("-c")
        .arg(configuration)
        .arg("-o")
        .arg(output_dir)
        .args(&sdk_args)
        .args(dotnet_output.arguments());
    let output = ctx.run_command(&mut command, "managed CoreCLR build")?;
    drop(dotnet_output);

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
    dotnet.write_hostfxr_marker(&runtime_config).map_err(|error| {
        CliError::Other(format!(
            "record pinned hostfxr for {}: {error}",
            runtime_config.display()
        ))
    })?;

    Ok(())
}

/// Publish the game's C# scripts as a self-contained CoreCLR (JIT) payload for a
/// desktop release build through `Acacia.Sdk`.
///
/// Sets `AcaciaSelfContainedPublish=true` so `Acacia.Sdk` applies the overridable
/// shipping defaults (`InvariantGlobalization=true`, release runtime-config
/// switches, and `AcaciaPublishReadyToRun=true`).
pub(super) fn publish_coreclr_self_contained(
    ctx: &super::BuildContext,
    dotnet: &DotnetSdk,
    csproj: &Path,
    output_dir: &Path,
    rid: &str,
    sdk_props: &ManagedSdkBuildProps<'_>,
) -> Result<(), CliError> {
    let working_directory = managed_project_directory(csproj)?;
    let dotnet_output = DotnetOutput::acquire(ctx, &game_engine_settings(sdk_props.package_defines))?;
    if output_dir.exists() {
        std::fs::remove_dir_all(output_dir)?;
    }
    std::fs::create_dir_all(output_dir)?;
    reset_metadata_assembly_list(sdk_props.metadata_assembly_list)?;
    let sdk_args = sdk_props.msbuild_arguments()?;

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
        .arg("-p:AcaciaSelfContainedPublish=true")
        .arg("-o")
        .arg(output_dir)
        .args(&sdk_args)
        .args(dotnet_output.arguments());
    let output = ctx.run_command(&mut command, "managed CoreCLR build")?;
    drop(dotnet_output);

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
        .ok_or_else(|| CliError::Other(format!("managed project has no owning directory: {}", csproj.display())))
}
