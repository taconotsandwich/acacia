use std::{fmt, io, path::PathBuf};

use super::{cargo::CargoRegistryError, cases::CasesError, metric::MetricError};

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
    InvalidTarget(String),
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
            Self::InvalidTarget(message) => f.write_str(message),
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
            | Self::DuplicateClassification { .. }
            | Self::InvalidTarget(_) => None,
        }
    }
}

impl From<CargoRegistryError> for RegistryError {
    fn from(error: CargoRegistryError) -> Self {
        Self::Cargo(error)
    }
}
