use std::{collections::BTreeSet, sync::OnceLock};

use acacia_validation::{
    EvidenceDefinitionId, EvidenceDigest, GherkinScenarioBinding, GherkinScenarioId, OracleClass,
    OracleId, OracleIndependence, RequirementCriticality, RequirementId,
};

use super::{ScenarioCatalog, ScenarioCatalogEntry, ScenarioEvidencePolicy, ScenarioReviewStatus};
use crate::{
    contract::{
        AcceptanceEnvironment, AutomationMode, ClockControl, FixedTimestep, RandomnessControl,
        ScenarioAdapter,
    },
    evidence::{
        ExpectedValueAuthority, ObservationContract, ObservationExpectation, ObservationId,
        ObservationRequirement, ObservationSetContract, ObservationUnit, ObservationValue,
    },
};

#[must_use]
pub fn checked_in_scenario_catalog() -> &'static ScenarioCatalog {
    static CATALOG: OnceLock<ScenarioCatalog> = OnceLock::new();
    CATALOG.get_or_init(|| {
        ScenarioCatalog::new(vec![
            checked_in_entry(
                "runtime-play-smoke-001",
                "runtime.play-mode.snapshot",
                "acceptance.runtime-play-smoke-001",
                OracleClass::StateTransition,
                vec![
                    literal_contract(
                        "runtime-play-smoke-001",
                        "snapshot.frame",
                        ObservationUnit::Frames,
                        ObservationExpectation::Exact(ObservationValue::U64(5)),
                    ),
                    literal_contract(
                        "runtime-play-smoke-001",
                        "snapshot.node-count",
                        ObservationUnit::Count,
                        ObservationExpectation::AtLeast(ObservationValue::U64(1)),
                    ),
                ],
                &["snapshot.frame", "snapshot.node-count"],
            ),
            checked_in_entry(
                "runtime-physics-gravity-001",
                "runtime.physics.deterministic-gravity",
                "acceptance.runtime-physics-gravity-001",
                OracleClass::Property,
                vec![
                    literal_contract(
                        "runtime-physics-gravity-001",
                        "elapsed.frames",
                        ObservationUnit::Frames,
                        ObservationExpectation::Exact(ObservationValue::U64(60)),
                    ),
                    literal_contract(
                        "runtime-physics-gravity-001",
                        "falling-body.position-y",
                        ObservationUnit::WorldUnits,
                        ObservationExpectation::AtMost(ObservationValue::from_f64(9.5)),
                    ),
                ],
                &["falling-body.position-y"],
            ),
            checked_in_entry(
                "runtime-play-reset-001",
                "runtime.play-mode.authored-state-reset",
                "acceptance.runtime-play-reset-001",
                OracleClass::StateTransition,
                vec![
                    literal_contract(
                        "runtime-play-reset-001",
                        "fresh-session.frame",
                        ObservationUnit::Frames,
                        ObservationExpectation::Exact(ObservationValue::U64(0)),
                    ),
                    literal_contract(
                        "runtime-play-reset-001",
                        "fresh-session.matches-authored-transform",
                        ObservationUnit::Unitless,
                        ObservationExpectation::Exact(ObservationValue::Bool(true)),
                    ),
                    literal_contract(
                        "runtime-play-reset-001",
                        "prior-session-state.absent",
                        ObservationUnit::Unitless,
                        ObservationExpectation::Exact(ObservationValue::Bool(true)),
                    ),
                ],
                &[
                    "fresh-session.frame",
                    "fresh-session.matches-authored-transform",
                    "prior-session-state.absent",
                ],
            ),
            checked_in_entry(
                "runtime-physics-frame-partition-001",
                "runtime.physics.frame-partition-determinism",
                "acceptance.runtime-physics-frame-partition-001",
                OracleClass::Metamorphic,
                vec![
                    literal_contract(
                        "runtime-physics-frame-partition-001",
                        "partitioned-transform.matches-single-run",
                        ObservationUnit::Unitless,
                        ObservationExpectation::Exact(ObservationValue::Bool(true)),
                    ),
                    literal_contract(
                        "runtime-physics-frame-partition-001",
                        "frame-sixty.differs-from-frame-zero",
                        ObservationUnit::Unitless,
                        ObservationExpectation::Exact(ObservationValue::Bool(true)),
                    ),
                ],
                &[
                    "partitioned-transform.matches-single-run",
                    "frame-sixty.differs-from-frame-zero",
                ],
            ),
        ])
        .expect("checked-in acceptance scenario catalog is valid")
    })
}

fn checked_in_entry(
    scenario: &str,
    requirement: &str,
    evidence: &str,
    oracle_class: OracleClass,
    observation_contracts: Vec<ObservationContract>,
    oracle_observation_ids: &[&str],
) -> ScenarioCatalogEntry {
    let evidence_id =
        EvidenceDefinitionId::parse(evidence).expect("checked-in evidence ID is valid");
    let oracle_id = OracleId::parse(scenario).expect("checked-in oracle ID is valid");
    let evidence_policy = ScenarioEvidencePolicy::new(
        evidence_id.clone(),
        oracle_id,
        oracle_observation_ids
            .iter()
            .map(|id| ObservationId::parse(*id).expect("checked-in observation ID is valid"))
            .collect(),
        ObservationSetContract::new(observation_contracts)
            .expect("checked-in observation contract is valid"),
        Vec::new(),
    )
    .expect("checked-in evidence policy is valid");
    ScenarioCatalogEntry {
        binding: GherkinScenarioBinding::new(
            GherkinScenarioId::parse(scenario).expect("checked-in scenario catalog ID is valid"),
            RequirementId::parse(requirement).expect("checked-in scenario requirement ID is valid"),
            evidence_id,
        ),
        criticality: RequirementCriticality::Required,
        oracle_class,
        oracle_independence: OracleIndependence::IndependentlyDerived,
        automation: AutomationMode::Automated,
        clock: ClockControl::Fixed(
            FixedTimestep::parse("1/60").expect("checked-in fixed timestep is canonical"),
        ),
        randomness: RandomnessControl::None,
        environment: AcceptanceEnvironment::Headless,
        platform_target: None,
        adapters: BTreeSet::from([ScenarioAdapter::RuntimePlay]),
        capabilities: BTreeSet::new(),
        evidence_policy,
        review_status: ScenarioReviewStatus::Disputed,
        reviewed_source_path: None,
        reviewed_source_digest: None,
    }
}

fn literal_contract(
    scenario: &str,
    observation: &str,
    unit: ObservationUnit,
    expectation: ObservationExpectation,
) -> ObservationContract {
    ObservationContract::new(
        ObservationId::parse(observation).expect("checked-in observation ID is valid"),
        ObservationRequirement::Required,
        unit,
        expectation,
        ExpectedValueAuthority::reviewed_literal(EvidenceDigest::from_bytes(
            format!("acacia-disputed-policy-literal\0{scenario}\0{observation}").as_bytes(),
        )),
    )
    .expect("checked-in observation contract is valid")
}
