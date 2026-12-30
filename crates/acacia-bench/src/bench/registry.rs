use acacia_bench::registry::Runner;
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

mod managed_discovery;
mod rust_discovery;
mod source;

use managed_discovery::{ManagedTargetContract, validate_managed_discovery};
use rust_discovery::{validate_rust_discovery, validate_rust_source};

#[cfg(test)]
use super::metrics::Metric;
pub(super) use acacia_bench::registry::{BenchmarkRegistry, BenchmarkSelection, BenchmarkTarget, ManualExperiment};

pub(super) fn load(root: &Path) -> Result<BenchmarkRegistry, String> {
    let registry = BenchmarkRegistry::load(root).map_err(|error| error.to_string())?;
    validate_sources(&registry, root)?;
    Ok(registry)
}
pub(super) fn validate_sources(registry: &BenchmarkRegistry, root: &Path) -> Result<(), String> {
    for target in registry.targets.values() {
        for sample in &target.samples {
            sample_path(root, sample).map_err(|error| format!("{}: sample {sample}: {error}", target.id))?;
        }
    }
    let mut registered_rust = BTreeSet::new();
    let mut managed_contracts = Vec::new();
    let mut managed_projects = BTreeSet::new();
    for target in registry.targets.values() {
        match target.runner {
            Runner::CargoCriterion | Runner::CargoInstructions | Runner::CargoCallgrind | Runner::CargoCounter => {
                let package = target.package.as_deref().expect("validated package");
                let bench = target.bench.as_deref().expect("validated bench");
                let (metadata, cargo_target) = registry
                    .cargo
                    .resolve(package, bench, cargo_metadata::TargetKind::Bench)
                    .map_err(|error| format!("{}: {error}", target.id))?;
                let source_path = cargo_target.src_path.clone().into_std_path_buf();
                if !source_path.is_file() {
                    return Err(format!("{}: missing bench source {}", target.id, source_path.display()));
                }
                if matches!(target.runner, Runner::CargoCriterion | Runner::CargoInstructions) {
                    validate_rust_source(&source_path, &target.cases, &target.samples)
                        .map_err(|error| format!("{}: {error}", target.id))?;
                }
                if matches!(target.runner, Runner::CargoCallgrind | Runner::CargoCounter) {
                    source::validate(root, target, &source_path, library_source(metadata))?;
                }
                registered_rust.insert(source_path);
            }
            Runner::CargoExample => {
                let (package, cargo_target) = registry
                    .cargo
                    .resolve(
                        target.package.as_deref().expect("validated package"),
                        target.example.as_deref().expect("validated example"),
                        cargo_metadata::TargetKind::Example,
                    )
                    .map_err(|error| format!("{}: {error}", target.id))?;
                let source_path = cargo_target.src_path.clone().into_std_path_buf();
                if !source_path.is_file() {
                    return Err(format!(
                        "{}: example source is missing: {}",
                        target.id,
                        source_path.display()
                    ));
                }
                source::validate(root, target, &source_path, library_source(package))?;
            }
            Runner::DotnetExample => {
                let project = root.join(target.project.as_deref().expect("validated project"));
                if !project.is_file() {
                    return Err(format!(
                        "{}: managed latency project missing: {}",
                        target.id,
                        project.display()
                    ));
                }
                let program = project
                    .parent()
                    .ok_or_else(|| format!("{}: managed project has no parent: {}", target.id, project.display()))?
                    .join("Program.cs");
                let text = fs::read_to_string(&program).map_err(|error| {
                    format!(
                        "{}: read managed benchmark program {}: {error}",
                        target.id,
                        program.display()
                    )
                })?;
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
                        "{}: managed latency cases do not match program {}",
                        target.id,
                        program.display()
                    ));
                }
            }
            Runner::DotnetCallgrind => {
                let project = target.project.as_deref().expect("validated project");
                let project_path = root.join(project);
                if !project_path.is_file() {
                    return Err(format!(
                        "{}: benchmark project does not exist: {}",
                        target.id,
                        project_path.display()
                    ));
                }
                managed_projects.insert(project_path);
                let filter = target.filter.as_deref().expect("validated filter");
                let mut classes = BTreeSet::new();
                for pattern in filter.split('|') {
                    let class = pattern.trim_matches('*');
                    if class.is_empty() {
                        return Err(format!("benchmark target '{}' has an empty managed filter", target.id));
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
                source::validate(root, target, &path, None)?;
            }
            Runner::ProjectTest => {
                let project = root.join(target.project.as_deref().expect("validated project"));
                let canonical = super::provenance::command_source(root, &project)
                    .map_err(|error| format!("{}: {error}", target.id))?;
                if !canonical.is_dir() {
                    return Err(format!(
                        "{}: project-test project {} is not a directory",
                        target.id,
                        canonical.display()
                    ));
                }
                let has_manifest = fs::read_dir(&canonical)
                    .map_err(|error| format!("{}: read project {}: {error}", target.id, canonical.display()))?
                    .filter_map(Result::ok)
                    .any(|entry| entry.path().extension().and_then(|ext| ext.to_str()) == Some("acaprj"));
                if !has_manifest {
                    return Err(format!(
                        "{}: project-test project {} has no .acaprj manifest",
                        target.id,
                        canonical.display()
                    ));
                }
            }
        }
    }
    for experiment in &registry.manual_experiments {
        registered_rust.insert(validate_manual_experiment(&registry.cargo, experiment)?);
    }
    validate_rust_discovery(&registry.cargo, &registered_rust)
        .map_err(|error| format!("benchmark Rust source discovery in {}: {error}", root.display()))?;
    validate_managed_discovery(root, &managed_projects, &managed_contracts)
        .map_err(|error| format!("benchmark managed source discovery in {}: {error}", root.display()))
}
fn library_source(package: &cargo_metadata::Package) -> Option<&Path> {
    use cargo_metadata::TargetKind;
    package
        .targets
        .iter()
        .find(|target| {
            target.kind.iter().any(|kind| {
                matches!(
                    kind,
                    TargetKind::Lib
                        | TargetKind::RLib
                        | TargetKind::DyLib
                        | TargetKind::CDyLib
                        | TargetKind::StaticLib
                        | TargetKind::ProcMacro
                )
            })
        })
        .map(|target| target.src_path.as_std_path())
}

