use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

use acacia_validation::{
    EvidenceDefinitionId, EvidenceDigest, GherkinScenarioBinding, GherkinScenarioId, OracleClass,
    OracleId, OracleIndependence, RequirementCriticality, RequirementId,
};

use super::{
    ReviewedFeatureCorpus, ScenarioCatalog, ScenarioCatalogEntry, ScenarioEvidencePolicy,
    ScenarioInputAuthority, ScenarioReviewStatus,
};
use crate::{
    FeatureCorpusSnapshot, FixtureSourceKind,
    contract::{
        AcceptanceEnvironment, AutomationMode, ClockControl, FixedTimestep, RandomnessControl,
        ScenarioAdapter, ScenarioMetadata,
    },
    evidence::{
        ExpectedValueAuthority, ObservationContract, ObservationExpectation, ObservationId,
        ObservationRequirement, ObservationSetContract, ObservationUnit, ObservationValue,
        ScenarioArtifactId,
    },
};

impl ScenarioCatalog {
    pub(crate) fn review_for_tests(
        &self,
        repository_root: &Path,
        snapshot: FeatureCorpusSnapshot,
    ) -> Result<ReviewedFeatureCorpus, String> {
        self.review(repository_root, snapshot)
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum TestAuthorityScenario {
    HeadlessA,
    HeadlessB,
    Gpu,
    ManualHeadless,
    ManualEditor,
}

impl TestAuthorityScenario {
    pub(crate) const fn id(self) -> &'static str {
        match self {
            Self::HeadlessA => "authority-headless-a-001",
            Self::HeadlessB => "authority-headless-b-001",
            Self::Gpu => "authority-gpu-001",
            Self::ManualHeadless => "authority-manual-headless-001",
            Self::ManualEditor => "authority-manual-editor-001",
        }
    }

    pub(crate) fn oracle_id(self) -> OracleId {
        OracleId::parse(format!("oracle.{}", self.id()))
            .expect("fixed test authority oracle ID is valid")
    }

    pub(crate) const fn automation(self) -> AutomationMode {
        match self {
            Self::HeadlessA | Self::HeadlessB | Self::Gpu => AutomationMode::Automated,
            Self::ManualHeadless | Self::ManualEditor => AutomationMode::Manual,
        }
    }

    pub(crate) const fn environment(self) -> AcceptanceEnvironment {
        match self {
            Self::HeadlessA | Self::HeadlessB | Self::ManualHeadless => {
                AcceptanceEnvironment::Headless
            }
            Self::Gpu => AcceptanceEnvironment::Gpu,
            Self::ManualEditor => AcceptanceEnvironment::Editor,
        }
    }

    pub(crate) fn relative_path(self) -> PathBuf {
        Path::new("crates/acacia-acceptance/tests/features").join(format!("{}.feature", self.id()))
    }

    pub(crate) fn source(self) -> String {
        let (oracle, independence) = if self.automation() == AutomationMode::Manual {
            ("human-review", "independent-human-judgment")
        } else {
            ("metamorphic", "independently-derived")
        };
        format!(
            "Feature: Qualification fixture\n\n  @scenario:{} \
             @requirement:runtime.qualification.{} \
             @criticality:required @oracle:{oracle} \
             @independence:{independence} @automation:{} \
             @timestep:1/60 @randomness:none @environment:{} \
             @adapter:runtime-play\n  \
             Scenario: Scenario {}\n    Given the local fixture project fixture-{}\n    \
             And prepared\n    When exercised\n    Then observed\n",
            self.id(),
            self.id(),
            self.automation(),
            self.environment(),
            self.id(),
            self.id(),
        )
    }

    pub(crate) fn metadata(self) -> ScenarioMetadata {
        let (oracle_class, oracle_independence) = if self.automation() == AutomationMode::Manual {
            (
                OracleClass::HumanReview,
                OracleIndependence::IndependentHumanJudgment,
            )
        } else {
            (
                OracleClass::Metamorphic,
                OracleIndependence::IndependentlyDerived,
            )
        };
        ScenarioMetadata {
            source_path: self.relative_path(),
            source_line: 4,
            feature: "Qualification fixture".to_owned(),
            scenario: format!("Scenario {}", self.id()),
            scenario_id: GherkinScenarioId::parse(self.id())
                .expect("fixed test authority scenario ID is valid"),
            cases: Vec::new(),
            requirement_id: RequirementId::parse(format!("runtime.qualification.{}", self.id()))
                .expect("fixed test authority requirement ID is valid"),
            criticality: RequirementCriticality::Required,
            oracle_class,
            oracle_independence,
            automation: self.automation(),
            clock: ClockControl::Fixed(
                FixedTimestep::parse("1/60").expect("fixed test authority timestep is canonical"),
            ),
            randomness: RandomnessControl::None,
            environment: self.environment(),
            platform_target: None,
            adapters: BTreeSet::from([ScenarioAdapter::RuntimePlay]),
            capabilities: BTreeSet::new(),
        }
    }
}

impl ScenarioCatalog {
    pub(crate) fn with_test_evidence_policy(
        mut self,
        scenario: TestAuthorityScenario,
        evidence_policy: ScenarioEvidencePolicy,
    ) -> Result<Self, String> {
        let entry = self
            .entries
            .iter_mut()
            .find(|entry| entry.scenario_id().as_str() == scenario.id())
            .ok_or_else(|| {
                format!(
                    "test authority catalog has no scenario `{}` to replace",
                    scenario.id()
                )
            })?;
        entry.evidence_policy = evidence_policy;
        Self::new(self.entries)
    }

