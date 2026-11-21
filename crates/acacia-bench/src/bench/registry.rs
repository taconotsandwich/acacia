use acacia_bench::registry::Runner;
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

mod managed_discovery;
mod required_features;
mod rust_discovery;
#[path = "registry/source.rs"]
mod source;

use managed_discovery::{ManagedTargetContract, validate_managed_discovery};
use required_features::validate_required_features;
use rust_discovery::{validate_rust_discovery, validate_rust_source};

use super::metrics::Metric;
pub(super) use acacia_bench::registry::{
    BenchmarkRegistry, BenchmarkSelection, BenchmarkTarget, ManualExperiment,
};

pub(super) fn load(root: &Path) -> Result<BenchmarkRegistry, String> {
    let registry = BenchmarkRegistry::load(root)?;
    validate_sources(&registry, root)?;
    Ok(registry)
}
pub(super) fn validate_sources(registry: &BenchmarkRegistry, root: &Path) -> Result<(), String> {
    for sample in registry.targets.values().flat_map(|target| &target.samples) {
        acacia_project::scaffold::sample_project_path(sample).map_err(|error| error.to_string())?;
    }
    let mut registered_rust = BTreeSet::new();
    let mut managed_contracts = Vec::new();
    let mut managed_projects = BTreeSet::new();
    for target in registry.targets.values() {
        match target.runner {
            Runner::CargoCriterion
            | Runner::CargoInstructions
            | Runner::CargoCallgrind
            | Runner::CargoCounter => {
                let package = target.package.as_deref().expect("validated package");
                let bench = target.bench.as_deref().expect("validated bench");
                let crate_root = root.join("crates").join(package);
                let manifest_path = crate_root.join("Cargo.toml");
                let manifest = fs::read_to_string(&manifest_path).map_err(|err| {
                    format!(
                        "read benchmark package manifest {}: {err}",
                        manifest_path.display()
                    )
                })?;
                let parsed: toml::Value = toml::from_str(&manifest)
                    .map_err(|err| format!("parse {}: {err}", manifest_path.display()))?;
                if parsed
                    .get("package")
                    .and_then(|value| value.get("name"))
                    .and_then(toml::Value::as_str)
                    != Some(package)
                    || !parsed
                        .get("bench")
                        .and_then(toml::Value::as_array)
                        .is_some_and(|benches| {
                            benches.iter().any(|item| {
                                item.get("name").and_then(toml::Value::as_str) == Some(bench)
                            })
                        })
                {
                    return Err(format!(
                        "benchmark target '{}' does not match {}",
                        target.id,
                        manifest_path.display()
                    ));
                }
                validate_required_features(
                    &target.id,
                    &manifest_path,
                    &manifest,
                    "bench",
                    bench,
                    &target.features,
                )?;
                let entry = parsed
                    .get("bench")
                    .and_then(toml::Value::as_array)
                    .unwrap()
                    .iter()
                    .find(|entry| entry.get("name").and_then(toml::Value::as_str) == Some(bench))
                    .unwrap();
                let source_path = crate_root.join(
                    entry
                        .get("path")
                        .and_then(toml::Value::as_str)
                        .map(str::to_owned)
                        .unwrap_or_else(|| format!("benches/{bench}.rs")),
                );
                if !source_path.is_file() {
                    return Err(format!(
                        "{}: missing bench source {}",
                        target.id,
                        source_path.display()
                    ));
                }
                if matches!(
                    target.runner,
                    Runner::CargoCriterion | Runner::CargoInstructions
                ) {
                    validate_rust_source(&source_path, &target.cases, &target.samples)?;
                }
                if matches!(target.runner, Runner::CargoCallgrind | Runner::CargoCounter) {
                    source::validate(root, target, &source_path, &crate_root)?;
                }
                registered_rust.insert(source_path);
            }
            Runner::CargoExample => {
                let project = root.join(
                    target
                        .project
                        .as_deref()
                        .expect("validated example manifest"),
                );
                let text = fs::read_to_string(&project).map_err(|e| e.to_string())?;
                let manifest: toml::Value = toml::from_str(&text).map_err(|e| e.to_string())?;
                let example = target.example.as_deref().expect("validated example");
                if manifest
                    .get("package")
                    .and_then(|package| package.get("name"))
                    .and_then(toml::Value::as_str)
                    != target.package.as_deref()
                {
                    return Err(format!(
                        "{}: example package does not match manifest {}",
                        target.id,
                        project.display()
                    ));
                }
                let entry = manifest
                    .get("example")
                    .and_then(toml::Value::as_array)
                    .into_iter()
                    .flatten()
                    .find(|item| item.get("name").and_then(toml::Value::as_str) == Some(example))
                    .ok_or_else(|| {
                        format!(
                            "{}: example {example} is missing from {}",
                            target.id,
                            project.display()
                        )
                    })?;
                let crate_root = project.parent().ok_or("example manifest has no parent")?;
                let source_path = crate_root.join(
                    entry
                        .get("path")
                        .and_then(toml::Value::as_str)
                        .map(str::to_owned)
                        .unwrap_or_else(|| format!("examples/{example}.rs")),
                );
                if !source_path.is_file() {
                    return Err(format!(
                        "{}: example source is missing: {}",
                        target.id,
                        source_path.display()
                    ));
                }
                validate_required_features(
                    &target.id,
                    &project,
                    &text,
                    "example",
                    example,
                    &target.features,
                )?;
                source::validate(root, target, &source_path, crate_root)?;
            }
            Runner::DotnetExample => {
                let project = root.join(target.project.as_deref().expect("validated project"));
                if !project.is_file() {
                    return Err(format!(
                        "managed latency project missing: {}",
                        project.display()
                    ));
                }
                let program = project.parent().expect("project parent").join("Program.cs");
                let text = fs::read_to_string(&program).map_err(|error| error.to_string())?;
                let cases = text
                    .lines()
                    .filter_map(|line| {
                        line.trim()
                            .strip_prefix("[\"")
                            .and_then(|line| line.split_once("\"] ="))
                            .map(|(case, _)| case.to_owned())
                    })
                    .collect::<BTreeSet<_>>();
                if cases != target.cases.iter().cloned().collect() {
                    return Err(format!(
                        "{}: managed latency cases do not match its program",
                        target.id
                    ));
                }
            }
            Runner::DotnetCallgrind => {
                let project = target.project.as_deref().expect("validated project");
                let project_path = root.join(project);
                if !project_path.is_file() {
                    return Err(format!(
                        "benchmark project does not exist: {}",
                        project_path.display()
                    ));
                }
                managed_projects.insert(project_path);
                let filter = target.filter.as_deref().expect("validated filter");
                let mut classes = BTreeSet::new();
                for pattern in filter.split('|') {
                    let class = pattern.trim_matches('*');
                    if class.is_empty() {
                        return Err(format!(
                            "benchmark target '{}' has an empty managed filter",
                            target.id
                        ));
                    }
                    classes.insert(class.to_string());
                }
                managed_contracts.push(ManagedTargetContract {
                    id: target.id.clone(),
                    classes,
                    cases: target.cases.iter().cloned().collect(),
                    samples: target.samples.clone(),
                });
            }
            Runner::Command => {
                let path = root.join(
                    target
                        .source
                        .as_deref()
                        .ok_or_else(|| format!("{}: command source missing", target.id))?,
                );
                source::validate(root, target, &path, root)?;
            }
            Runner::CiBackends | Runner::BundleSize => {}
        }
    }
    for experiment in &registry.manual_experiments {
        registered_rust.insert(validate_manual_experiment(root, experiment)?);
    }
    validate_rust_discovery(root, &registered_rust)?;
    validate_managed_discovery(root, &managed_projects, &managed_contracts)
}
fn validate_manual_experiment(
    root: &Path,
    experiment: &ManualExperiment,
) -> Result<PathBuf, String> {
    let crate_root = root.join("crates").join(&experiment.package);
    let manifest_path = crate_root.join("Cargo.toml");
    let source = fs::read_to_string(&manifest_path).map_err(|err| {
        format!(
            "read manual benchmark manifest {}: {err}",
            manifest_path.display()
        )
    })?;
    let manifest: toml::Value = toml::from_str(&source).map_err(|err| {
        format!(
            "parse manual benchmark manifest {}: {err}",
            manifest_path.display()
        )
    })?;
    let package = manifest
        .get("package")
        .and_then(|package| package.get("name"))
        .and_then(toml::Value::as_str);
    let bench = manifest
        .get("bench")
        .and_then(toml::Value::as_array)
        .into_iter()
        .flatten()
        .find(|bench| {
            bench.get("name").and_then(toml::Value::as_str) == Some(experiment.bench.as_str())
        });
    let relative_path = format!("benches/{}.rs", experiment.bench);
    let source_path = crate_root.join(&relative_path);
    if package != Some(experiment.package.as_str())
        || !bench.is_some_and(|bench| {
            bench.get("harness").and_then(toml::Value::as_bool) == Some(false)
                && bench
                    .get("path")
                    .and_then(toml::Value::as_str)
                    .unwrap_or(&relative_path)
                    == relative_path
        })
        || !source_path.is_file()
    {
        return Err(format!(
            "manual benchmark '{}:{}' must name an existing harness-free Cargo bench at {relative_path}",
            experiment.package, experiment.bench
        ));
    }
    Ok(source_path)
}

#[cfg(test)]
#[path = "../tests/bench/registry/mod.rs"]
mod tests;

#[cfg(test)]
pub(super) use acacia_bench::registry::MetricBounds;
