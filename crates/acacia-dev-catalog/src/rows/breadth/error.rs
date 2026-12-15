use std::{fmt, num::ParseIntError};

use acacia_dev_support::cargo_target::CargoTestTarget;

use crate::cargo_selection::ExecutingTarget;

/// Failure while parsing or validating the breadth test policy and row layout.
#[derive(Debug)]
pub enum BreadthPolicyError {
    MissingTrailingNewline,
    InvalidHeader,
    MalformedLine {
        line: usize,
    },
    FieldCount {
        line: usize,
    },
    InvalidPackage {
        line: usize,
        package: String,
    },
    InvalidTimeout {
        line: usize,
        value: String,
        source: ParseIntError,
    },
    TimeoutOutOfRange {
        line: usize,
    },
    UnknownKind {
        line: usize,
        kind: String,
    },
    InvalidStepId {
        line: usize,
        step_id: String,
    },
    InvalidDisplayName {
        line: usize,
    },
    ExpectedDerivedMarker {
        line: usize,
        field: &'static str,
    },
    NoncanonicalCargoArgs {
        line: usize,
    },
    PackageSelectionCount {
        line: usize,
        package: String,
    },
    MissingExplicitTargets {
        line: usize,
    },
    UnsortedTargets {
        line: usize,
    },
    InvalidTarget {
        line: usize,
        value: String,
    },
    InvalidTargetName {
        line: usize,
        name: String,
    },
    UnknownTargetKind {
        line: usize,
        kind: String,
    },
    UnknownFixture {
        line: usize,
        fixture: String,
    },
    UnknownCapability {
        line: usize,
        capability: String,
    },
    StepPackageAbsent {
        step_id: String,
        package: String,
    },
    StepPackageNotBreadth {
        step_id: String,
        package: String,
    },
    StepPrefixMismatch {
        step_id: String,
        package: String,
    },
    DuplicateStepId {
        step_id: String,
    },
    DefaultPackageAbsent {
        package: String,
    },
    DefaultPackageNotBreadth {
        package: String,
    },
    DuplicateDefaultRow {
        package: String,
    },
    InvalidFixtureOwner {
        package: String,
    },
    BreadthPackageAbsent {
        package: String,
    },
    WidePolicyNotWholePackage {
        package: String,
    },
    WidePolicyUnsupportedTarget {
        package: String,
        target_kind: String,
        target_name: String,
    },
    WidePolicyNoTargets {
        package: String,
    },
    InvalidStepPrefix {
        step_id: String,
    },
    InconsistentStepGroup {
        step_id: String,
    },
    DuplicateOrUnsortedGroupTargets {
        step_id: String,
    },
    DuplicateBuiltStepIds,
    UnknownWaitStep {
        row_id: String,
        wait_step: String,
    },
    RowHasNoSuites,
    MissingInventoryTarget {
        package: String,
        target: ExecutingTarget,
    },
    MetadataOmitsPackage {
        package: String,
    },
    MetadataOmitsTarget {
        package: String,
        target: ExecutingTarget,
    },
    ExclusionRemovesUncoveredCase {
        row_id: String,
        case_name: String,
        target: ExecutingTarget,
    },
    NamedCargoTests(Vec<String>),
    ExcludeConflictsWithSubstringFilters,
    NonLibtestPartition,
    PrefilteredPartition {
        row_id: String,
    },
    MissingPartitionTarget {
        target: ExecutingTarget,
    },
    PrefixExceedsArgumentBudget {
        row_id: String,
        suffix: String,
    },
    TestNameExceedsArgumentBudget {
        row_id: String,
        suffix: String,
    },
    SelectionExceedsArgumentBudget {
        row_id: String,
        suffix: String,
    },
    MetadataOmitsSourceTarget {
        package: String,
        target: CargoTestTarget,
    },
    StaleRowsWithoutTests(Vec<String>),
}

