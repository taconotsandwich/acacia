//! Shared shapes for the `dotnet` child processes the build driver spawns.
//!
//! Argument lists stay at the call sites, because they diverge everywhere:
//! output directories, MSBuild properties, RIDs and publish-vs-build all differ
//! per target. What is genuinely shared is the diagnosis: every site reports a
//! non-zero exit with the same exit-code-plus-captured-streams block, and the
//! plain `dotnet build <csproj> -c <configuration>` invocation appears verbatim
//! at three sites.

use std::path::Path;

use super::BuildError;
use super::dotnet_output::DotnetOutput;
use acacia_scripting_build::WHOLE_ENGINE;

/// Report a `dotnet` invocation that started but exited non-zero.
///
/// `label` names the thing that failed to build, e.g. `"Acacia.Engine"`.
pub(super) fn build_failure(label: &str, output: &std::process::Output) -> BuildError {
    crate::error::ManagedBuildError::DotnetCommandNonZeroExit {
        label: label.to_owned(),
        status: output.status,
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    }
    .into()
}

/// Run `dotnet build <csproj> -c <configuration> --nologo -v quiet` and map
/// both failure modes onto [`BuildError`].
///
/// `invoke_label` names the project when the process cannot be spawned at all
/// and `failure_label` when it runs and fails; the existing call sites word the
/// two differently, so they stay separate parameters rather than one label.
pub(super) fn build_project(
    ctx: &super::BuildContext,
    csproj: &Path,
    configuration: &str,
    invoke_label: &str,
    failure_label: &str,
) -> Result<(), BuildError> {
    let dotnet = super::dotnet_sdk(ctx)?;
    let dotnet_output = DotnetOutput::acquire(ctx, &WHOLE_ENGINE)?;
    let output = ctx.run_command(
        dotnet
            .command_in(&super::workspace_root())
            .arg("build")
            .arg(csproj)
            .arg("-c")
            .arg(configuration)
            .arg("--nologo")
            .arg("-v")
            .arg("quiet")
            .args(dotnet_output.arguments()),
        &format!("dotnet build for {invoke_label}"),
    )?;
    drop(dotnet_output);

    if !output.status.success() {
        return Err(build_failure(failure_label, &output));
    }

    Ok(())
}
