//! Schema for `benchmarks.toml`; unknown fields are rejected by each record.
//!
//! Target, set, case, metric, capability and fixture IDs start with a lowercase
//! ASCII letter or digit and otherwise contain only those characters, `-`, `_`
//! or `.`. References name declarations in this file. Required fields have no
//! implicit value; optional fields below state their omission behavior.

use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};
pub mod validation;
pub use validation::validate_id;
use validation::{collect_unique, validate_target};

/// Execution adapter, written in kebab-case; every target must choose one.
/// Instruction adapters accept instruction primaries and non-time auxiliary
/// metrics. Criterion/examples accept non-instruction metrics; .NET examples
/// accept time metrics only. Counter metrics must share units with a declared
/// `counter_fields` mapping. Commands accept any declared metric category.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum Runner {
    /// `cargo-criterion`: a Criterion bench emitting measurement records in test mode.
    CargoCriterion,
    /// `cargo-instructions`: a Criterion bench using fixed-work Callgrind counts.
    CargoInstructions,
    /// `cargo-callgrind`: a custom Cargo bench measured under Callgrind.
    CargoCallgrind,
    /// `cargo-counter`: a single-case Cargo bench emitting allocator counters on stdout.
    CargoCounter,
    /// `cargo-example`: a release example emitting measurement records.
    CargoExample,
    /// `dotnet-callgrind`: a published managed workload with Callgrind case markers.
    DotnetCallgrind,
    /// `dotnet-example`: a published managed workload emitting time records.
    DotnetExample,
    /// `command`: a retained source workload with explicit build and runtime argv.
    Command,
    /// `project-test`: an Acacia project test run emitting `results.json` measurements.
    ProjectTest,
}

/// Where timing qualification happens: `host` (default) or `workload`.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, Eq, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum TimingSource {
    /// Qualify quiet metrics using the local host reservation and CPU telemetry.
    #[default]
    Host,
    /// Trust workload timing context, for example a reserved remote CI worker.
    /// Requires a time metric and `cargo-example`, `dotnet-example` or `command`.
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
            Self::ProjectTest => "project-test",
        })
    }
}
pub mod cargo;
mod cases;
mod error;
mod metric;
pub use cases::{Cases, CasesError};
pub use error::{RegistryError, TargetValidationError};
pub use metric::{Direction, Meaning, Metric, MetricDefinition, MetricError, MetricTable};

