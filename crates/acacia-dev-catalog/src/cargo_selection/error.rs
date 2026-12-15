use std::fmt;

/// Failure while parsing a Cargo command selection or resolving its enabled
/// features.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CargoSelectionError {
    ConflictingFeatureFlags,
    UnknownFeature {
        package: String,
        feature: String,
    },
    InvalidFeature {
        package: String,
        feature: String,
    },
    UnprovableDependencyFeature {
        package: String,
        feature: String,
    },
    UnknownDependencyFeature {
        dependency: String,
        feature: String,
    },
    UnexpectedCommand {
        expected: &'static str,
        found: Option<String>,
    },
    DuplicateSeparator,
    DisallowedHarnessArgs {
        command: &'static str,
    },
    HarnessOptionBeforeSeparator {
        option: String,
    },
    UnparsedCargoOption {
        command: &'static str,
        option: String,
    },
    StrayPositional {
        command: &'static str,
        token: String,
    },
    MissingOptionValue {
        owner: &'static str,
        option: String,
    },
    InvalidOptionValue {
        owner: &'static str,
        option: String,
    },
    EmptyOptionValue {
        owner: &'static str,
        option: String,
    },
    DisallowedValueOption {
        command: &'static str,
        option: String,
    },
    UnconsumedValueOption {
        owner: &'static str,
        option: String,
    },
    DisallowedFlag {
        command: &'static str,
        flag: &'static str,
    },
    UnknownCustomHarnessOption {
        option: String,
    },
    UnmodeledHarnessSelection {
        option: String,
    },
    UnmodeledHarnessOutput {
        option: String,
    },
    UnknownHarnessOption {
        option: String,
    },
    DuplicateSkip {
        skip: String,
    },
    EmptyPositionalFilter,
    DuplicatePositionalFilter {
        filter: String,
    },
    MultiplePositionalFilters {
        first: String,
        second: String,
    },
    WorkspaceAndAllConflict,
    NoDefaultAndAllFeaturesConflict,
    PackageWithWorkspaceOrExcludeConflict,
    ExcludeRequiresWorkspace,
    ReleaseAndProfileConflict,
    QuietAndVerboseConflict,
    IgnoredFlagsConflict,
    DocCombinedWithOtherTarget,
    DocCombinedWithNoRun,
    ClippyCleanlinessRequiresFix,
    DuplicateTargetSelector {
        option: String,
    },
    DuplicateOptionValue {
        option: String,
        value: String,
    },
    ConflictingOptionValues {
        option: String,
        previous: String,
        value: String,
    },
    DuplicateFlag {
        owner: &'static str,
        flag: String,
    },
}

