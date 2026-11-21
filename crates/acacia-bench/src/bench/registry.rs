use super::schema::Runner;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

use serde::Deserialize;

mod managed_discovery;
mod required_features;
mod rust_discovery;
#[path = "registry/validation.rs"]
mod validation;

use managed_discovery::{ManagedTargetContract, validate_managed_discovery};
use required_features::validate_required_features;
use rust_discovery::{validate_rust_discovery, validate_rust_source};

pub(super) use validation::validate_id;
use validation::{collect_unique, validate_target};

use super::metrics::Metric;
use super::schema::{CAPABILITIES, Fixture};

const BENCHMARK_MANIFEST_SCHEMA_V1: u32 = 1;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RegistryFile {
    schema_version: u32,
    #[serde(default)]
    manual_experiments: Vec<ManualExperiment>,
    targets: Vec<BenchmarkTarget>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ManualExperiment {
    package: String,
    bench: String,
    rationale: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct BenchmarkTarget {
    pub(super) id: String,
    pub(super) sets: Vec<String>,
    pub(super) runner: Runner,
    pub(super) package: Option<String>,
    pub(super) bench: Option<String>,
    pub(super) example: Option<String>,
    pub(super) command: Option<Vec<String>>,
    pub(super) build: Option<Vec<String>>,
    #[serde(default)]
    pub(super) tools: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub(super) features: Vec<String>,
    pub(super) project: Option<String>,
    pub(super) filter: Option<String>,
    #[serde(default)]
    pub(super) samples: Vec<String>,
    #[serde(default)]
    pub(super) capabilities: Vec<String>,
    pub(super) cases: Vec<String>,
    #[serde(default)]
    pub(super) subcases: Vec<String>,
    #[serde(default)]
    pub(super) counter_metrics: Vec<Metric>,
    #[serde(default)]
    pub(super) metric: Metric,
    #[serde(default)]
    pub(super) case_metrics: BTreeMap<String, Metric>,
    #[serde(default)]
    pub(super) fixtures: Vec<Fixture>,
    #[serde(default)]
    pub(super) prepare: bool,
    #[serde(default)]
    pub(super) quiet: bool,
    #[serde(default)]
    pub(super) bounds: Vec<MetricBounds>,
}

impl BenchmarkTarget {
    pub(super) fn instructions(&self) -> bool {
        self.runner.instructions()
            || self.runner == Runner::Command && self.metric == Metric::Instructions
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct MetricBounds {
    pub(super) case: String,
    pub(super) metric: Metric,
    pub(super) minimum: Option<f64>,
    pub(super) maximum: Option<f64>,
}

#[derive(Debug)]
pub(super) struct BenchmarkRegistry {
    targets: BTreeMap<String, BenchmarkTarget>,
    manual_experiments: Vec<ManualExperiment>,
    sets: BTreeSet<String>,
    set_order: Vec<String>,
}

#[derive(Debug)]
pub(super) struct BenchmarkSelection {
    pub(super) targets: Vec<BenchmarkTarget>,
    pub(super) samples: Vec<String>,
}

impl BenchmarkSelection {
    pub(super) fn case_count(&self) -> usize {
        self.targets.iter().map(|target| target.cases.len()).sum()
    }
}

impl BenchmarkRegistry {
    pub(super) fn load(root: &Path) -> Result<Self, String> {
        let path = root.join("benchmarks.toml");
        let text = fs::read_to_string(&path)
            .map_err(|err| format!("read benchmark registry {}: {err}", path.display()))?;
        let registry = Self::parse(&text)?;
        registry.validate_sources(root)?;
        Ok(registry)
    }

    fn parse(text: &str) -> Result<Self, String> {
        let file: RegistryFile =
            toml::from_str(text).map_err(|err| format!("parse benchmarks.toml: {err}"))?;
        if file.schema_version != BENCHMARK_MANIFEST_SCHEMA_V1 {
            return Err(format!(
                "benchmark registry: unsupported version {}; expected {BENCHMARK_MANIFEST_SCHEMA_V1}",
                file.schema_version
            ));
        }
        let targets = collect_unique(file.targets, |target| &target.id, "target")?;
        let sets: BTreeSet<_> = std::iter::once("all".to_owned())
            .chain(
                targets
                    .values()
                    .flat_map(|target| target.sets.iter().cloned()),
            )
            .collect();
        let set_order = sets.iter().cloned().collect();
        let registry = Self {
            targets,
            manual_experiments: file.manual_experiments,
            sets,
            set_order,
        };
        registry.validate()?;
        Ok(registry)
    }

    pub(super) fn public_sets(&self) -> impl Iterator<Item = &str> {
        self.set_order.iter().map(String::as_str)
    }

    pub(super) fn select(&self, set: &str) -> Result<BenchmarkSelection, String> {
        if !self.sets.contains(set)
            && let Some(target) = self.targets.get(set)
        {
            return Ok(BenchmarkSelection {
                targets: vec![target.clone()],
                samples: target.samples.clone(),
            });
        }
        if !self.sets.contains(set) {
            return Err(format!("unknown benchmark set '{set}'"));
        }
        let target_ids = self
            .targets
            .values()
            .filter(|target| set == "all" || target.sets.iter().any(|id| id == set))
            .map(|target| target.id.clone());
        let mut targets = Vec::new();
        let mut samples = BTreeSet::new();
        for id in target_ids {
            let target = self
                .targets
                .get(&id)
                .ok_or_else(|| format!("benchmark set '{set}' references unknown target '{id}'"))?;
            samples.extend(target.samples.iter().cloned());
            targets.push(target.clone());
        }
        Ok(BenchmarkSelection {
            targets,
            samples: samples.into_iter().collect(),
        })
    }

    fn validate(&self) -> Result<(), String> {
        let mut cases = BTreeSet::new();
        for target in self.targets.values() {
            if self.sets.contains(&target.id) {
                return Err(format!("target '{}' conflicts with a set id", target.id));
            }
            validate_target(target, &mut cases)?;
        }
        let mut experiments = BTreeSet::new();
        for experiment in &self.manual_experiments {
            validate_id("manual package", &experiment.package)?;
            validate_id("manual bench", &experiment.bench)?;
            if experiment.rationale.trim() != experiment.rationale
                || experiment.rationale.chars().any(char::is_control)
                || !experiment.rationale.contains(&experiment.package)
                || !experiment.rationale.contains(&experiment.bench)
            {
                return Err(format!(
                    "manual benchmark '{}:{}' requires a subject-specific rationale",
                    experiment.package, experiment.bench
                ));
            }
            if !experiments.insert((&experiment.package, &experiment.bench))
                || self.targets.values().any(|target| {
                    target.package.as_ref() == Some(&experiment.package)
                        && target.bench.as_ref() == Some(&experiment.bench)
                })
            {
                return Err(format!(
                    "benchmark '{}:{}' must have exactly one classification",
                    experiment.package, experiment.bench
                ));
            }
        }
        Ok(())
    }

    fn validate_sources(&self, root: &Path) -> Result<(), String> {
        for sample in self.targets.values().flat_map(|target| &target.samples) {
            acacia_project::scaffold::sample_project_path(sample)
                .map_err(|error| error.to_string())?;
        }
        let mut registered_rust = BTreeSet::new();
        let mut managed_contracts = Vec::new();
        let mut managed_projects = BTreeSet::new();
        for target in self.targets.values() {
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
                        bench,
                        &target.features,
                    )?;
                    let source_path = crate_root.join("benches").join(format!("{bench}.rs"));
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
                    let exists = manifest
                        .get("example")
                        .and_then(toml::Value::as_array)
                        .is_some_and(|items| {
                            items.iter().any(|item| {
                                item.get("name").and_then(toml::Value::as_str) == Some(example)
                                    && project
                                        .parent()
                                        .expect("manifest parent")
                                        .join(
                                            item.get("path")
                                                .and_then(toml::Value::as_str)
                                                .map(str::to_owned)
                                                .unwrap_or_else(|| {
                                                    format!("examples/{example}.rs")
                                                }),
                                        )
                                        .is_file()
                            })
                        });
                    if manifest["package"]["name"].as_str() != target.package.as_deref() {
                        return Err(format!(
                            "{}: example package does not match manifest",
                            target.id
                        ));
                    }
                    if !exists {
                        return Err(format!("{}: example source is missing", target.id));
                    }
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
                Runner::Command => {}
                Runner::CiBackends | Runner::BundleSize => {}
            }
        }
        for experiment in &self.manual_experiments {
            registered_rust.insert(validate_manual_experiment(root, experiment)?);
        }
        validate_rust_discovery(root, &registered_rust)?;
        validate_managed_discovery(root, &managed_projects, &managed_contracts)
    }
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