/// An extra measurement that must be present even without an absolute limit.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Output {
    /// Required case ID, equal to a target case or a dot-separated descendant.
    /// A leading `.` expands the suffix under every case in the target.
    pub case: String,
    /// Required metric declared in the registry's `metrics` table.
    pub metric: Metric,
}
fn outputs<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Vec<Output>, D::Error> {
    /// Shorthand for the product of target cases and metric suffixes.
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Product {
        /// Required suffix-to-metric map; each key becomes `.<suffix>` on every case.
        metrics: BTreeMap<String, Metric>,
    }
    /// `required_outputs` accepts explicit rows or a suffix product.
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Spec {
        /// Each row supplies its own case and metric.
        Rows(Vec<Output>),
        /// Expand `metrics = { suffix = "metric-id" }` for every target case.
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

/// Value format constraint on a capability's `environment` variable.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum EnvironmentFormat {
    /// Android emulator ADB serial (`emulator-<port>`), excluding physical phones.
    AndroidEmulatorSerial,
}

impl EnvironmentFormat {
    pub fn matches(self, value: &str) -> bool {
        match self {
            Self::AndroidEmulatorSerial => value
                .strip_prefix("emulator-")
                .is_some_and(|port| !port.is_empty() && port.bytes().all(|byte| byte.is_ascii_digit())),
        }
    }
}

/// Availability requirements combined with AND; an unavailable target is recorded
/// as absent rather than silently dropped. Each omitted field adds no restriction.
#[derive(Clone, Debug, Deserialize, Serialize, Default)]
#[serde(deny_unknown_fields)]
pub struct Capability {
    /// Allowed `std::env::consts::OS` strings; empty (default) accepts every OS.
    #[serde(default)]
    pub platforms: Vec<String>,
    /// Allowed `std::env::consts::ARCH` strings; empty (default) accepts every CPU.
    #[serde(default)]
    pub architectures: Vec<String>,
    /// Environment variable that must be set; omitted by default. Its value is
    /// fingerprinted so a changed device or worker invalidates relative comparisons.
    pub environment: Option<String>,
    /// Optional value constraint on `environment`; requires `environment` to be set.
    /// Non-matching values make the target unavailable rather than failing the set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environment_format: Option<EnvironmentFormat>,
    /// Optional `acacia-dev-probe` name from
    /// [`ProbeKind::ALL`](acacia_dev_support::probe_kind::ProbeKind::ALL).
    /// Accepted names: `gpu-adapter`, `gpu-bindless-textures`, `vulkan-av1-decoder`,
    /// `apple-hardware-av1-decoder`, `audio-output-device`, `linux-network-isolation`,
    /// `packed-player-host`, `ios-device`, `linux-kde-gui`, `macos-gui`,
    /// `chrome-for-testing`, `qemu`, `oci-engine`, `kind`, `kubectl`.
    /// Omission runs no probe; probe exit 77 means unavailable.
    pub probe: Option<String>,
    /// Program-to-version-argv map; empty by default. Programs must be on PATH,
    /// and successful stdout is fingerprinted to prevent cross-version comparisons.
    #[serde(default)]
    pub tools: BTreeMap<String, Vec<String>>,
}
/// A helper built before measurement and retained alongside the workload.
/// All four fields are required and nonempty; paths expand `{exe}` to the host's
/// executable suffix so the same declaration can retain Windows binaries.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Fixture {
    /// Arguments to `acacia-dev-fixtures`, such as `["fixture", "play-child"]`.
    pub build: Vec<String>,
    /// Workspace-relative path of the built file to copy into the artifact.
    pub output: String,
    /// Filename/path within the retained artifact for the copied helper.
    pub destination: String,
    /// Workload environment variable receiving the retained helper's path.
    pub environment: String,
}
/// Schema version of the benchmark registry.
pub const BENCHMARK_MANIFEST_SCHEMA: u32 = 0;

/// Top-level registry: classification and policy live together so `bench check`
/// can verify workload discovery without running the measurements.
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct RegistryFile {
    /// Required schema version of the registry.
    schema_version: u32,
    /// Metric ID to policy definition; empty by default. Every referenced metric,
    /// including the default `instructions`, must be declared here.
    #[serde(default)]
    metrics: MetricTable,
    /// Cargo benches deliberately excluded from the runner; empty by default.
    #[serde(default)]
    manual_experiments: Vec<ManualExperiment>,
    /// Required target list, with unique target IDs and globally unique case IDs.
    targets: Vec<BenchmarkTarget>,
    /// Required list of unique public set IDs. `all` is added automatically;
    /// target memberships must name declared sets and must not name `all`.
    sets: Vec<String>,
    /// Named availability requirements referenced by targets; empty by default.
    #[serde(default)]
    capabilities: BTreeMap<String, Capability>,
    /// Named retained helper definitions referenced by targets; empty by default.
    #[serde(default)]
    fixtures: BTreeMap<String, Fixture>,
}

/// An explicit exemption from automatic benchmark coverage. Each Cargo bench
/// must have exactly one classification: registered target or manual experiment.
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ManualExperiment {
    /// Required workspace Cargo package ID.
    pub package: String,
    /// Required Cargo bench name within that package.
    pub bench: String,
    /// Required explanation containing both package and bench names; no leading
    /// or trailing whitespace or control characters, to keep exemptions specific.
    pub rationale: String,
}

