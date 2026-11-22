use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};
pub mod validation;
pub use validation::validate_id;
use validation::{collect_unique, validate_target};

#[derive(Clone, Copy, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum Runner {
    CargoCriterion,
    CargoInstructions,
    CargoCallgrind,
    CargoCounter,
    CargoExample,
    DotnetCallgrind,
    DotnetExample,
    Command,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, Eq, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum TimingSource {
    #[default]
    Host,
    Workload,
}

impl Runner {
    pub fn instructions(self) -> bool {
        matches!(
            self,
            Self::CargoInstructions | Self::CargoCallgrind | Self::DotnetCallgrind
        )
    }
}
impl std::fmt::Display for Runner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::CargoCriterion => "cargo-criterion",
            Self::CargoInstructions => "cargo-instructions",
            Self::CargoCallgrind => "cargo-callgrind",
            Self::CargoCounter => "cargo-counter",
            Self::CargoExample => "cargo-example",
            Self::DotnetCallgrind => "dotnet-callgrind",
            Self::DotnetExample => "dotnet-example",
            Self::Command => "command",
        })
    }
}
pub mod cargo;
mod cases;
mod metric;
pub use cases::Cases;
pub use metric::{Direction, Meaning, Metric, MetricDefinition, MetricTable};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Output {
    pub case: String,
    pub metric: Metric,
}
fn outputs<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Vec<Output>, D::Error> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Product {
        metrics: BTreeMap<String, Metric>,
    }
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Spec {
        Rows(Vec<Output>),
        Product(Product),
    }
    Ok(match Spec::deserialize(deserializer)? {
        Spec::Rows(rows) => rows,
        Spec::Product(product) => product
            .metrics
            .into_iter()
            .map(|(suffix, metric)| Output {
                case: format!(".{suffix}"),
                metric,
            })
            .collect(),
    })
}

