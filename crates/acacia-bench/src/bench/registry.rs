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
use validation::{collect_unique, require_exact_values, validate_target};

use super::{bundle_size, metrics::Metric};

const REQUIRED_SETS: [&str; 8] = [
    "all",
    "core",
    "network",
    "scripting-cs",
    "scripting-rs",
    "tilemap",
    "terrain",
    "build",
];
const SAMPLE_IDS: [&str; 5] = [
    "sample-core",
    "sample-2d-minimal",
    "sample-3d-minimal",
    "sample-rust-minimal",
    "sample-nostd-minimal",
];
const CAPABILITIES: [&str; 15] = [
    "gpu",
    "audio-output-device",
    "chrome-for-testing",
    "macos",
    "process-metrics",
    "linux-network-isolation",
    "ci-workers",
    "ios-simulator",
    "android-emulator",
    "engine-build-source",
    "unix",
    "linux",
    "windows",
    "pulseaudio-fixture",
    "pipewire-fixture",
];
const BENCHMARK_MANIFEST_SCHEMA_V1: u32 = 1;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RegistryFile {
    schema_version: u32,
    capabilities: Vec<String>,
    #[serde(default)]
    manual_experiments: Vec<ManualExperiment>,
    targets: Vec<BenchmarkTarget>,
    sets: Vec<BenchmarkSet>,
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
    pub(super) owner: String,
    pub(super) runner: String,
    pub(super) package: Option<String>,
    pub(super) bench: Option<String>,
    pub(super) example: Option<String>,
    pub(super) test: Option<String>,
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
    pub(super) limits: BTreeMap<String, f64>,
    #[serde(default)]
    pub(super) minimums: BTreeMap<String, f64>,
    #[serde(default)]
    pub(super) metric: Metric,
    #[serde(default)]
    pub(super) case_metrics: BTreeMap<String, Metric>,
    #[serde(default)]
    pub(super) fixtures: Vec<String>,
    #[serde(default)]
    pub(super) prepare: bool,
    #[serde(default)]
    pub(super) quiet: bool,
    #[serde(default)]
    pub(super) bounds: Vec<MetricBounds>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct MetricBounds {
    pub(super) case: String,
    pub(super) metric: Metric,
    pub(super) minimum: Option<f64>,
    pub(super) maximum: Option<f64>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct BenchmarkSet {
    id: String,
    expected_count: usize,
    #[serde(default)]
    targets: Vec<String>,
    #[serde(default)]
    sets: Vec<String>,
}

#[derive(Debug)]
pub(super) struct BenchmarkRegistry {
    targets: BTreeMap<String, BenchmarkTarget>,
    manual_experiments: Vec<ManualExperiment>,
    sets: BTreeMap<String, BenchmarkSet>,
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
        require_exact_values("capabilities", &file.capabilities, &CAPABILITIES)?;
        let targets = collect_unique(file.targets, |target| &target.id, "target")?;
        let set_order = file.sets.iter().map(|set| set.id.clone()).collect();
        let sets = collect_unique(file.sets, |set| &set.id, "set")?;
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
        if !self.sets.contains_key(set)
            && let Some(target) = self.targets.get(set)
        {
            return Ok(BenchmarkSelection {
                targets: vec![target.clone()],
                samples: target.samples.clone(),
            });
        }
        let target_ids = self.expand_set(set, &mut Vec::new())?;
        let mut targets = Vec::with_capacity(target_ids.len());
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
        for required in REQUIRED_SETS {
            if !self.sets.contains_key(required) {
                return Err(format!(
                    "benchmark registry is missing required set '{required}'"
                ));
            }
        }
        let mut cases = BTreeSet::new();
        for target in self.targets.values() {
            validate_target(target, &self.sets, &mut cases)?;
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
        for (set_id, set) in &self.sets {
            let selection = self.select(set_id)?;
            if selection.case_count() != set.expected_count {
                return Err(format!(
                    "benchmark set '{set_id}' expands to {} cases; expected {}",
                    selection.case_count(),
                    set.expected_count
                ));
            }
            if set_id != "all" {
                if !set.sets.is_empty() || set.targets.is_empty() {
                    return Err(format!(
                        "benchmark set '{set_id}' must directly own non-empty targets"
                    ));
                }
                for target in &selection.targets {
                    if target.owner.as_str() != set_id.as_str() {
                        return Err(format!(
                            "benchmark target '{}' is owned by '{}' but listed by '{set_id}'",
                            target.id, target.owner
                        ));
                    }
                }
            }
        }
        let all = &self.sets["all"];
        let expected_children = self
            .sets
            .keys()
            .map(String::as_str)
            .filter(|id| *id != "all")
            .collect::<BTreeSet<_>>();
        let actual_children = all.sets.iter().map(String::as_str).collect::<BTreeSet<_>>();
        if !all.targets.is_empty() || actual_children != expected_children {
            return Err("benchmark set 'all' must compose every other public set once".to_string());
        }
        let owned = self
            .sets
            .iter()
            .filter(|(id, _)| id.as_str() != "all")
            .flat_map(|(_, set)| set.targets.iter().cloned())
            .collect::<BTreeSet<_>>();
        let target_ids = self.targets.keys().cloned().collect::<BTreeSet<_>>();
        if owned != target_ids {
            return Err(
                "every benchmark target must be owned by exactly one public set".to_string(),
            );
        }
        Ok(())
    }

    fn validate_sources(&self, root: &Path) -> Result<(), String> {
        let mut registered_rust = BTreeSet::new();
        let mut managed_contracts = Vec::new();
        let mut managed_projects = BTreeSet::new();
        for target in self.targets.values() {
            match target.runner.as_str() {
                "cargo-criterion" | "cargo-instructions" | "cargo-callgrind" | "cargo-counter" => {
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
                    if matches!(
                        target.runner.as_str(),
                        "cargo-criterion" | "cargo-instructions"
                    ) {
                        validate_rust_source(&source_path, &target.cases, &target.samples)?;
                    }
                    registered_rust.insert(source_path);
                }
                "cargo-test" => super::test_harness::validate_source(root, target)?,
                "cargo-example" => {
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
                    if !exists {
                        return Err(format!("{}: example source is missing", target.id));
                    }
                }
                "dotnet-example" => {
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
                "dotnet-callgrind" => {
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
                "ci-backends" => {
                    validation::require_exact_values("CI cases", &target.cases, &super::ci::CASES)?;
                }
                "bundle-size" => {
                    bundle_size::validate_cases(&target.id, &target.cases)?;
                }
                _ => unreachable!("runner validated before source validation"),
            }
        }
        for experiment in &self.manual_experiments {
            registered_rust.insert(validate_manual_experiment(root, experiment)?);
        }
        validate_rust_discovery(root, &registered_rust)?;
        validate_managed_discovery(root, &managed_projects, &managed_contracts)
    }

    fn expand_set(&self, id: &str, stack: &mut Vec<String>) -> Result<Vec<String>, String> {
        if stack.iter().any(|entry| entry == id) {
            stack.push(id.to_string());
            return Err(format!("benchmark set cycle: {}", stack.join(" -> ")));
        }
        let set = self
            .sets
            .get(id)
            .ok_or_else(|| format!("unknown benchmark set '{id}'"))?;
        stack.push(id.to_string());
        let mut expanded = set.targets.clone();
        for child in &set.sets {
            expanded.extend(self.expand_set(child, stack)?);
        }
        stack.pop();
        let mut unique = BTreeSet::new();
        for target in &expanded {
            if !unique.insert(target) {
                return Err(format!(
                    "benchmark set '{id}' expands target '{target}' more than once"
                ));
            }
        }
        Ok(expanded)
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