/// One buildable workload and its measurement contract. IDs follow the module's
/// grammar; fields selected by a runner must agree with that runner's adapter.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BenchmarkTarget {
    /// Required unique target ID; cannot collide with a public set ID.
    pub id: String,
    /// Required public set memberships; may be empty. Membership of a set in
    /// [`DERIVED_SETS`] is derived.
    pub sets: Vec<String>,
    /// Required execution adapter; see [`Runner`] for accepted strings.
    pub runner: Runner,
    /// Workspace package name, required for Cargo runners and absent otherwise.
    pub package: Option<String>,
    /// Cargo bench name, required for Cargo runners other than `cargo-example`;
    /// absent for examples and non-Cargo runners.
    pub bench: Option<String>,
    /// Cargo example name, required only for `cargo-example`; absent otherwise.
    pub example: Option<String>,
    /// Required nonempty runtime argv for `command`; omitted for other runners.
    /// Use `{output}` for retained inputs, never `{root}`. An exact `{cases}`
    /// argument expands a parameter map to JSON.
    pub command: Option<Vec<String>>,
    /// Optional nonempty build argv for `command` only; omission copies source
    /// without a build step. `{root}` and `{output}` expand before execution.
    pub build: Option<Vec<String>>,
    /// Required repository-contained source file or directory for `command`;
    /// omitted otherwise. Only Git-tracked and nonignored untracked files are copied.
    pub source: Option<String>,
    /// Extra program-to-version-argv fingerprints; empty by default. Programs
    /// must be available on PATH, and version commands must succeed.
    #[serde(default)]
    pub tools: BTreeMap<String, Vec<String>>,
    /// Derived from Cargo target `required-features`; not a registry field.
    #[serde(skip)]
    pub features: Vec<String>,
    /// Package feature table from Cargo metadata; not a registry field.
    #[serde(skip)]
    pub package_features: BTreeMap<String, Vec<String>>,
    /// Cargo workload argv, empty by default; forbidden for non-Cargo runners.
    /// An exact `{cases}` argument encodes a case parameter map as JSON.
    #[serde(default)]
    pub args: Vec<String>,
    /// Resolved top-level metric table; not a per-target registry field.
    #[serde(skip)]
    pub metrics: MetricTable,
    /// Required workspace-relative project path for .NET runners. Omit for
    /// Cargo, which derives its manifest, and for `command`.
    pub project: Option<String>,
    /// Required `dotnet-callgrind` discovery filter, with `|`-separated class
    /// patterns (surrounding `*` allowed); omitted for every other runner.
    pub filter: Option<String>,
    /// Optional `--tag` filter for `project-test`; omitted for every other runner.
    #[serde(default)]
    pub test_tag: Option<String>,
    /// Optional `--id` filters for `project-test`; empty for every other runner.
    #[serde(default)]
    pub test_ids: Vec<String>,
    /// Canonical sample IDs to inspect and copy into preparation; empty by default.
    #[serde(default)]
    pub samples: Vec<String>,
    /// IDs from the top-level capability table, all required; empty by default.
    #[serde(default)]
    pub capabilities: Vec<String>,
    /// Nonempty case ID list or ID-to-parameter map; omission defaults to empty
    /// and fails validation. Maps require an exact `{cases}` workload argument.
    /// `cargo-counter` requires exactly one case prefix.
    #[serde(default)]
    pub cases: Cases,
    /// Extra required measurements, empty by default. Accepts [`Output`] rows
    /// or `{ metrics = { suffix = "metric-id" } }` to expand under every case.
    #[serde(default)]
    #[serde(deserialize_with = "outputs")]
    pub required_outputs: Vec<Output>,
    /// Primary metric ID, default `instructions`; it must be declared and
    /// producible by the runner. Instruction runners require instruction metrics.
    #[serde(default)]
    pub metric: Metric,
    /// Primary metric overrides keyed by declared case ID; empty by default.
    /// All cases must retain the target's instruction/non-instruction mode.
    #[serde(default)]
    pub case_metrics: BTreeMap<String, Metric>,
    /// IDs from the top-level fixture table to retain; empty by default.
    #[serde(default)]
    pub fixtures: Vec<String>,
    /// Run the Cargo workload's `prepare ROOT DESTINATION` hook before measuring;
    /// `false` by default and allowed only for Cargo runners.
    #[serde(default)]
    pub prepare: bool,
    /// Timing qualification location, default `host`; see [`TimingSource`].
    #[serde(default)]
    pub timing_source: TimingSource,
    /// Absolute limits checked on every host, including noisy runs; empty by default.
    #[serde(default)]
    pub bounds: Vec<MetricBounds>,
}

