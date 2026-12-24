use std::{
    path::{Path, PathBuf},
    process::{Command, Output},
};

use acacia_engine_packages::{
    EnginePackageKind, catalog, managed_engine_package_define,
    managed_sources::{ManagedGeneratedType, ManagedSourceCatalog, PROJECTS},
};
use serde::Serialize;

use acacia_dev_support::{
    process::run_relayed_command,
    workspace_artifacts::{ArtifactKind, require_produced},
};

const OUTPUT: &str = "target/acacia-dev/managed-contract";
pub(crate) const REPORT: &str = "target/acacia-dev/managed-contract/report.json";
const TOOL: &str = "dotnet/Acacia/PackageContract/Acacia.PackageContract.csproj";
/// The analyzer marker attributes. `Directory.Build.props` compiles them into
/// the engine and editor assemblies outside the catalog, so the contract
/// compiles them too, available under every selection.
pub(crate) const MARKERS: &str = "dotnet/Acacia/Analyzers/Markers";

#[derive(Serialize)]
struct ContractInput {
    packages: Vec<PackageInput>,
    sources: Vec<SourceInput>,
    generated_types: Vec<ManagedGeneratedType>,
}

#[derive(Serialize)]
struct PackageInput {
    id: &'static str,
    define: String,
    required: bool,
    requires: &'static [&'static str],
}

#[derive(Serialize)]
struct SourceInput {
    path: String,
    requirements: Vec<Vec<String>>,
    editor_only: bool,
}

pub(crate) fn run(args: Vec<String>) -> Result<(), String> {
    if args.iter().any(|arg| matches!(arg.as_str(), "--help" | "-h")) {
        println!("Usage: just packages managed");
        println!("Statically check managed references for every dependency-valid package selection.");
        return Ok(());
    }
    if !args.is_empty() {
        return Err("packages managed checks the general contract and accepts no profile filter".into());
    }
    let root = acacia_dev_support::workspace_root().map_err(|error| error.to_string())?;
    let mismatches = acacia_engine_packages::managed_sources::sync_reports(&root, false)
        .map_err(|error| error.to_string())?
        .into_iter()
        .flat_map(|report| report.mismatches)
        .collect::<Vec<_>>();
    if !mismatches.is_empty() {
        return Err(format!(
            "managed source catalog is inconsistent:\n{}",
            mismatches.join("\n")
        ));
    }
    let input = contract_input(&root)?;
    let output = root.join(OUTPUT);
    std::fs::create_dir_all(&output).map_err(|error| error.to_string())?;
    let input_path = output.join("input.json");
    std::fs::write(
        &input_path,
        serde_json::to_vec_pretty(&input).map_err(|error| error.to_string())?,
    )
    .map_err(|error| error.to_string())?;
    let artifacts = output.join("tool");
    // The build's output is passed on as MSBuild writes it: the step runner
    // reads its lines to keep the build's time out of the step's timeout.
    logged(
        Command::new("dotnet")
            .current_dir(&root)
            .args(["build", TOOL, "--nologo", "--no-incremental", "--artifacts-path"])
            .arg(&artifacts),
        |command| run_relayed_command(command, None),
        &output.join("tool-build.log"),
    )?;
    let binary = artifacts.join("bin/Acacia.PackageContract/debug/Acacia.PackageContract.dll");
    logged(
        Command::new("dotnet").arg(&binary).arg("--self-test"),
        Command::output,
        &output.join("self-test.log"),
    )?;
    let report = root.join(REPORT);
    let result = logged(
        Command::new("dotnet").arg(&binary).arg(&input_path).arg(&report),
        Command::output,
        &output.join("contract.log"),
    );
    println!("managed package contract report: {}", report.display());
    result?;
    require_produced(&root, REPORT, ArtifactKind::File).map_err(|error| error.to_string())
}

fn contract_input(root: &Path) -> Result<ContractInput, String> {
    let sources = ManagedSourceCatalog::load(root).map_err(|error| error.to_string())?;
    let mut inputs = Vec::new();
    // The contract compiles the assemblies; their test projects build
    // against them, so the assemblies' sources are what it checks.
    let assemblies = sources
        .projects
        .into_iter()
        .filter(|project| PROJECTS.contains(&project.project.as_str()));
    for project in assemblies {
        let directory = root.join(&project.project).parent().unwrap().to_path_buf();
        for group in project.groups {
            let mut requirements = group.requirements;
            if project.project == PROJECTS[1] {
                requirements.push(vec!["acacia-editor".into()]);
            }
            for file in group.files {
                inputs.push(SourceInput {
                    path: directory.join(file).display().to_string(),
                    requirements: requirements.clone(),
                    editor_only: project.project == PROJECTS[1],
                });
            }
        }
    }
    for path in marker_sources(root)? {
        inputs.push(SourceInput {
            path: path.display().to_string(),
            requirements: Vec::new(),
            editor_only: false,
        });
    }
    Ok(ContractInput {
        packages: catalog()
            .iter()
            .map(|package| PackageInput {
                id: package.id,
                define: managed_engine_package_define(package.id),
                required: package.kind == EnginePackageKind::Required,
                requires: package.requires,
            })
            .collect(),
        sources: inputs,
        generated_types: sources.generated_types,
    })
}

pub(crate) fn marker_sources(root: &Path) -> Result<Vec<PathBuf>, String> {
    let directory = root.join(MARKERS);
    let entries = std::fs::read_dir(&directory).map_err(|error| format!("read {}: {error}", directory.display()))?;
    let mut paths = Vec::new();
    for entry in entries {
        let path = entry
            .map_err(|error| format!("read {}: {error}", directory.display()))?
            .path();
        if path.extension().is_some_and(|extension| extension == "cs") {
            paths.push(path);
        }
    }
    paths.sort();
    Ok(paths)
}

/// Runs `command` through `run` and keeps its output in `log`.
fn logged(
    command: &mut Command,
    run: impl FnOnce(&mut Command) -> std::io::Result<Output>,
    log: &Path,
) -> Result<(), String> {
    let output = run(command).map_err(|error| format!("run {command:?}: {error}"))?;
    let mut text = output.stdout;
    text.extend_from_slice(&output.stderr);
    std::fs::write(log, &text).map_err(|error| format!("write {}: {error}", log.display()))?;
    if output.status.success() {
        return Ok(());
    }
    let diagnostics = String::from_utf8_lossy(&text)
        .lines()
        .take(40)
        .collect::<Vec<_>>()
        .join("\n");
    Err(format!(
        "managed contract command exited {}; log: {}\n{diagnostics}",
        output.status,
        log.display()
    ))
}

#[cfg(test)]
#[path = "tests/managed_contract.rs"]
mod tests;
