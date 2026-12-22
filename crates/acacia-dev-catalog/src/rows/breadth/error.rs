use std::num::ParseIntError;

use acacia_dev_support::cargo_target::CargoTestTarget;

use crate::cargo_selection::ExecutingTarget;

/// Failure while parsing or validating the breadth test policy and row layout.
#[derive(Debug, thiserror::Error)]
pub enum BreadthPolicyError {
    #[error("breadth policy must end with one newline")]
    MissingTrailingNewline,
    #[error("breadth policy must start with the exact schema header")]
    InvalidHeader,
    #[error("breadth policy line {line} must be nonempty with no surrounding whitespace")]
    MalformedLine { line: usize },
    #[error("breadth policy line {line} must contain exactly 9 tab-separated fields")]
    FieldCount { line: usize },
    #[error("breadth policy line {line} has invalid package `{package}`")]
    InvalidPackage { line: usize, package: String },
    #[error("breadth policy line {line} has invalid timeout `{value}`")]
    InvalidTimeout {
        line: usize,
        value: String,
        #[source]
        source: ParseIntError,
    },
    #[error("breadth policy line {line} timeout must be between 30 and 1800 seconds")]
    TimeoutOutOfRange { line: usize },
    #[error("breadth policy line {line} has unknown kind `{kind}`")]
    UnknownKind { line: usize, kind: String },
    #[error("breadth policy line {line} has invalid step ID `{step_id}`")]
    InvalidStepId { line: usize, step_id: String },
    #[error("breadth policy line {line} has invalid display name")]
    InvalidDisplayName { line: usize },
    #[error("breadth policy line {line} {field} must be derived")]
    ExpectedDerivedMarker { line: usize, field: &'static str },
    #[error("breadth policy line {line} has noncanonical Cargo arguments")]
    NoncanonicalCargoArgs { line: usize },
    #[error("breadth policy line {line} must select package `{package}` exactly once")]
    PackageSelectionCount { line: usize, package: String },
    #[error("breadth policy line {line} explicit targets must be declared")]
    MissingExplicitTargets { line: usize },
    #[error("breadth policy line {line} targets must be strictly sorted and unique")]
    UnsortedTargets { line: usize },
    #[error("breadth policy line {line} has invalid target `{value}`")]
    InvalidTarget { line: usize, value: String },
    #[error("breadth policy line {line} has invalid target name `{name}`")]
    InvalidTargetName { line: usize, name: String },
    #[error("breadth policy line {line} has unknown target kind `{kind}`")]
    UnknownTargetKind { line: usize, kind: String },
    #[error("breadth policy line {line} has unknown fixture `{fixture}`")]
    UnknownFixture { line: usize, fixture: String },
    #[error("breadth policy line {line} has unknown capability `{capability}`")]
    UnknownCapability { line: usize, capability: String },
    #[error("breadth policy step `{step_id}` names package `{package}` absent from Cargo metadata")]
    StepPackageAbsent { step_id: String, package: String },
    #[error(
        "breadth policy step `{step_id}` names `{package}`, \
         which is a named-step or excluded package, not a breadth package"
    )]
    StepPackageNotBreadth { step_id: String, package: String },
    #[error("breadth policy step `{step_id}` does not match package `{package}`")]
    StepPrefixMismatch { step_id: String, package: String },
    #[error("breadth policy has duplicate step ID `{step_id}`")]
    DuplicateStepId { step_id: String },
    #[error("breadth default policy names package `{package}` absent from Cargo metadata")]
    DefaultPackageAbsent { package: String },
    #[error("breadth default policy package `{package}` is a named-step or excluded package, not a breadth package")]
    DefaultPackageNotBreadth { package: String },
    #[error("breadth policy has duplicate default row for `{package}`")]
    DuplicateDefaultRow { package: String },
    #[error("breadth policy assigns an invalid fixture to `{package}`")]
    InvalidFixtureOwner { package: String },
    #[error("breadth package `{package}` is absent from Cargo metadata")]
    BreadthPackageAbsent { package: String },
    #[error("breadth wide policy for `{package}` must select the whole package")]
    WidePolicyNotWholePackage { package: String },
    #[error("breadth wide policy for `{package}` selects unsupported {target_kind} target `{target_name}`")]
    WidePolicyUnsupportedTarget {
        package: String,
        target_kind: String,
        target_name: String,
    },
    #[error("breadth wide policy for `{package}` selects no libtest targets")]
    WidePolicyNoTargets { package: String },
    #[error("invalid breadth step ID `{step_id}`")]
    InvalidStepPrefix { step_id: String },
    #[error("breadth step `{step_id}` has inconsistent command fields")]
    InconsistentStepGroup { step_id: String },
    #[error("breadth step `{step_id}` has duplicate or unsorted targets")]
    DuplicateOrUnsortedGroupTargets { step_id: String },
    #[error("breadth policy produced duplicate step IDs")]
    DuplicateBuiltStepIds,
    #[error("breadth row `{row_id}` waits for unknown step `{wait_step}`")]
    UnknownWaitStep { row_id: String, wait_step: String },
    #[error("breadth row has no suites")]
    RowHasNoSuites,
    #[error("breadth target {target:?} is absent from {package}")]
    MissingInventoryTarget { package: String, target: ExecutingTarget },
    #[error("Cargo metadata omits breadth package {package}")]
    MetadataOmitsPackage { package: String },
    #[error("Cargo metadata omits breadth target {package}/{target:?}")]
    MetadataOmitsTarget { package: String, target: ExecutingTarget },
    #[error("{row_id}: exact GPU exclusion {case_name} could remove an uncovered case in {target:?}")]
    ExclusionRemovesUncoveredCase {
        row_id: String,
        case_name: String,
        target: ExecutingTarget,
    },
    #[error("{}", .0.join("\n"))]
    NamedCargoTests(Vec<String>),
    #[error("breadth exact exclusions cannot change existing substring filters")]
    ExcludeConflictsWithSubstringFilters,
    #[error("only libtest rows can partition their tests")]
    NonLibtestPartition,
    #[error("{row_id}: cannot partition a prefiltered breadth command")]
    PrefilteredPartition { row_id: String },
    #[error("missing breadth target {target:?}")]
    MissingPartitionTarget { target: ExecutingTarget },
    #[error("{row_id}: {suffix} command prefix exceeds the argument budget")]
    PrefixExceedsArgumentBudget { row_id: String, suffix: String },
    #[error("{row_id}: {suffix} test name exceeds the argument budget")]
    TestNameExceedsArgumentBudget { row_id: String, suffix: String },
    #[error("{row_id}: {suffix} selection still exceeds the argument budget")]
    SelectionExceedsArgumentBudget { row_id: String, suffix: String },
    #[error("Cargo metadata omits {package}'s {}", target_label(target))]
    MetadataOmitsSourceTarget { package: String, target: CargoTestTarget },
    #[error(
        "ROWS_WITHOUT_TESTS (crates/acacia-dev-catalog/src/rows/breadth/without_tests.rs) keeps the zero-test \
         guard from rows it must judge; take each off the list:\n  {}",
        .0.join("\n  ")
    )]
    StaleRowsWithoutTests(Vec<String>),
}

fn target_label(target: &CargoTestTarget) -> String {
    match target {
        CargoTestTarget::Lib => "library".to_owned(),
        CargoTestTarget::Bin(name) => format!("binary `{name}`"),
        CargoTestTarget::IntegrationTest(name) => format!("integration test `{name}`"),
        CargoTestTarget::DocTests(name) => format!("doctests of `{name}`"),
    }
}
