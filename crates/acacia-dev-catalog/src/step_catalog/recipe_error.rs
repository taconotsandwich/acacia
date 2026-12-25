use std::fmt;

use acacia_dev_support::step_needs::StepNeedError;

use super::{EVERY_PACKAGE, HOSTS, KINDS, PLAY_CHILD_FIXTURE, RESOURCES};

/// Failure while validating a verifier recipe in the justfile `verify` module.
#[derive(Debug)]
pub enum RecipeError {
    MissingVerifyModule,
    VerifySubmodule { name: String },
    NotPrivate { recipe: String },
    ShebangUnsupported { recipe: String },
    ParameterizedUnsupported { recipe: String },
    InterpolatedBodyLine { recipe: String },
    UnsupportedAttribute { recipe: String, attribute: String },
    DuplicateEnv { recipe: String, key: String },
    MalformedMetadata { recipe: String, entry: String },
    UnknownMetadataKey { recipe: String, key: String },
    DuplicateMetadataKey { recipe: String, key: String },
    InvalidEnvValue { recipe: String, key: String },
    InvalidStepId { recipe: String, id: String },
    ConflictingRecipeKind { recipe: String, other: &'static str },
    MissingHost { recipe: String },
    InvalidHost { recipe: String, host: String },
    EmptyProbeKind { recipe: String },
    DuplicateProbe { recipe: String, kind: String },
    InvalidResource { recipe: String, resource: String },
    DuplicateResource { recipe: String, resource: String },
    InvalidKind { recipe: String, kind: String },
    AllPackagesWithOthers { recipe: String },
    UnknownPackage { recipe: String, package: String },
    DuplicatePackage { recipe: String, package: String },
    PlayPackagesWithoutPlayChild { recipe: String },
    InvalidProfile { recipe: String, profile: String },
    PostDependenciesUnsupported { recipe: String },
    DependencyWithArguments { recipe: String, dependency: String },
    NonStepDependency { recipe: String, dependency: String },
    UnknownFixtureEnv { recipe: String, name: String },
    DuplicateFixtureEnv { recipe: String, name: String },
    BodyLineCount { recipe: String },
    BodyShape { recipe: String },
    MissingProgram { recipe: String },
    InvalidProgramToken { recipe: String, token: String },
    IgnoredLineFailure { recipe: String },
    UnsupportedShellChar { recipe: String, character: char },
    UnclosedSingleQuote { recipe: String },
    ExtraRowsMetadata { recipe: String, key: String },
    UnknownRowsFamily { recipe: String, family: String },
    UnexpectedRowsCommand { recipe: String, expected: String },
    ExtraGroupsMetadata { recipe: String, key: String },
    UnknownGroupsSource { recipe: String, source: String },
    GroupsRecipeHasTier { recipe: String, tier: String },
    UnexpectedGroupsCommand { recipe: String, expected: &'static str },
    StepNeeds { recipe: String, source: StepNeedError },
}

impl fmt::Display for RecipeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingVerifyModule => f.write_str("the justfile has no `verify` module"),
            Self::VerifySubmodule { name } => {
                write!(
                    f,
                    "the `verify` module has a submodule `{name}`; steps live in `verify` itself"
                )
            }
            Self::NotPrivate { recipe } => write!(f, "{recipe}: steps, rows and groups recipes are private"),
            Self::ShebangUnsupported { recipe } => write!(f, "{recipe}: shebang recipes are not supported"),
            Self::ParameterizedUnsupported { recipe } => {
                write!(f, "{recipe}: steps, rows and groups recipes take no parameters")
            }
            Self::InterpolatedBodyLine { recipe } => {
                write!(f, "{recipe}: a body line is plain text, without interpolation")
            }
            Self::UnsupportedAttribute { recipe, attribute } => {
                write!(f, "{recipe}: unsupported attribute {attribute}")
            }
            Self::DuplicateEnv { recipe, key } => write!(f, "{recipe}: env `{key}` is given twice"),
            Self::MalformedMetadata { recipe, entry } => write!(f, "{recipe}: metadata {entry} is not `key=value`"),
            Self::UnknownMetadataKey { recipe, key } => write!(f, "{recipe}: unknown metadata key `{key}`"),
            Self::DuplicateMetadataKey { recipe, key } => write!(f, "{recipe}: metadata key `{key}` is given twice"),
            Self::InvalidEnvValue { recipe, key } => {
                write!(
                    f,
                    "{recipe}: env `{key}` is neither a literal nor a path under the workspace"
                )
            }
            Self::InvalidStepId { recipe, id } => write!(f, "{recipe}: `{id}` is not a step id"),
            Self::ConflictingRecipeKind { recipe, other } => {
                write!(f, "{recipe}: a step cannot also be a {other} recipe")
            }
            Self::MissingHost { recipe } => {
                write!(f, "{recipe}: host must name where the step runs, `any` if anywhere")
            }
            Self::InvalidHost { recipe, host } => write!(f, "{recipe}: host `{host}` is not one of {HOSTS:?}"),
            Self::EmptyProbeKind { recipe } => write!(f, "{recipe}: probe lists an empty kind"),
            Self::DuplicateProbe { recipe, kind } => write!(f, "{recipe}: probe `{kind}` is named twice"),
            Self::InvalidResource { recipe, resource } => {
                write!(f, "{recipe}: resource `{resource}` is not one of {RESOURCES:?}")
            }
            Self::DuplicateResource { recipe, resource } => write!(f, "{recipe}: resource `{resource}` is named twice"),
            Self::InvalidKind { recipe, kind } => write!(f, "{recipe}: kind `{kind}` is not one of {KINDS:?}"),
            Self::AllPackagesWithOthers { recipe } => {
                write!(f, "{recipe}: `packages={EVERY_PACKAGE}` names no other package")
            }
            Self::UnknownPackage { recipe, package } => {
                write!(
                    f,
                    "{recipe}: package `{package}` is neither a catalog package nor `{EVERY_PACKAGE}`"
                )
            }
            Self::DuplicatePackage { recipe, package } => write!(f, "{recipe}: package `{package}` is named twice"),
            Self::PlayPackagesWithoutPlayChild { recipe } => {
                write!(f, "{recipe}: `play-packages` needs the `{PLAY_CHILD_FIXTURE}` fixture")
            }
            Self::InvalidProfile { recipe, profile } => write!(f, "{recipe}: profile `{profile}` must be `full`"),
            Self::PostDependenciesUnsupported { recipe } => {
                write!(f, "{recipe}: dependencies after `&&` are not supported")
            }
            Self::DependencyWithArguments { recipe, dependency } => {
                write!(f, "{recipe}: dependency `{dependency}` takes no arguments")
            }
            Self::NonStepDependency { recipe, dependency } => {
                write!(
                    f,
                    "{recipe}: dependency `{dependency}` is not a step; a step depends only on steps"
                )
            }
            Self::UnknownFixtureEnv { recipe, name } => write!(f, "{recipe}: unknown fixture environment `{name}`"),
            Self::DuplicateFixtureEnv { recipe, name } => {
                write!(f, "{recipe}: fixture environment `{name}` is named twice")
            }
            Self::BodyLineCount { recipe } => write!(f, "{recipe}: a step body has one to three lines"),
            Self::BodyShape { recipe } => write!(
                f,
                "{recipe}: a step body is at most an `rm -f` of its outputs, one tool line, and a check line"
            ),
            Self::MissingProgram { recipe } => write!(f, "{recipe}: a step line runs a program"),
            Self::InvalidProgramToken { recipe, token } => write!(
                f,
                "{recipe}: `{token}`: a step sets its environment with env attributes \
                 and only unsets names with `env -u`"
            ),
            Self::IgnoredLineFailure { recipe } => write!(f, "{recipe}: a step line may not ignore its failure"),
            Self::UnsupportedShellChar { recipe, character } => {
                write!(
                    f,
                    "{recipe}: `{character}` outside single quotes is not supported in a step line"
                )
            }
            Self::UnclosedSingleQuote { recipe } => write!(f, "{recipe}: a single quote is not closed"),
            Self::ExtraRowsMetadata { recipe, key } => {
                write!(f, "{recipe}: a rows recipe has only `rows` metadata, not `{key}`")
            }
            Self::UnknownRowsFamily { recipe, family } => write!(f, "{recipe}: `{family}` is not a rows family"),
            Self::UnexpectedRowsCommand { recipe, expected } => {
                write!(f, "{recipe}: a rows recipe runs only `{expected}`")
            }
            Self::ExtraGroupsMetadata { recipe, key } => {
                write!(f, "{recipe}: a groups recipe has only `groups` metadata, not `{key}`")
            }
            Self::UnknownGroupsSource { recipe, source } => {
                write!(
                    f,
                    "{recipe}: `groups={source}` names no groups; the catalog has `groups=build`"
                )
            }
            Self::GroupsRecipeHasTier { recipe, tier } => {
                write!(f, "{recipe}: a groups recipe is no step, so it has no tier `{tier}`")
            }
            Self::UnexpectedGroupsCommand { recipe, expected } => {
                write!(f, "{recipe}: a groups recipe runs only `{expected}`")
            }
            Self::StepNeeds { recipe, source } => write!(f, "{recipe}: {source}"),
        }
    }
}

