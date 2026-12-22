use std::{io, process::ExitStatus};

use acacia_dev_support::{WorkspaceRootError, step_needs::StepNeedError};

use crate::{cargo_inventory::CargoInventoryError, engine_profile::EngineProfileError, rows::RowsError};

use super::recipe_error::RecipeError;

/// Failure while loading, validating, or grouping the verifier step catalog.
#[derive(Debug, thiserror::Error)]
pub enum StepCatalogError {
    #[error("{0}")]
    WorkspaceRoot(#[from] WorkspaceRootError),
    #[error("{0}")]
    EngineProfile(#[source] Box<EngineProfileError>),
    #[error("{0}")]
    Inventory(#[from] CargoInventoryError),
    #[error("{0}")]
    Rows(#[source] Box<RowsError>),
    #[error("{0}")]
    StepNeed(#[from] StepNeedError),
    #[error("read the just verifier catalog: {0}")]
    JustDumpSpawn(#[source] io::Error),
    #[error("read the just verifier catalog: just --dump failed with {status}: {stderr}")]
    JustDumpNonZeroExit { status: ExitStatus, stderr: String },
    #[error("read the just verifier catalog: {0}")]
    ParseJustDump(#[source] serde_json::Error),
    #[error("shared fixture environment: {0}")]
    ParseFixtureEnv(#[source] serde_json::Error),
    #[error("{0}")]
    InvalidRecipe(#[from] RecipeError),
    #[error("recipe `verify::{second}`: the catalog has one groups recipe, `verify::{first}`")]
    MultipleGroupsRecipes { second: String, first: String },
    #[error("step id `{id}` is declared twice")]
    DuplicateStepId { id: String },
    #[error("step `{step_id}` waits for `{dependency}`, which is not a step")]
    UnknownDependency { step_id: String, dependency: String },
    #[error("{}", .0.join("\n"))]
    CargoTests(Vec<String>),
    #[error("serialize the group of step `{step_id}`: {source}")]
    SerializeGroup {
        step_id: String,
        #[source]
        source: serde_json::Error,
    },
    #[error("Cargo test target inventory mismatches:\n{}", .0.join("\n"))]
    GuardMismatch(Vec<String>),
}

impl From<EngineProfileError> for StepCatalogError {
    fn from(error: EngineProfileError) -> Self {
        Self::EngineProfile(Box::new(error))
    }
}

impl From<RowsError> for StepCatalogError {
    fn from(error: RowsError) -> Self {
        Self::Rows(Box::new(error))
    }
}