impl fmt::Display for CargoSelectionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ConflictingFeatureFlags => {
                f.write_str("Cargo command combines `--no-default-features` and `--all-features`")
            }
            Self::UnknownFeature { package, feature } => {
                write!(f, "Cargo command requests unknown feature `{feature}` for `{package}`")
            }
            Self::InvalidFeature { package, feature } => {
                write!(f, "Cargo command requests invalid feature `{feature}` for `{package}`")
            }
            Self::UnprovableDependencyFeature { package, feature } => write!(
                f,
                "Cargo command dependency feature `{feature}` for `{package}` cannot be proven from no-deps metadata"
            ),
            Self::UnknownDependencyFeature { dependency, feature } => write!(
                f,
                "Cargo command requests unknown feature `{feature}` for workspace dependency `{dependency}`"
            ),
            Self::UnexpectedCommand { expected, found } => {
                write!(f, "Cargo selection expected `{expected}`, found {:?}", found.as_deref())
            }
            Self::DuplicateSeparator => f.write_str("Cargo command contains duplicate `--` separators"),
            Self::DisallowedHarnessArgs { command } => {
                write!(f, "Cargo `{command}` selection does not allow arguments after `--`")
            }
            Self::HarnessOptionBeforeSeparator { option } => {
                write!(f, "libtest harness option `{option}` must appear after `--`")
            }
            Self::UnparsedCargoOption { command, option } => {
                write!(f, "Cargo `{command}` command uses unparsed Cargo option `{option}`")
            }
            Self::StrayPositional { command, token } => {
                write!(f, "Cargo `{command}` command contains stray positional token `{token}`")
            }
            Self::MissingOptionValue { owner, option } => {
                write!(f, "{owner} option `{option}` is missing a value")
            }
            Self::InvalidOptionValue { owner, option } => {
                write!(f, "{owner} option `{option}` has an invalid value")
            }
            Self::EmptyOptionValue { owner, option } => {
                write!(f, "{owner} option `{option}` has an empty value")
            }
            Self::DisallowedValueOption { command, option } => {
                write!(f, "Cargo `{command}` command does not allow value option `{option}`")
            }
            Self::UnconsumedValueOption { owner, option } => {
                write!(f, "{owner} value option `{option}` was not consumed")
            }
            Self::DisallowedFlag { command, flag } => {
                write!(f, "Cargo `{command}` command does not allow `{flag}`")
            }
            Self::UnknownCustomHarnessOption { option } => {
                write!(f, "custom harness uses unknown or unmodeled option `{option}`")
            }
            Self::UnmodeledHarnessSelection { option } => {
                write!(f, "libtest command uses unmodeled harness selection mode `{option}`")
            }
            Self::UnmodeledHarnessOutput { option } => {
                write!(f, "libtest command uses unmodeled harness output mode `{option}`")
            }
            Self::UnknownHarnessOption { option } => {
                write!(f, "libtest command uses unknown or unmodeled harness option `{option}`")
            }
            Self::DuplicateSkip { skip } => write!(f, "libtest command duplicates skip `{skip}`"),
            Self::EmptyPositionalFilter => f.write_str("libtest command contains an empty positional filter"),
            Self::DuplicatePositionalFilter { filter } => {
                write!(f, "libtest command duplicates positional filter `{filter}`")
            }
            Self::MultiplePositionalFilters { first, second } => {
                write!(
                    f,
                    "libtest command contains multiple positional filters `{first}` and `{second}`"
                )
            }
            Self::WorkspaceAndAllConflict => f.write_str("Cargo command cannot combine `--workspace` and `--all`"),
            Self::NoDefaultAndAllFeaturesConflict => {
                f.write_str("Cargo command cannot combine `--no-default-features` and `--all-features`")
            }
            Self::PackageWithWorkspaceOrExcludeConflict => {
                f.write_str("Cargo command cannot combine exact package selection with workspace or exclusions")
            }
            Self::ExcludeRequiresWorkspace => f.write_str("Cargo `--exclude` requires `--workspace` or `--all`"),
            Self::ReleaseAndProfileConflict => f.write_str("Cargo command cannot combine `--release` and `--profile`"),
            Self::QuietAndVerboseConflict => f.write_str("Cargo command cannot combine quiet and verbose output"),
            Self::IgnoredFlagsConflict => {
                f.write_str("libtest command cannot combine `--ignored` and `--include-ignored`")
            }
            Self::DocCombinedWithOtherTarget => {
                f.write_str("Cargo `--doc` cannot be combined with another target selector")
            }
            Self::DocCombinedWithNoRun => f.write_str("Cargo `--doc` cannot be combined with `--no-run`"),
            Self::ClippyCleanlinessRequiresFix => f.write_str("Cargo Clippy cleanliness overrides require `--fix`"),
            Self::DuplicateTargetSelector { option } => {
                write!(f, "Cargo command duplicates target selector `{option}`")
            }
            Self::DuplicateOptionValue { option, value } => {
                write!(f, "Cargo command duplicates `{option}` value `{value}`")
            }
            Self::ConflictingOptionValues {
                option,
                previous,
                value,
            } => write!(
                f,
                "Cargo command duplicates `{option}` values `{previous}` and `{value}`"
            ),
            Self::DuplicateFlag { owner, flag } => write!(f, "{owner} command duplicates flag `{flag}`"),
        }
    }
}

impl std::error::Error for CargoSelectionError {}
