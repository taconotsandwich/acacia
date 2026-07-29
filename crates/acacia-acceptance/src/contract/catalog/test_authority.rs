use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

use acacia_validation::{
    EvidenceDefinitionId, EvidenceDigest, GherkinScenarioBinding, GherkinScenarioId, OracleClass,
    OracleIndependence, RequirementCriticality, RequirementId,
};

use super::{ScenarioCatalog, ScenarioCatalogEntry, ScenarioReviewStatus};
use crate::contract::{
    AcceptanceEnvironment, AutomationMode, ClockControl, FixedTimestep, RandomnessControl,
    ScenarioAdapter, ScenarioMetadata,
};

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
             Scenario: Scenario {}\n    Given prepared\n    When exercised\n    Then observed\n",
            self.id(),
            self.id(),
            self.automation(),
            self.environment(),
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
    pub(crate) fn from_test_authority(
        scenarios: &[(TestAuthorityScenario, ScenarioReviewStatus)],
    ) -> Result<Self, String> {
        let entries = scenarios
            .iter()
            .map(|(scenario, review_status)| {
                let metadata = scenario.metadata();
                let source = scenario.source();
                ScenarioCatalogEntry {
                    binding: GherkinScenarioBinding::new(
                        metadata.scenario_id.clone(),
                        metadata.requirement_id.clone(),
                        EvidenceDefinitionId::parse(format!("acceptance.{}", scenario.id()))
                            .expect("fixed test authority evidence ID is valid"),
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
                    review_status: *review_status,
                    reviewed_source_path: Some(scenario.relative_path()),
                    reviewed_source_digest: Some(EvidenceDigest::from_bytes(source.as_bytes())),
                }
            })
            .collect();
        Self::new(entries)
    }
}
