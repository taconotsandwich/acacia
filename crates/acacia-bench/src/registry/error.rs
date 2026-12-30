use std::{io, path::PathBuf};

use super::{Metric, Runner, cargo::CargoRegistryError, cases::CasesError, metric::MetricError};

/// Failure while validating an individual benchmark target's runner, cases,
/// metrics, bounds, and outputs.
#[derive(Debug, thiserror::Error)]
pub enum TargetValidationError {
    #[error("{target_id}: build/command fields require command runner")]
    CommandFieldsRequireCommandRunner { target_id: String },
    #[error("{target_id}: test_tag/test_ids fields require project-test runner")]
    ProjectTestFieldsRequireProjectTestRunner { target_id: String },
    #[error(
        "{target_id}: project-test runner requires a project directory and accepts only optional test_tag/test_ids"
    )]
    InvalidProjectTestRunner { target_id: String },
    #[error("{target_id}: {set} membership is derived")]
    DerivedSet { target_id: String, set: String },
    #[error("{target_id}: args requires a Cargo workload")]
    ArgsRequireCargoWorkload { target_id: String },
    #[error("{kind} target '{target_id}' has invalid runner fields")]
    InvalidRunnerFields { kind: &'static str, target_id: String },
    #[error(
        "{target_id}: command runner requires source and a nonempty command, \
         accepts an optional build, and runtime inputs must use {{output}}"
    )]
    InvalidCommandRunner { target_id: String },
    #[error("{target_id}: prepare hooks require a Cargo workload")]
    PrepareRequiresCargoWorkload { target_id: String },
    #[error("benchmark target '{target_id}' has no cases")]
    EmptyCases { target_id: String },
    #[error("{target_id}: metric for unknown case {case}")]
    UnknownCaseMetric { target_id: String, case: String },
    #[error("{target_id}: runner {runner} cannot produce {metric:?}")]
    UnsupportedMetric {
        target_id: String,
        runner: Runner,
        metric: Metric,
    },
    #[error("{target_id}: every case must use the same instruction collection mode")]
    MixedInstructionModes { target_id: String },
    #[error("{target_id}: cargo-counter requires one case prefix")]
    CounterRequiresSingleCase { target_id: String },
    #[error("{target_id}: timing_source = workload requires a time metric")]
    WorkloadTimingRequiresTimeMetric { target_id: String },
    #[error("{target_id}: timing_source = workload requires a measurement-protocol runner")]
    WorkloadTimingRequiresMeasurementRunner { target_id: String },
    #[error("{target_id}: unsupported required output metric {metric:?}")]
    UnsupportedRequiredOutputMetric { target_id: String, metric: Metric },
    #[error("{target_id}: invalid required output {case}")]
    InvalidRequiredOutput { target_id: String, case: String },
    #[error("{target_id}: use required_outputs for limit-less bounds")]
    LimitlessBound { target_id: String },
    #[error("{target_id}: unsupported bound metric {metric:?}")]
    UnsupportedBoundMetric { target_id: String, metric: Metric },
    #[error("{target_id}: invalid metric bounds for {case}")]
    InvalidMetricBounds { target_id: String, case: String },
    #[error("benchmark target '{target_id}' repeats case '{case}'")]
    DuplicateTargetCase { target_id: String, case: String },
}

/// Failure while loading, parsing, validating, or selecting from
/// `benchmarks.toml`.
#[derive(Debug, thiserror::Error)]
pub enum RegistryError {
    #[error("read benchmark registry {}: {source}", path.display())]
    ReadManifest {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("parse benchmarks.toml: {0}")]
    ParseManifest(#[source] toml::de::Error),
    #[error("benchmark registry: unsupported version {found}; expected {expected}")]
    UnsupportedSchemaVersion { found: u32, expected: u32 },
    #[error("{0}")]
    Cargo(#[from] CargoRegistryError),
    #[error("invalid benchmark {kind} id '{value}'")]
    InvalidId { kind: String, value: String },
    #[error("duplicate benchmark {kind} '{id}'")]
    DuplicateEntry { kind: String, id: String },
    #[error("metric {metric}: {source}")]
    MetricDefinition {
        metric: String,
        #[source]
        source: MetricError,
    },
    #[error("counter field {field} is mapped by both metrics {first} and {second}")]
    DuplicateCounterField {
        field: String,
        first: String,
        second: String,
    },
    #[error("{target_id}: Cargo project is derived from its package manifest; remove project")]
    CargoProjectDerived { target_id: String },
    #[error("{target_id}: {source}")]
    TargetMetric {
        target_id: String,
        #[source]
        source: MetricError,
    },
    #[error("duplicate set declaration")]
    DuplicateSetDeclaration,
    #[error("unknown benchmark set '{set}'")]
    UnknownSet { set: String },
    #[error("fixture {id}: build, output, destination and environment are required")]
    IncompleteFixture { id: String },
    #[error("capability {capability}: unknown probe {probe}")]
    UnknownProbe { capability: String, probe: String },
    #[error("capability {capability}: environment_format requires environment")]
    EnvironmentFormatRequiresEnvironment { capability: String },
    #[error("capability {capability}: empty tool program")]
    EmptyToolProgram { capability: String },
    #[error("target '{target_id}' conflicts with a set id")]
    TargetConflictsWithSet { target_id: String },
    #[error("{target_id}: unknown set {set}")]
    TargetUnknownSet { target_id: String, set: String },
    #[error("{target_id}: unknown capability {capability}")]
    TargetUnknownCapability { target_id: String, capability: String },
    #[error("{target_id}: unknown fixture {fixture}")]
    TargetUnknownFixture { target_id: String, fixture: String },
    #[error("{target_id}: {source}")]
    TargetCases {
        target_id: String,
        #[source]
        source: CasesError,
    },
    #[error("benchmark case '{case}' is owned more than once")]
    DuplicateCaseOwnership { case: String },
    #[error("manual benchmark '{package}:{bench}' requires a subject-specific rationale")]
    ManualRationale { package: String, bench: String },
    #[error("benchmark '{package}:{bench}' must have exactly one classification")]
    DuplicateClassification { package: String, bench: String },
    #[error("{0}")]
    InvalidTarget(#[from] TargetValidationError),
}
