use std::path::Path;

use super::fixture::ManagedSdkFixture;
use crate::scenario::{
    reviewed_cli::{run_cli, CliOutput},
    ScenarioScope,
};

#[derive(Debug)]
pub(super) enum ManagedSdkExecution {
    PackagePin {
        scaffold: CliOutput,
    },
    Provision {
        first: CliOutput,
        second: CliOutput,
    },
    Rejection {
        build: CliOutput,
    },
    RustInert {
        scaffold: CliOutput,
        build: CliOutput,
    },
}

pub(super) fn scaffold_csharp_package(
    scope: &mut ScenarioScope,
    fixture: &ManagedSdkFixture,
) -> Result<ManagedSdkExecution, String> {
    let package = fixture.csharp_package();
    let parent = package
        .parent()
        .ok_or_else(|| format!("managed SDK package {} has no parent", package.display()))?;
    std::fs::create_dir_all(parent)
        .map_err(|error| format!("create managed SDK package parent: {error}"))?;
    let mut command = scope.cli_process()?.command()?;
    fixture.configure_command(&mut command, false)?;
    command.arg("pkg").arg("new").arg(&package);
    let output = run_cli(
        scope,
        "managed-sdk-csharp-package-scaffold",
        "managed-sdk-csharp-package-scaffold",
        command,
    )?;
    require_success("C# package scaffold", &output)?;
    Ok(ManagedSdkExecution::PackagePin { scaffold: output })
}

pub(super) fn provision_first(
    scope: &mut ScenarioScope,
    fixture: &ManagedSdkFixture,
    poison_path: bool,
) -> Result<CliOutput, String> {
    managed_build(
        scope,
        fixture,
        &fixture.managed_project(),
        poison_path,
        "managed-sdk-first-build",
    )
}

pub(super) fn provision_second(
    scope: &mut ScenarioScope,
    fixture: &ManagedSdkFixture,
    poison_path: bool,
    first: CliOutput,
) -> Result<ManagedSdkExecution, String> {
    let second = managed_build(
        scope,
        fixture,
        &fixture.managed_project(),
        poison_path,
        "managed-sdk-second-build",
    )?;
    Ok(ManagedSdkExecution::Provision { first, second })
}

pub(super) fn reject(
    scope: &mut ScenarioScope,
    fixture: &ManagedSdkFixture,
    poison_path: bool,
) -> Result<ManagedSdkExecution, String> {
    let build = managed_build(
        scope,
        fixture,
        &fixture.managed_project(),
        poison_path,
        "managed-sdk-rejection-build",
    )?;
    Ok(ManagedSdkExecution::Rejection { build })
}

pub(super) fn rust_inert(
    scope: &mut ScenarioScope,
    fixture: &ManagedSdkFixture,
) -> Result<ManagedSdkExecution, String> {
    let scaffold = scaffold_rust_project(scope, fixture)?;
    require_success("Rust-only scaffold", &scaffold)?;
    make_rust_project_asset_free(&fixture.rust_project())?;
    let build = managed_build(
        scope,
        fixture,
        &fixture.rust_project(),
        false,
        "managed-sdk-rust-build",
    )?;
    let sdk_requests = fixture.request_count()?;
    if sdk_requests != 0 {
        return Err(format!(
            "Rust-only build attempted managed SDK provisioning {sdk_requests} time(s)"
        ));
    }
    let build_output = combined_output(&build);
    if !build_output.contains("no assets/ directory, committed an empty target manifest")
        || !build_output.contains("no .csproj found")
        || !build_output.contains("skipping")
    {
        return Err(format!(
            "Rust-only build did not reach the managed-source absence boundary: {build_output:?}"
        ));
    }
    Ok(ManagedSdkExecution::RustInert { scaffold, build })
}

fn scaffold_rust_project(
    scope: &mut ScenarioScope,
    fixture: &ManagedSdkFixture,
) -> Result<CliOutput, String> {
    let project = fixture.rust_project();
    let parent = project
        .parent()
        .ok_or_else(|| format!("managed SDK project {} has no parent", project.display()))?;
    std::fs::create_dir_all(parent)
        .map_err(|error| format!("create managed SDK project parent: {error}"))?;
    let mut command = scope.cli_process()?.command()?;
    fixture.configure_command(&mut command, false)?;
    command
        .arg("new")
        .arg(&project)
        .arg("--template")
        .arg("nostd-minimal")
        .arg("--no-git");
    run_cli(
        scope,
        "managed-sdk-rust-scaffold",
        "managed-sdk-rust-scaffold",
        command,
    )
}

fn make_rust_project_asset_free(project: &Path) -> Result<(), String> {
    for directory in [project.join("assets"), project.join(".acacia/imports")] {
        std::fs::remove_dir_all(&directory)
            .map_err(|error| format!("remove {}: {error}", directory.display()))?;
    }
    let manifest_path = project.join("acacia.toml");
    let text = std::fs::read_to_string(&manifest_path)
        .map_err(|error| format!("read {}: {error}", manifest_path.display()))?;
    let mut manifest = text
        .parse::<toml::Value>()
        .map_err(|error| format!("parse {}: {error}", manifest_path.display()))?;
    manifest
        .as_table_mut()
        .ok_or_else(|| format!("{} is not a TOML table", manifest_path.display()))?
        .remove("build")
        .ok_or_else(|| format!("{} has no build table", manifest_path.display()))?;
    let text = toml::to_string_pretty(&manifest)
        .map_err(|error| format!("serialize {}: {error}", manifest_path.display()))?;
    std::fs::write(&manifest_path, text)
        .map_err(|error| format!("write {}: {error}", manifest_path.display()))
}

fn managed_build(
    scope: &mut ScenarioScope,
    fixture: &ManagedSdkFixture,
    project: &Path,
    poison_path: bool,
    process_name: &str,
) -> Result<CliOutput, String> {
    let mut command = scope.cli_process()?.command()?;
    fixture.configure_command(&mut command, poison_path)?;
    command
        .arg("build")
        .arg("--project")
        .arg(project)
        .arg("--target")
        .arg(host_target()?)
        .arg("--profile")
        .arg("dev");
    run_cli(scope, process_name, process_name, command)
}

fn host_target() -> Result<&'static str, String> {
    match std::env::consts::OS {
        "linux" => Ok("linux"),
        "macos" => Ok("macos"),
        os => Err(format!(
            "managed SDK acceptance has no reviewed build target for host `{os}`"
        )),
    }
}

fn require_success(label: &str, output: &CliOutput) -> Result<(), String> {
    if output.exit_code == Some(0) && output.stdout.valid_utf8 && output.stderr.valid_utf8 {
        Ok(())
    } else {
        Err(format!(
            "{label} failed: exit={:?}; stdout={:?}; stderr={:?}",
            output.exit_code, output.stdout.text, output.stderr.text
        ))
    }
}

pub(super) fn combined_output(output: &CliOutput) -> String {
    format!("{}\n{}", output.stdout.text, output.stderr.text)
}