/// The sets every registry has: each target, and each target that counts
/// instructions. A target never lists them.
pub const DERIVED_SETS: [&str; 2] = ["all", "instructions"];

impl BenchmarkTarget {
    pub fn grouped(&self) -> bool {
        !self.instructions()
            && matches!(
                self.runner,
                Runner::Command
                    | Runner::CargoExample
                    | Runner::CargoCounter
                    | Runner::DotnetExample
                    | Runner::ProjectTest
            )
    }
    pub fn instructions(&self) -> bool {
        self.runner.instructions() || self.runner == Runner::Command && self.metric.instructions()
    }
}

/// A unique case/metric absolute contract. At least one bound is required;
/// bounds must be finite, nonnegative and ordered `minimum <= maximum`.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct MetricBounds {
    /// Required case ID, equal to a target case or a dot-separated descendant.
    pub case: String,
    /// Required declared metric ID supported by the runner for auxiliary output.
    pub metric: Metric,
    /// Inclusive lower bound in metric units; omitted means no lower bound.
    pub minimum: Option<f64>,
    /// Inclusive upper bound in metric units; omitted means no upper bound.
    pub maximum: Option<f64>,
}

#[derive(Debug)]
pub struct BenchmarkRegistry {
    pub cargo: cargo::CargoWorkspace,
    pub targets: BTreeMap<String, BenchmarkTarget>,
    pub metrics: MetricTable,
    pub manual_experiments: Vec<ManualExperiment>,
    sets: BTreeSet<String>,
    pub capabilities: BTreeMap<String, Capability>,
    pub fixtures: BTreeMap<String, Fixture>,
}

#[derive(Clone, Debug, Default)]
pub struct BenchmarkSelection {
    pub targets: Vec<BenchmarkTarget>,
    pub capabilities: BTreeMap<String, Capability>,
    pub fixtures: BTreeMap<String, Fixture>,
}

impl BenchmarkSelection {
    pub fn case_count(&self) -> usize {
        self.targets.iter().map(|target| target.cases.len()).sum()
    }
}

impl BenchmarkRegistry {
    pub fn load(root: &Path) -> Result<Self, RegistryError> {
        let path = root.join("benchmarks.toml");
        let text = fs::read_to_string(&path).map_err(|source| RegistryError::ReadManifest { path, source })?;
        let mut registry = Self::parse(&text)?;
        registry.cargo = if root.join("Cargo.toml").is_file() {
            cargo::CargoWorkspace::load(root)?
        } else {
            Default::default()
        };
        cargo::hydrate(root, &registry.cargo, &mut registry.targets)?;
        Ok(registry)
    }