#[derive(Clone, Debug, Deserialize, Serialize, Default)]
#[serde(deny_unknown_fields)]
pub struct Capability {
    #[serde(default)]
    pub platforms: Vec<String>,
    #[serde(default)]
    pub architectures: Vec<String>,
    pub environment: Option<String>,
    pub probe: Option<String>,
    #[serde(default)]
    pub tools: BTreeMap<String, Vec<String>>,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Fixture {
    pub build: Vec<String>,
    pub output: String,
    pub destination: String,
    pub environment: String,
}
const BENCHMARK_MANIFEST_SCHEMA_V1: u32 = 1;

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct RegistryFile {
    schema_version: u32,
    #[serde(default)]
    metrics: MetricTable,
    #[serde(default)]
    manual_experiments: Vec<ManualExperiment>,
    targets: Vec<BenchmarkTarget>,
    sets: Vec<String>,
    #[serde(default)]
    capabilities: BTreeMap<String, Capability>,
    #[serde(default)]
    fixtures: BTreeMap<String, Fixture>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ManualExperiment {
    pub package: String,
    pub bench: String,
    pub rationale: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BenchmarkTarget {
    pub id: String,
    pub sets: Vec<String>,
    pub runner: Runner,
    pub package: Option<String>,
    pub bench: Option<String>,
    pub example: Option<String>,
    pub command: Option<Vec<String>>,
    pub build: Option<Vec<String>>,
    pub source: Option<String>,
    #[serde(default)]
    pub tools: BTreeMap<String, Vec<String>>,
    #[serde(skip)]
    pub features: Vec<String>,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(skip)]
    pub metrics: MetricTable,
    pub project: Option<String>,
    pub filter: Option<String>,
    #[serde(default)]
    pub samples: Vec<String>,
    #[serde(default)]
    pub capabilities: Vec<String>,
    #[serde(default)]
    pub cases: Cases,
    #[serde(default)]
    #[serde(deserialize_with = "outputs")]
    pub required_outputs: Vec<Output>,
    #[serde(default)]
    pub metric: Metric,
    #[serde(default)]
    pub case_metrics: BTreeMap<String, Metric>,
    #[serde(default)]
    pub fixtures: Vec<String>,
    #[serde(default)]
    pub prepare: bool,
    #[serde(default)]
    pub timing_source: TimingSource,
    #[serde(default)]
    pub quiet: bool,
    #[serde(default)]
    pub bounds: Vec<MetricBounds>,
}

impl BenchmarkTarget {
    pub fn grouped(&self) -> bool {
        !self.instructions()
            && matches!(
                self.runner,
                Runner::Command
                    | Runner::CargoExample
                    | Runner::CargoCounter
                    | Runner::DotnetExample
            )
    }
    pub fn instructions(&self) -> bool {
        self.runner.instructions() || self.runner == Runner::Command && self.metric.instructions()
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct MetricBounds {
    pub case: String,
    pub metric: Metric,
    pub minimum: Option<f64>,
    pub maximum: Option<f64>,
}

#[derive(Debug)]
pub struct BenchmarkRegistry {
    pub cargo: cargo::CargoWorkspace,
    pub targets: BTreeMap<String, BenchmarkTarget>,
    pub metrics: MetricTable,
    pub manual_experiments: Vec<ManualExperiment>,
    sets: BTreeSet<String>,
    set_order: Vec<String>,
    pub capabilities: BTreeMap<String, Capability>,
    pub fixtures: BTreeMap<String, Fixture>,
}

#[derive(Clone, Debug, Default)]
pub struct BenchmarkSelection {
    pub targets: Vec<BenchmarkTarget>,
    pub samples: Vec<String>,
    pub capabilities: BTreeMap<String, Capability>,
    pub fixtures: BTreeMap<String, Fixture>,
}

impl BenchmarkSelection {
    pub fn case_count(&self) -> usize {
        self.targets.iter().map(|target| target.cases.len()).sum()
    }
}

impl BenchmarkRegistry {
    pub fn load(root: &Path) -> Result<Self, String> {
        let path = root.join("benchmarks.toml");
        let text = fs::read_to_string(&path)
            .map_err(|err| format!("read benchmark registry {}: {err}", path.display()))?;
        let mut registry = Self::parse(&text)?;
        registry.cargo = if root.join("Cargo.toml").is_file() {
            cargo::CargoWorkspace::load(root)?
        } else {
            Default::default()
        };
        cargo::hydrate(root, &registry.cargo, &mut registry.targets)?;
        Ok(registry)
    }

    pub fn parse(text: &str) -> Result<Self, String> {
        let file: RegistryFile =
            toml::from_str(text).map_err(|err| format!("parse benchmarks.toml: {err}"))?;
        if file.schema_version != BENCHMARK_MANIFEST_SCHEMA_V1 {
            return Err(format!(
                "benchmark registry: unsupported version {}; expected {BENCHMARK_MANIFEST_SCHEMA_V1}",
                file.schema_version
            ));
        }
        let mut targets = collect_unique(file.targets, |target| &target.id, "target")?;
        for (name, definition) in &file.metrics {
            validate_id("metric", name.as_str())?;
            definition
                .validate()
                .map_err(|error| format!("metric {name}: {error}"))?;
        }
        let mut counter_fields = BTreeMap::new();
        for (metric, definition) in &file.metrics {
            for field in &definition.counter_fields {
                if let Some(previous) = counter_fields.insert(field, metric) {
                    return Err(format!(
                        "counter field {field} is mapped by both metrics {previous} and {metric}"
                    ));
                }
            }
        }
        for target in targets.values_mut() {
            if target.project.is_some()
                && matches!(
                    target.runner,
                    Runner::CargoCriterion
                        | Runner::CargoInstructions
                        | Runner::CargoCallgrind
                        | Runner::CargoCounter
                        | Runner::CargoExample
                )
            {
                return Err(format!(
                    "{}: Cargo project is derived from its package manifest; remove project",
                    target.id
                ));
            }
            target.required_outputs = target
                .required_outputs
                .iter()
                .flat_map(|output| {
                    if let Some(suffix) = output.case.strip_prefix('.') {
                        target
                            .cases
                            .iter()
                            .map(|case| Output {
                                case: format!("{case}.{suffix}"),
                                metric: output.metric.clone(),
                            })
                            .collect()
                    } else {
                        vec![output.clone()]
                    }
                })
                .collect();
            target.metrics = file.metrics.clone();
            let resolve = |metric: &Metric| {
                metric
                    .resolve(&file.metrics)
                    .map_err(|error| format!("{}: {error}", target.id))
            };
            target.metric = resolve(&target.metric)?;
            for metric in target.case_metrics.values_mut() {
                *metric = resolve(metric)?;
            }
            for bound in &mut target.bounds {
                bound.metric = resolve(&bound.metric)?;
            }
            for output in &mut target.required_outputs {
                output.metric = resolve(&output.metric)?;
            }
        }
        let mut sets = file.sets.iter().cloned().collect::<BTreeSet<_>>();
        if sets.len() != file.sets.len() {
            return Err("duplicate set declaration".into());
        }
        for set in &sets {
            validate_id("set", set)?;
        }
        sets.insert("all".into());
        let set_order = sets.iter().cloned().collect();
        let registry = Self {
            cargo: Default::default(),
            targets,
            metrics: file.metrics,
            manual_experiments: file.manual_experiments,
            sets,
            set_order,
            capabilities: file.capabilities,
            fixtures: file.fixtures,
        };
        registry.validate()?;
        Ok(registry)
    }

    pub fn public_sets(&self) -> impl Iterator<Item = &str> {
        self.set_order.iter().map(String::as_str)
    }

    pub fn select(&self, set: &str) -> Result<BenchmarkSelection, String> {
        if !self.sets.contains(set)
            && let Some(target) = self.targets.get(set)
        {
            return Ok(BenchmarkSelection {
                targets: vec![target.clone()],
                samples: target.samples.clone(),
                capabilities: self.capabilities.clone(),
                fixtures: self.fixtures.clone(),
            });
        }
        if !self.sets.contains(set) {
            return Err(format!("unknown benchmark set '{set}'"));
        }
        let chosen = self
            .targets
            .values()
            .filter(|target| set == "all" || target.sets.iter().any(|id| id == set));
        let mut targets = Vec::new();
        let mut samples = BTreeSet::new();
        for target in chosen {
            samples.extend(target.samples.iter().cloned());
            targets.push(target.clone());
        }
        Ok(BenchmarkSelection {
            targets,
            samples: samples.into_iter().collect(),
            capabilities: self.capabilities.clone(),
            fixtures: self.fixtures.clone(),
        })
    }

    fn validate(&self) -> Result<(), String> {
        for (id, fixture) in &self.fixtures {
            validate_id("fixture", id)?;
            if fixture.build.is_empty()
                || fixture.output.is_empty()
                || fixture.destination.is_empty()
                || fixture.environment.is_empty()
            {
                return Err(format!(
                    "fixture {id}: build, output, destination and environment are required"
                ));
            }
        }
        for (id, capability) in &self.capabilities {
            validate_id("capability", id)?;
            if let Some(probe) = &capability.probe
                && !acacia_dev_support::probe_kind::ProbeKind::ALL
                    .iter()
                    .any(|known| known.name() == probe)
            {
                return Err(format!("capability {id}: unknown probe {probe}"));
            }
            if capability
                .tools
                .keys()
                .any(|program| program.trim().is_empty())
            {
                return Err(format!("capability {id}: empty tool program"));
            }
        }
        let mut cases = BTreeSet::new();
        for target in self.targets.values() {
            if self.sets.contains(&target.id) {
                return Err(format!("target '{}' conflicts with a set id", target.id));
            }
            for set in &target.sets {
                if !self.sets.contains(set) {
                    return Err(format!("{}: unknown set {set}", target.id));
                }
            }
            for capability in &target.capabilities {
                if !self.capabilities.contains_key(capability) {
                    return Err(format!("{}: unknown capability {capability}", target.id));
                }
            }
            for fixture in &target.fixtures {
                if !self.fixtures.contains_key(fixture) {
                    return Err(format!("{}: unknown fixture {fixture}", target.id));
                }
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
}