impl std::error::Error for RecipeError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::StepNeeds { source, .. } => Some(source),
            Self::MissingVerifyModule
            | Self::VerifySubmodule { .. }
            | Self::NotPrivate { .. }
            | Self::ShebangUnsupported { .. }
            | Self::ParameterizedUnsupported { .. }
            | Self::InterpolatedBodyLine { .. }
            | Self::UnsupportedAttribute { .. }
            | Self::DuplicateEnv { .. }
            | Self::MalformedMetadata { .. }
            | Self::UnknownMetadataKey { .. }
            | Self::DuplicateMetadataKey { .. }
            | Self::InvalidEnvValue { .. }
            | Self::InvalidStepId { .. }
            | Self::ConflictingRecipeKind { .. }
            | Self::MissingHost { .. }
            | Self::InvalidHost { .. }
            | Self::EmptyProbeKind { .. }
            | Self::DuplicateProbe { .. }
            | Self::InvalidResource { .. }
            | Self::DuplicateResource { .. }
            | Self::InvalidKind { .. }
            | Self::AllPackagesWithOthers { .. }
            | Self::UnknownPackage { .. }
            | Self::DuplicatePackage { .. }
            | Self::PlayPackagesWithoutPlayChild { .. }
            | Self::InvalidProfile { .. }
            | Self::PostDependenciesUnsupported { .. }
            | Self::DependencyWithArguments { .. }
            | Self::NonStepDependency { .. }
            | Self::UnknownFixtureEnv { .. }
            | Self::DuplicateFixtureEnv { .. }
            | Self::BodyLineCount { .. }
            | Self::BodyShape { .. }
            | Self::MissingProgram { .. }
            | Self::InvalidProgramToken { .. }
            | Self::IgnoredLineFailure { .. }
            | Self::UnsupportedShellChar { .. }
            | Self::UnclosedSingleQuote { .. }
            | Self::ExtraRowsMetadata { .. }
            | Self::UnknownRowsFamily { .. }
            | Self::UnexpectedRowsCommand { .. }
            | Self::ExtraGroupsMetadata { .. }
            | Self::UnknownGroupsSource { .. }
            | Self::GroupsRecipeHasTier { .. }
            | Self::UnexpectedGroupsCommand { .. } => None,
        }
    }
}
