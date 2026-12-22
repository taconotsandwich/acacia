/// Failure while parsing a Cargo command selection or resolving its enabled
/// features.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum CargoSelectionError {
    #[error("Cargo command combines `--no-default-features` and `--all-features`")]
    ConflictingFeatureFlags,
    #[error("Cargo command requests unknown feature `{feature}` for `{package}`")]
    UnknownFeature { package: String, feature: String },
    #[error("Cargo command requests invalid feature `{feature}` for `{package}`")]
    InvalidFeature { package: String, feature: String },
    #[error("Cargo command dependency feature `{feature}` for `{package}` cannot be proven from no-deps metadata")]
    UnprovableDependencyFeature { package: String, feature: String },
    #[error("Cargo command requests unknown feature `{feature}` for workspace dependency `{dependency}`")]
    UnknownDependencyFeature { dependency: String, feature: String },
    #[error("Cargo selection expected `{expected}`, found {:?}", found.as_deref())]
    UnexpectedCommand {
        expected: &'static str,
        found: Option<String>,
    },
    #[error("Cargo command contains duplicate `--` separators")]
    DuplicateSeparator,
    #[error("Cargo `{command}` selection does not allow arguments after `--`")]
    DisallowedHarnessArgs { command: &'static str },
    #[error("libtest harness option `{option}` must appear after `--`")]
    HarnessOptionBeforeSeparator { option: String },
    #[error("Cargo `{command}` command uses unparsed Cargo option `{option}`")]
    UnparsedCargoOption { command: &'static str, option: String },
    #[error("Cargo `{command}` command contains stray positional token `{token}`")]
    StrayPositional { command: &'static str, token: String },
    #[error("{owner} option `{option}` is missing a value")]
    MissingOptionValue { owner: &'static str, option: String },
    #[error("{owner} option `{option}` has an invalid value")]
    InvalidOptionValue { owner: &'static str, option: String },
    #[error("{owner} option `{option}` has an empty value")]
    EmptyOptionValue { owner: &'static str, option: String },
    #[error("Cargo `{command}` command does not allow value option `{option}`")]
    DisallowedValueOption { command: &'static str, option: String },
    #[error("{owner} value option `{option}` was not consumed")]
    UnconsumedValueOption { owner: &'static str, option: String },
    #[error("Cargo `{command}` command does not allow `{flag}`")]
    DisallowedFlag { command: &'static str, flag: &'static str },
    #[error("custom harness uses unknown or unmodeled option `{option}`")]
    UnknownCustomHarnessOption { option: String },
    #[error("libtest command uses unmodeled harness selection mode `{option}`")]
    UnmodeledHarnessSelection { option: String },
    #[error("libtest command uses unmodeled harness output mode `{option}`")]
    UnmodeledHarnessOutput { option: String },
    #[error("libtest command uses unknown or unmodeled harness option `{option}`")]
    UnknownHarnessOption { option: String },
    #[error("libtest command duplicates skip `{skip}`")]
    DuplicateSkip { skip: String },
    #[error("libtest command contains an empty positional filter")]
    EmptyPositionalFilter,
    #[error("libtest command duplicates positional filter `{filter}`")]
    DuplicatePositionalFilter { filter: String },
    #[error("libtest command contains multiple positional filters `{first}` and `{second}`")]
    MultiplePositionalFilters { first: String, second: String },
    #[error("Cargo command cannot combine `--workspace` and `--all`")]
    WorkspaceAndAllConflict,
    #[error("Cargo command cannot combine `--no-default-features` and `--all-features`")]
    NoDefaultAndAllFeaturesConflict,
    #[error("Cargo command cannot combine exact package selection with workspace or exclusions")]
    PackageWithWorkspaceOrExcludeConflict,
    #[error("Cargo `--exclude` requires `--workspace` or `--all`")]
    ExcludeRequiresWorkspace,
    #[error("Cargo command cannot combine `--release` and `--profile`")]
    ReleaseAndProfileConflict,
    #[error("Cargo command cannot combine quiet and verbose output")]
    QuietAndVerboseConflict,
    #[error("libtest command cannot combine `--ignored` and `--include-ignored`")]
    IgnoredFlagsConflict,
    #[error("Cargo `--doc` cannot be combined with another target selector")]
    DocCombinedWithOtherTarget,
    #[error("Cargo `--doc` cannot be combined with `--no-run`")]
    DocCombinedWithNoRun,
    #[error("Cargo Clippy cleanliness overrides require `--fix`")]
    ClippyCleanlinessRequiresFix,
    #[error("Cargo command duplicates target selector `{option}`")]
    DuplicateTargetSelector { option: String },
    #[error("Cargo command duplicates `{option}` value `{value}`")]
    DuplicateOptionValue { option: String, value: String },
    #[error("Cargo command duplicates `{option}` values `{previous}` and `{value}`")]
    ConflictingOptionValues {
        option: String,
        previous: String,
        value: String,
    },
    #[error("{owner} command duplicates flag `{flag}`")]
    DuplicateFlag { owner: &'static str, flag: String },
}