fn validate_manual_experiment(
    cargo: &acacia_bench::registry::cargo::CargoWorkspace,
    experiment: &ManualExperiment,
) -> Result<PathBuf, String> {
    let (_, target) = cargo
        .resolve(
            &experiment.package,
            &experiment.bench,
            cargo_metadata::TargetKind::Bench,
        )
        .map_err(|error| error.to_string())?;
    let source = target.src_path.clone().into_std_path_buf();
    if !source.is_file() {
        return Err(format!(
            "manual benchmark {}:{}: missing source {}",
            experiment.package,
            experiment.bench,
            source.display()
        ));
    }
    Ok(source)
}

#[cfg(test)]
#[path = "../tests/bench/registry/mod.rs"]
mod tests;

#[cfg(test)]
pub(super) use acacia_bench::registry::MetricBounds;

pub(super) fn within_cases(id: &str, cases: &[&str]) -> bool {
    cases
        .iter()
        .any(|case| id == *case || id.starts_with(&format!("{case}.")))
}

/// Locate raw benchmark inputs. Engine workloads validate project semantics.
pub(super) fn sample_path(root: &Path, sample: &str) -> Result<PathBuf, String> {
    let mut components = Path::new(sample).components();
    if !matches!(components.next(), Some(std::path::Component::Normal(_))) || components.next().is_some() {
        return Err(format!("invalid benchmark sample ID {sample:?}"));
    }
    let source = root.join("samples").join(sample);
    let manifest_name = format!("{sample}.acaprj");
    if !source.join(&manifest_name).is_file() {
        return Err(format!(
            "sample {sample} has no {manifest_name} in {}",
            source.display()
        ));
    }
    Ok(source)
}
