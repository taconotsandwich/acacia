use std::{fmt, io, path::PathBuf};

use super::{Metric, Runner, cargo::CargoRegistryError, cases::CasesError, metric::MetricError};

/// Failure while validating an individual benchmark target's runner, cases,
/// metrics, bounds, and outputs.
#[derive(Debug)]
pub enum TargetValidationError {
    CommandFieldsRequireCommandRunner {
        target_id: String,
    },
    DerivedAllSet {
        target_id: String,
    },
    ArgsRequireCargoWorkload {
        target_id: String,
    },
    InvalidRunnerFields {
        kind: &'static str,
        target_id: String,
    },
    InvalidCommandRunner {
        target_id: String,
    },
    PrepareRequiresCargoWorkload {
        target_id: String,
    },
    EmptyCases {
        target_id: String,
    },
    UnknownCaseMetric {
        target_id: String,
        case: String,
    },
    UnsupportedMetric {
        target_id: String,
        runner: Runner,
        metric: Metric,
    },
    MixedInstructionModes {
        target_id: String,
    },
    CounterRequiresSingleCase {
        target_id: String,
    },
    WorkloadTimingRequiresTimeMetric {
        target_id: String,
    },
    WorkloadTimingRequiresMeasurementRunner {
        target_id: String,
    },
    UnsupportedRequiredOutputMetric {
        target_id: String,
        metric: Metric,
    },
    InvalidRequiredOutput {
        target_id: String,
        case: String,
    },
    LimitlessBound {
        target_id: String,
    },
    UnsupportedBoundMetric {
        target_id: String,
        metric: Metric,
    },
    InvalidMetricBounds {
        target_id: String,
        case: String,
    },
    DuplicateTargetCase {
        target_id: String,
        case: String,
    },
}

impl fmt::Display for TargetValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CommandFieldsRequireCommandRunner { target_id } => {
                write!(f, "{target_id}: build/command fields require command runner")
            }
            Self::DerivedAllSet { target_id } => write!(f, "{target_id}: all membership is derived"),
            Self::ArgsRequireCargoWorkload { target_id } => {
                write!(f, "{target_id}: args requires a Cargo workload")
            }
            Self::InvalidRunnerFields { kind, target_id } => {
                write!(f, "{kind} target '{target_id}' has invalid runner fields")
            }
            Self::InvalidCommandRunner { target_id } => write!(
                f,
                "{target_id}: command runner requires source and a nonempty command, \
                 accepts an optional build, and runtime inputs must use {{output}}"
            ),
            Self::PrepareRequiresCargoWorkload { target_id } => {
                write!(f, "{target_id}: prepare hooks require a Cargo workload")
            }
            Self::EmptyCases { target_id } => write!(f, "benchmark target '{target_id}' has no cases"),
            Self::UnknownCaseMetric { target_id, case } => write!(f, "{target_id}: metric for unknown case {case}"),
            Self::UnsupportedMetric {
                target_id,
                runner,
                metric,
            } => write!(f, "{target_id}: runner {runner} cannot produce {metric:?}"),
            Self::MixedInstructionModes { target_id } => {
                write!(
                    f,
                    "{target_id}: every case must use the same instruction collection mode"
                )
            }
            Self::CounterRequiresSingleCase { target_id } => {
                write!(f, "{target_id}: cargo-counter requires one case prefix")
            }
            Self::WorkloadTimingRequiresTimeMetric { target_id } => {
                write!(f, "{target_id}: timing_source = workload requires a time metric")
            }
            Self::WorkloadTimingRequiresMeasurementRunner { target_id } => {
                write!(
                    f,
                    "{target_id}: timing_source = workload requires a measurement-protocol runner"
                )
            }
            Self::UnsupportedRequiredOutputMetric { target_id, metric } => {
                write!(f, "{target_id}: unsupported required output metric {metric:?}")
            }
            Self::InvalidRequiredOutput { target_id, case } => {
                write!(f, "{target_id}: invalid required output {case}")
            }
            Self::LimitlessBound { target_id } => {
                write!(f, "{target_id}: use required_outputs for limit-less bounds")
            }
            Self::UnsupportedBoundMetric { target_id, metric } => {
                write!(f, "{target_id}: unsupported bound metric {metric:?}")
            }
            Self::InvalidMetricBounds { target_id, case } => {
                write!(f, "{target_id}: invalid metric bounds for {case}")
            }
            Self::DuplicateTargetCase { target_id, case } => {
                write!(f, "benchmark target '{target_id}' repeats case '{case}'")
            }
        }
    }
}

impl std::error::Error for TargetValidationError {}