    pub fn parse(text: &str) -> Result<Self, RegistryError> {
        let file: RegistryFile = toml::from_str(text).map_err(RegistryError::ParseManifest)?;
        if file.schema_version != BENCHMARK_MANIFEST_SCHEMA {
            return Err(RegistryError::UnsupportedSchemaVersion {
                found: file.schema_version,
                expected: BENCHMARK_MANIFEST_SCHEMA,
            });
        }
        let mut targets = collect_unique(file.targets, |target| &target.id, "target")?;
        for (name, definition) in &file.metrics {
            validate_id("metric", name.as_str())?;
            definition
                .validate()
                .map_err(|source| RegistryError::MetricDefinition {
                    metric: name.to_string(),
                    source,
                })?;
        }
        let mut counter_fields = BTreeMap::new();
        for (metric, definition) in &file.metrics {
            for field in &definition.counter_fields {
                if let Some(previous) = counter_fields.insert(field, metric) {
                    return Err(RegistryError::DuplicateCounterField {
                        field: field.clone(),
                        first: previous.to_string(),
                        second: metric.to_string(),
                    });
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
                return Err(RegistryError::CargoProjectDerived {
                    target_id: target.id.clone(),
                });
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
                    .map_err(|source| RegistryError::TargetMetric {
                        target_id: target.id.clone(),
                        source,
                    })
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
            return Err(RegistryError::DuplicateSetDeclaration);
        }
        for set in &sets {
            validate_id("set", set)?;
        }
        sets.extend(DERIVED_SETS.map(String::from));
        let registry = Self {
            cargo: Default::default(),
            targets,
            metrics: file.metrics,
            manual_experiments: file.manual_experiments,
            sets,
            capabilities: file.capabilities,
            fixtures: file.fixtures,
        };
        registry.validate()?;
        Ok(registry)
    }

    pub fn public_sets(&self) -> impl Iterator<Item = &str> {
        self.sets.iter().map(String::as_str)
    }

    pub fn select(&self, set: &str) -> Result<BenchmarkSelection, RegistryError> {
        if !self.sets.contains(set)
            && let Some(target) = self.targets.get(set)
        {
            return Ok(BenchmarkSelection {
                targets: vec![target.clone()],
                capabilities: self.capabilities.clone(),
                fixtures: self.fixtures.clone(),
            });
        }
        if !self.sets.contains(set) {
            return Err(RegistryError::UnknownSet { set: set.to_owned() });
        }
        let chosen = self.targets.values().filter(|target| match set {
            "all" => true,
            "instructions" => target.instructions(),
            _ => target.sets.iter().any(|id| id == set),
        });
        let mut targets = Vec::new();
        for target in chosen {
            targets.push(target.clone());
        }
        Ok(BenchmarkSelection {
            targets,
            capabilities: self.capabilities.clone(),
            fixtures: self.fixtures.clone(),
        })
    }

    fn validate(&self) -> Result<(), RegistryError> {
        for (id, fixture) in &self.fixtures {
            validate_id("fixture", id)?;
            if fixture.build.is_empty()
                || fixture.output.is_empty()
                || fixture.destination.is_empty()
                || fixture.environment.is_empty()
            {
                return Err(RegistryError::IncompleteFixture { id: id.clone() });
            }
        }
        for (id, capability) in &self.capabilities {
            validate_id("capability", id)?;
            if let Some(probe) = &capability.probe
                && !acacia_dev_support::probe_kind::ProbeKind::ALL
                    .iter()
                    .any(|known| known.name() == probe)
            {
                return Err(RegistryError::UnknownProbe {
                    capability: id.clone(),
                    probe: probe.clone(),
                });
            }
            if capability.environment_format.is_some() && capability.environment.is_none() {
                return Err(RegistryError::EnvironmentFormatRequiresEnvironment { capability: id.clone() });
            }
            if capability.tools.keys().any(|program| program.trim().is_empty()) {
                return Err(RegistryError::EmptyToolProgram { capability: id.clone() });
            }
        }
        let mut cases = BTreeSet::new();
        for target in self.targets.values() {
            if self.sets.contains(&target.id) {
                return Err(RegistryError::TargetConflictsWithSet {
                    target_id: target.id.clone(),
                });
            }
            for set in &target.sets {
                if !self.sets.contains(set) {
                    return Err(RegistryError::TargetUnknownSet {
                        target_id: target.id.clone(),
                        set: set.clone(),
                    });
                }
            }
            for capability in &target.capabilities {
                if !self.capabilities.contains_key(capability) {
                    return Err(RegistryError::TargetUnknownCapability {
                        target_id: target.id.clone(),
                        capability: capability.clone(),
                    });
                }
            }
            for fixture in &target.fixtures {
                if !self.fixtures.contains_key(fixture) {
                    return Err(RegistryError::TargetUnknownFixture {
                        target_id: target.id.clone(),
                        fixture: fixture.clone(),
                    });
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
                return Err(RegistryError::ManualRationale {
                    package: experiment.package.clone(),
                    bench: experiment.bench.clone(),
                });
            }
            if !experiments.insert((&experiment.package, &experiment.bench))
                || self.targets.values().any(|target| {
                    target.package.as_ref() == Some(&experiment.package)
                        && target.bench.as_ref() == Some(&experiment.bench)
                })
            {
                return Err(RegistryError::DuplicateClassification {
                    package: experiment.package.clone(),
                    bench: experiment.bench.clone(),
                });
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "tests/registry/mod.rs"]
mod tests;