impl fmt::Display for BreadthPolicyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingTrailingNewline => f.write_str("breadth policy must end with one newline"),
            Self::InvalidHeader => f.write_str("breadth policy must start with the exact schema header"),
            Self::MalformedLine { line } => {
                write!(
                    f,
                    "breadth policy line {line} must be nonempty with no surrounding whitespace"
                )
            }
            Self::FieldCount { line } => {
                write!(
                    f,
                    "breadth policy line {line} must contain exactly 9 tab-separated fields"
                )
            }
            Self::InvalidPackage { line, package } => {
                write!(f, "breadth policy line {line} has invalid package `{package}`")
            }
            Self::InvalidTimeout { line, value, .. } => {
                write!(f, "breadth policy line {line} has invalid timeout `{value}`")
            }
            Self::TimeoutOutOfRange { line } => {
                write!(
                    f,
                    "breadth policy line {line} timeout must be between 30 and 1800 seconds"
                )
            }
            Self::UnknownKind { line, kind } => write!(f, "breadth policy line {line} has unknown kind `{kind}`"),
            Self::InvalidStepId { line, step_id } => {
                write!(f, "breadth policy line {line} has invalid step ID `{step_id}`")
            }
            Self::InvalidDisplayName { line } => write!(f, "breadth policy line {line} has invalid display name"),
            Self::ExpectedDerivedMarker { line, field } => {
                write!(f, "breadth policy line {line} {field} must be derived")
            }
            Self::NoncanonicalCargoArgs { line } => {
                write!(f, "breadth policy line {line} has noncanonical Cargo arguments")
            }
            Self::PackageSelectionCount { line, package } => {
                write!(
                    f,
                    "breadth policy line {line} must select package `{package}` exactly once"
                )
            }
            Self::MissingExplicitTargets { line } => {
                write!(f, "breadth policy line {line} explicit targets must be declared")
            }
            Self::UnsortedTargets { line } => {
                write!(
                    f,
                    "breadth policy line {line} targets must be strictly sorted and unique"
                )
            }
            Self::InvalidTarget { line, value } => {
                write!(f, "breadth policy line {line} has invalid target `{value}`")
            }
            Self::InvalidTargetName { line, name } => {
                write!(f, "breadth policy line {line} has invalid target name `{name}`")
            }
            Self::UnknownTargetKind { line, kind } => {
                write!(f, "breadth policy line {line} has unknown target kind `{kind}`")
            }
            Self::UnknownFixture { line, fixture } => {
                write!(f, "breadth policy line {line} has unknown fixture `{fixture}`")
            }
            Self::UnknownCapability { line, capability } => {
                write!(f, "breadth policy line {line} has unknown capability `{capability}`")
            }
            Self::StepPackageAbsent { step_id, package } => write!(
                f,
                "breadth policy step `{step_id}` names package `{package}` absent from Cargo metadata"
            ),
            Self::StepPackageNotBreadth { step_id, package } => write!(
                f,
                "breadth policy step `{step_id}` names `{package}`, \
                 which is a named-step or excluded package, not a breadth package"
            ),
            Self::StepPrefixMismatch { step_id, package } => {
                write!(f, "breadth policy step `{step_id}` does not match package `{package}`")
            }
            Self::DuplicateStepId { step_id } => write!(f, "breadth policy has duplicate step ID `{step_id}`"),
            Self::DefaultPackageAbsent { package } => {
                write!(
                    f,
                    "breadth default policy names package `{package}` absent from Cargo metadata"
                )
            }
            Self::DefaultPackageNotBreadth { package } => write!(
                f,
                "breadth default policy package `{package}` is a named-step or excluded package, not a breadth package"
            ),
            Self::DuplicateDefaultRow { package } => {
                write!(f, "breadth policy has duplicate default row for `{package}`")
            }
            Self::InvalidFixtureOwner { package } => {
                write!(f, "breadth policy assigns an invalid fixture to `{package}`")
            }
            Self::BreadthPackageAbsent { package } => {
                write!(f, "breadth package `{package}` is absent from Cargo metadata")
            }
            Self::WidePolicyNotWholePackage { package } => {
                write!(f, "breadth wide policy for `{package}` must select the whole package")
            }
            Self::WidePolicyUnsupportedTarget {
                package,
                target_kind,
                target_name,
            } => write!(
                f,
                "breadth wide policy for `{package}` selects unsupported {target_kind} target `{target_name}`"
            ),
            Self::WidePolicyNoTargets { package } => {
                write!(f, "breadth wide policy for `{package}` selects no libtest targets")
            }
            Self::InvalidStepPrefix { step_id } => write!(f, "invalid breadth step ID `{step_id}`"),
            Self::InconsistentStepGroup { step_id } => {
                write!(f, "breadth step `{step_id}` has inconsistent command fields")
            }
            Self::DuplicateOrUnsortedGroupTargets { step_id } => {
                write!(f, "breadth step `{step_id}` has duplicate or unsorted targets")
            }
            Self::DuplicateBuiltStepIds => f.write_str("breadth policy produced duplicate step IDs"),
            Self::UnknownWaitStep { row_id, wait_step } => {
                write!(f, "breadth row `{row_id}` waits for unknown step `{wait_step}`")
            }
            Self::RowHasNoSuites => f.write_str("breadth row has no suites"),
            Self::MissingInventoryTarget { package, target } => {
                write!(f, "breadth target {target:?} is absent from {package}")
            }
            Self::MetadataOmitsPackage { package } => {
                write!(f, "Cargo metadata omits breadth package {package}")
            }
            Self::MetadataOmitsTarget { package, target } => {
                write!(f, "Cargo metadata omits breadth target {package}/{target:?}")
            }
            Self::ExclusionRemovesUncoveredCase {
                row_id,
                case_name,
                target,
            } => write!(
                f,
                "{row_id}: exact GPU exclusion {case_name} could remove an uncovered case in {target:?}"
            ),
            Self::NamedCargoTests(errors) => f.write_str(&errors.join("\n")),
            Self::ExcludeConflictsWithSubstringFilters => {
                f.write_str("breadth exact exclusions cannot change existing substring filters")
            }
            Self::NonLibtestPartition => f.write_str("only libtest rows can partition their tests"),
            Self::PrefilteredPartition { row_id } => {
                write!(f, "{row_id}: cannot partition a prefiltered breadth command")
            }
            Self::MissingPartitionTarget { target } => write!(f, "missing breadth target {target:?}"),
            Self::PrefixExceedsArgumentBudget { row_id, suffix } => {
                write!(f, "{row_id}: {suffix} command prefix exceeds the argument budget")
            }
            Self::TestNameExceedsArgumentBudget { row_id, suffix } => {
                write!(f, "{row_id}: {suffix} test name exceeds the argument budget")
            }
            Self::SelectionExceedsArgumentBudget { row_id, suffix } => {
                write!(f, "{row_id}: {suffix} selection still exceeds the argument budget")
            }
            Self::MetadataOmitsSourceTarget { package, target } => {
                let target_label = match target {
                    CargoTestTarget::Lib => "library".to_owned(),
                    CargoTestTarget::Bin(name) => format!("binary `{name}`"),
                    CargoTestTarget::IntegrationTest(name) => format!("integration test `{name}`"),
                    CargoTestTarget::DocTests(name) => format!("doctests of `{name}`"),
                };
                write!(f, "Cargo metadata omits {package}'s {target_label}")
            }
            Self::StaleRowsWithoutTests(stale) => write!(
                f,
                "ROWS_WITHOUT_TESTS (crates/acacia-dev-catalog/src/rows/breadth/without_tests.rs) keeps the zero-test \
                 guard from rows it must judge; take each off the list:\n  {}",
                stale.join("\n  ")
            ),
        }
    }
}

impl std::error::Error for BreadthPolicyError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::InvalidTimeout { source, .. } => Some(source),
            _ => None,
        }
    }
}
