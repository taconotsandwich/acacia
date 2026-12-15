use std::{fmt, io, process::ExitStatus};

use acacia_dev_support::{WorkspaceRootError, step_needs::StepNeedError};

use crate::{cargo_inventory::CargoInventoryError, engine_profile::EngineProfileError, rows::RowsError};

use super::recipe_error::RecipeError;

/// Failure while loading, validating, or grouping the verifier step catalog.
#[derive(Debug)]
pub enum StepCatalogError {
    WorkspaceRoot(WorkspaceRootError),
    EngineProfile(Box<EngineProfileError>),
    Inventory(CargoInventoryError),
    Rows(Box<RowsError>),
    StepNeed(StepNeedError),
    JustDumpSpawn(io::Error),
    JustDumpNonZeroExit { status: ExitStatus, stderr: String },
    ParseJustDump(serde_json::Error),
    ParseFixtureEnv(serde_json::Error),
    InvalidRecipe(RecipeError),
    MultipleGroupsRecipes { second: String, first: String },
    DuplicateStepId { id: String },
    UnknownDependency { step_id: String, dependency: String },
    CargoTests(Vec<String>),
    SerializeGroup { step_id: String, source: serde_json::Error },
    GuardMismatch(Vec<String>),
}

impl fmt::Display for StepCatalogError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WorkspaceRoot(error) => error.fmt(f),
            Self::EngineProfile(error) => error.fmt(f),
            Self::Inventory(error) => error.fmt(f),
            Self::Rows(error) => error.fmt(f),
            Self::StepNeed(error) => error.fmt(f),
            Self::JustDumpSpawn(error) => write!(f, "read the just verifier catalog: {error}"),
            Self::JustDumpNonZeroExit { status, stderr } => {
                write!(
                    f,
                    "read the just verifier catalog: just --dump failed with {status}: {stderr}"
                )
            }
            Self::ParseJustDump(error) => write!(f, "read the just verifier catalog: {error}"),
            Self::ParseFixtureEnv(error) => write!(f, "shared fixture environment: {error}"),
            Self::InvalidRecipe(error) => error.fmt(f),
            Self::MultipleGroupsRecipes { second, first } => write!(
                f,
                "recipe `verify::{second}`: the catalog has one groups recipe, `verify::{first}`"
            ),
            Self::DuplicateStepId { id } => write!(f, "step id `{id}` is declared twice"),
            Self::UnknownDependency { step_id, dependency } => {
                write!(f, "step `{step_id}` waits for `{dependency}`, which is not a step")
            }
            Self::CargoTests(errors) => f.write_str(&errors.join("\n")),
            Self::SerializeGroup { step_id, source } => {
                write!(f, "serialize the group of step `{step_id}`: {source}")
            }
            Self::GuardMismatch(errors) => {
                write!(f, "Cargo test target inventory mismatches:\n{}", errors.join("\n"))
            }
        }
    }
}

impl std::error::Error for StepCatalogError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::WorkspaceRoot(error) => Some(error),
            Self::EngineProfile(error) => Some(error.as_ref()),
            Self::Inventory(error) => Some(error),
            Self::Rows(error) => Some(error.as_ref()),
            Self::StepNeed(error) => Some(error),
            Self::JustDumpSpawn(error) => Some(error),
            Self::ParseJustDump(error) | Self::ParseFixtureEnv(error) => Some(error),
            Self::InvalidRecipe(error) => Some(error),
            Self::SerializeGroup { source, .. } => Some(source),
            Self::JustDumpNonZeroExit { .. }
            | Self::MultipleGroupsRecipes { .. }
            | Self::DuplicateStepId { .. }
            | Self::UnknownDependency { .. }
            | Self::CargoTests(_)
            | Self::GuardMismatch(_) => None,
        }
    }
}

impl From<WorkspaceRootError> for StepCatalogError {
    fn from(error: WorkspaceRootError) -> Self {
        Self::WorkspaceRoot(error)
    }
}

impl From<EngineProfileError> for StepCatalogError {
    fn from(error: EngineProfileError) -> Self {
        Self::EngineProfile(Box::new(error))
    }
}

impl From<CargoInventoryError> for StepCatalogError {
    fn from(error: CargoInventoryError) -> Self {
        Self::Inventory(error)
    }
}

impl From<RowsError> for StepCatalogError {
    fn from(error: RowsError) -> Self {
        Self::Rows(Box::new(error))
    }
}

impl From<StepNeedError> for StepCatalogError {
    fn from(error: StepNeedError) -> Self {
        Self::StepNeed(error)
    }
}

impl From<RecipeError> for StepCatalogError {
    fn from(error: RecipeError) -> Self {
        Self::InvalidRecipe(error)
    }
}