    pub(crate) fn from_test_authority(
        scenarios: &[(TestAuthorityScenario, ScenarioReviewStatus)],
    ) -> Result<Self, String> {
        let entries = scenarios
            .iter()
            .map(|(scenario, review_status)| {
                let metadata = scenario.metadata();
                let source = scenario.source();
                let source_digest = EvidenceDigest::from_bytes(source.as_bytes());
                let evidence_id =
                    EvidenceDefinitionId::parse(format!("acceptance.{}", scenario.id()))
                        .expect("fixed test authority evidence ID is valid");
                let observation_id = ObservationId::parse("scenario.result")
                    .expect("fixed test authority observation ID is valid");
                let authority = if scenario.automation() == AutomationMode::Manual {
                    ExpectedValueAuthority::human_judgment_artifact(
                        ScenarioArtifactId::parse("manual-judgment").expect("fixed ID is valid"),
                        source_digest.clone(),
                    )
                } else {
                    ExpectedValueAuthority::reviewed_literal(source_digest.clone())
                };
                let evidence_policy = ScenarioEvidencePolicy::new(
                    evidence_id.clone(),
                    scenario.oracle_id(),
                    vec![observation_id.clone()],
                    ObservationSetContract::new(vec![
                        ObservationContract::new(
                            observation_id,
                            ObservationRequirement::Required,
                            ObservationUnit::Unitless,
                            ObservationExpectation::Exact(ObservationValue::Bool(true)),
                            authority,
                        )
                        .expect("fixed test authority observation contract is valid"),
                    ])
                    .expect("fixed test authority observation set is valid"),
                    Vec::new(),
                )
                .expect("fixed test authority evidence policy is valid");
                ScenarioCatalogEntry {
                    binding: GherkinScenarioBinding::new(
                        metadata.scenario_id.clone(),
                        metadata.requirement_id.clone(),
                        evidence_id,
                    ),
                    criticality: metadata.criticality,
                    oracle_class: metadata.oracle_class,
                    oracle_independence: metadata.oracle_independence,
                    automation: metadata.automation,
                    clock: metadata.clock,
                    randomness: metadata.randomness,
                    environment: metadata.environment,
                    platform_target: metadata.platform_target,
                    adapters: metadata.adapters,
                    capabilities: metadata.capabilities,
                    input_authority: ScenarioInputAuthority::project(
                        FixtureSourceKind::Local,
                        format!("fixture-{}", scenario.id()),
                    ),
                    evidence_policy,
                    review_status: *review_status,
                    reviewed_source_path: Some(scenario.relative_path()),
                    reviewed_source_digest: Some(source_digest),
                }
            })
            .collect();
        Self::new(entries)
    }
}