/// Failure while loading, parsing, validating, or selecting from
/// `benchmarks.toml`.
#[derive(Debug)]
pub enum RegistryError {
    ReadManifest {
        path: PathBuf,
        source: io::Error,
    },
    ParseManifest(toml::de::Error),
    UnsupportedSchemaVersion {
        found: u32,
        expected: u32,
    },
    Cargo(CargoRegistryError),
    InvalidId {
        kind: String,
        value: String,
    },
    DuplicateEntry {
        kind: String,
        id: String,
    },
    MetricDefinition {
        metric: String,
        source: MetricError,
    },
    DuplicateCounterField {
        field: String,
        first: String,
        second: String,
    },
    CargoProjectDerived {
        target_id: String,
    },
    TargetMetric {
        target_id: String,
        source: MetricError,
    },
    DuplicateSetDeclaration,
    UnknownSet {
        set: String,
    },
    IncompleteFixture {
        id: String,
    },
    UnknownProbe {
        capability: String,
        probe: String,
    },
    EmptyToolProgram {
        capability: String,
    },
    TargetConflictsWithSet {
        target_id: String,
    },
    TargetUnknownSet {
        target_id: String,
        set: String,
    },
    TargetUnknownCapability {
        target_id: String,
        capability: String,
    },
    TargetUnknownFixture {
        target_id: String,
        fixture: String,
    },
    TargetCases {
        target_id: String,
        source: CasesError,
    },
    DuplicateCaseOwnership {
        case: String,
    },
    ManualRationale {
        package: String,
        bench: String,
    },
    DuplicateClassification {
        package: String,
        bench: String,
    },
    InvalidTarget(TargetValidationError),
}

impl fmt::Display for RegistryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ReadManifest { path, source } => {
                write!(f, "read benchmark registry {}: {source}", path.display())
            }
            Self::ParseManifest(error) => write!(f, "parse benchmarks.toml: {error}"),
            Self::UnsupportedSchemaVersion { found, expected } => {
                write!(
                    f,
                    "benchmark registry: unsupported version {found}; expected {expected}"
                )
            }
            Self::Cargo(error) => error.fmt(f),
            Self::InvalidId { kind, value } => write!(f, "invalid benchmark {kind} id '{value}'"),
            Self::DuplicateEntry { kind, id } => write!(f, "duplicate benchmark {kind} '{id}'"),
            Self::MetricDefinition { metric, source } => write!(f, "metric {metric}: {source}"),
            Self::DuplicateCounterField { field, first, second } => {
                write!(
                    f,
                    "counter field {field} is mapped by both metrics {first} and {second}"
                )
            }
            Self::CargoProjectDerived { target_id } => {
                write!(
                    f,
                    "{target_id}: Cargo project is derived from its package manifest; remove project"
                )
            }
            Self::TargetMetric { target_id, source } => write!(f, "{target_id}: {source}"),
            Self::DuplicateSetDeclaration => f.write_str("duplicate set declaration"),
            Self::UnknownSet { set } => write!(f, "unknown benchmark set '{set}'"),
            Self::IncompleteFixture { id } => {
                write!(
                    f,
                    "fixture {id}: build, output, destination and environment are required"
                )
            }
            Self::UnknownProbe { capability, probe } => write!(f, "capability {capability}: unknown probe {probe}"),
            Self::EmptyToolProgram { capability } => write!(f, "capability {capability}: empty tool program"),
            Self::TargetConflictsWithSet { target_id } => {
                write!(f, "target '{target_id}' conflicts with a set id")
            }
            Self::TargetUnknownSet { target_id, set } => write!(f, "{target_id}: unknown set {set}"),
            Self::TargetUnknownCapability { target_id, capability } => {
                write!(f, "{target_id}: unknown capability {capability}")
            }
            Self::TargetUnknownFixture { target_id, fixture } => {
                write!(f, "{target_id}: unknown fixture {fixture}")
            }
            Self::TargetCases { target_id, source } => write!(f, "{target_id}: {source}"),
            Self::DuplicateCaseOwnership { case } => {
                write!(f, "benchmark case '{case}' is owned more than once")
            }
            Self::ManualRationale { package, bench } => write!(
                f,
                "manual benchmark '{package}:{bench}' requires a subject-specific rationale"
            ),
            Self::DuplicateClassification { package, bench } => {
                write!(f, "benchmark '{package}:{bench}' must have exactly one classification")
            }
            Self::InvalidTarget(source) => source.fmt(f),
        }
    }
}

impl std::error::Error for RegistryError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::ReadManifest { source, .. } => Some(source),
            Self::ParseManifest(error) => Some(error),
            Self::Cargo(error) => Some(error),
            Self::MetricDefinition { source, .. } | Self::TargetMetric { source, .. } => Some(source),
            Self::TargetCases { source, .. } => Some(source),
            Self::InvalidTarget(source) => Some(source),
            Self::UnsupportedSchemaVersion { .. }
            | Self::InvalidId { .. }
            | Self::DuplicateEntry { .. }
            | Self::DuplicateCounterField { .. }
            | Self::CargoProjectDerived { .. }
            | Self::DuplicateSetDeclaration
            | Self::UnknownSet { .. }
            | Self::IncompleteFixture { .. }
            | Self::UnknownProbe { .. }
            | Self::EmptyToolProgram { .. }
            | Self::TargetConflictsWithSet { .. }
            | Self::TargetUnknownSet { .. }
            | Self::TargetUnknownCapability { .. }
            | Self::TargetUnknownFixture { .. }
            | Self::DuplicateCaseOwnership { .. }
            | Self::ManualRationale { .. }
            | Self::DuplicateClassification { .. } => None,
        }
    }
}

impl From<CargoRegistryError> for RegistryError {
    fn from(error: CargoRegistryError) -> Self {
        Self::Cargo(error)
    }
}

impl From<TargetValidationError> for RegistryError {
    fn from(error: TargetValidationError) -> Self {
        Self::InvalidTarget(error)
    }
}
