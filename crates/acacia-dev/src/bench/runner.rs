use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    process::{Command, Stdio},
};

use super::registry::{BenchmarkSelection, BenchmarkTarget};

const SAMPLE_ENV: &str = "ACACIA_BENCH_SAMPLES";
const UNAVAILABLE_MARKER: &str = "ACACIA_BENCH_UNAVAILABLE:gpu";

pub(super) struct RunReport {
    pub(super) cases: Vec<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TargetOutcome {
    Ran,
    Unavailable,
}

pub(super) fn run_selection(
    root: &Path,
    selection: &BenchmarkSelection,
    sample_paths: &BTreeMap<String, String>,
    allowed_unavailable: &BTreeSet<String>,
) -> Result<RunReport, String> {
    let mut cases = Vec::new();
    for target in &selection.targets {
        println!("BENCH {} ({} cases)", target.id, target.cases.len());
        let sample_json = target_sample_json(target, sample_paths)?;
        let outcome = run_target(root, target, &sample_json, allowed_unavailable)?;
        if target.runner == "cargo-criterion" && outcome == TargetOutcome::Ran {
            cases.extend(target.cases.iter().cloned());
        }
    }
    Ok(RunReport { cases })
}

fn target_sample_json(
    target: &BenchmarkTarget,
    sample_paths: &BTreeMap<String, String>,
) -> Result<String, String> {
    let mut target_paths = BTreeMap::new();
    for id in &target.samples {
        let path = sample_paths.get(id).ok_or_else(|| {
            format!(
                "benchmark target '{}' has no inspected path for sample '{id}'",
                target.id
            )
        })?;
        target_paths.insert(id, path);
    }
    serde_json::to_string(&target_paths).map_err(|err| {
        format!(
            "serialize samples for benchmark target '{}': {err}",
            target.id
        )
    })
}

fn run_target(
    root: &Path,
    target: &BenchmarkTarget,
    sample_json: &str,
    allowed_unavailable: &BTreeSet<String>,
) -> Result<TargetOutcome, String> {
    let mut command = match target.runner.as_str() {
        "cargo-criterion" => cargo_command(target)?,
        "dotnet-bdn" => dotnet_command(target)?,
        "bundle-size" => {
            super::bundle_size::run(root, target)?;
            return Ok(TargetOutcome::Ran);
        }
        other => return Err(format!("unsupported benchmark runner '{other}'")),
    };
    command.current_dir(root).env(SAMPLE_ENV, sample_json);
    if target.capabilities.iter().any(|value| value == "gpu") {
        run_capability_target(command, target, allowed_unavailable)
    } else {
        let status = command
            .status()
            .map_err(|err| format!("start benchmark target '{}': {err}", target.id))?;
        if status.success() {
            Ok(TargetOutcome::Ran)
        } else {
            Err(format!(
                "benchmark target '{}' failed with {status}",
                target.id
            ))
        }
    }
}

fn cargo_command(target: &BenchmarkTarget) -> Result<Command, String> {
    let package = target
        .package
        .as_deref()
        .ok_or_else(|| format!("cargo target '{}' has no package", target.id))?;
    let bench = target
        .bench
        .as_deref()
        .ok_or_else(|| format!("cargo target '{}' has no bench", target.id))?;
    let mut command = Command::new("cargo");
    command.args(["bench", "--package", package, "--bench", bench]);
    if !target.features.is_empty() {
        command.args(["--features", &target.features.join(",")]);
    }
    Ok(command)
}

fn dotnet_command(target: &BenchmarkTarget) -> Result<Command, String> {
    let project = target
        .project
        .as_deref()
        .ok_or_else(|| format!("dotnet target '{}' has no project", target.id))?;
    let filter = target
        .filter
        .as_deref()
        .ok_or_else(|| format!("dotnet target '{}' has no filter", target.id))?;
    let mut command = Command::new("dotnet");
    command.args([
        "run",
        "--configuration",
        "Release",
        "--project",
        project,
        "--",
        "--filter",
        filter,
    ]);
    Ok(command)
}

fn run_capability_target(
    mut command: Command,
    target: &BenchmarkTarget,
    allowed_unavailable: &BTreeSet<String>,
) -> Result<TargetOutcome, String> {
    let output = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|err| format!("start benchmark target '{}': {err}", target.id))?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    print!("{stdout}");
    eprint!("{stderr}");
    if output.status.success() {
        return Ok(TargetOutcome::Ran);
    }
    let unavailable = stdout.contains(UNAVAILABLE_MARKER) || stderr.contains(UNAVAILABLE_MARKER);
    if unavailable && allowed_unavailable.contains("gpu") {
        println!("UNAVAILABLE {}: gpu", target.id);
        Ok(TargetOutcome::Unavailable)
    } else if unavailable {
        Err(format!(
            "benchmark target '{}' requires gpu; rerun with --allow-unavailable gpu to permit an explicit unavailable result",
            target.id
        ))
    } else {
        Err(format!(
            "benchmark target '{}' failed with {}",
            target.id, output.status
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_environment_contains_only_declared_samples() {
        let target = BenchmarkTarget {
            id: "target".to_string(),
            owner: "core".to_string(),
            runner: "cargo-criterion".to_string(),
            package: Some("package".to_string()),
            bench: Some("bench".to_string()),
            features: Vec::new(),
            project: None,
            filter: None,
            samples: vec!["core".to_string()],
            capabilities: Vec::new(),
            cases: vec!["core.case".to_string()],
        };
        let available = BTreeMap::from([
            ("core".to_string(), "/samples/core".to_string()),
            ("3d-minimal".to_string(), "/samples/3d-minimal".to_string()),
        ]);
        let json = target_sample_json(&target, &available).unwrap();
        let values: BTreeMap<String, String> = serde_json::from_str(&json).unwrap();
        assert_eq!(
            values,
            BTreeMap::from([("core".to_string(), "/samples/core".to_string())])
        );
    }
}
