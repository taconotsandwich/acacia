//! Shared world state and contract validation for Acacia's Gherkin acceptance
//! suite.

mod contract;
mod evidence;

use std::path::{Path, PathBuf};

use acacia_editor_runtime::RuntimePlayBackend;
use acacia_node::NodeFile;
use cucumber::World;

pub use acacia_validation::{OracleClass, RequirementId, ValidationOutcome};
pub use contract::{
    load_features, validate_feature_metadata, validate_feature_suite, validate_step_definitions,
    AcceptanceEnvironment, ExecutionClass, FeatureContractError, ScenarioMetadata,
};
pub use evidence::{
    EvidenceAggregationError, EvidenceOutput, EvidenceReport, EvidenceSummary, ScenarioEvidence,
    ScenarioEvidenceCollector, EVIDENCE_ENV, FINAL_MARKER,
};

/// State threaded through the steps of one scenario.
#[derive(Debug, Default, World)]
pub struct AcceptanceWorld {
    /// The live headless engine backend that runs play mode.
    pub backend: RuntimePlayBackend,
    /// Root of the fixture project whose assets and scripts resolve against it.
    pub project_root: PathBuf,
    /// The world document parsed from the fixture, entered into play mode.
    pub world: Option<NodeFile>,
    /// The world read back after stepping, which the `Then` steps assert on.
    pub snapshot: Option<NodeFile>,
}

/// Return the checked-in feature directory without applying runner overrides.
#[must_use]
pub fn default_features_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/features")
}
