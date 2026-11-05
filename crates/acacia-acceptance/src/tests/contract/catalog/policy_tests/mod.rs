use std::{collections::BTreeSet, path::PathBuf};

use acacia_validation::{
    EvidenceDefinitionId, EvidenceDigest, GherkinScenarioBinding, GherkinScenarioId, MutationId,
    NegativeControl, NegativeControlId, OracleClass, OracleId, OracleIndependence,
    RequirementCriticality, RequirementId,
};

use super::{
    ScenarioCatalog, ScenarioCatalogEntry, ScenarioEvidencePolicy, ScenarioInputAuthority,
    ScenarioNegativeControlBinding, ScenarioReviewStatus, policy::ScenarioEvidencePolicyError,
};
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

#[test]
fn policy_rejects_empty_unknown_optional_and_duplicate_oracle_observations() {
    let required = exact_contract(
        "result.required",
        ObservationRequirement::Required,
        ObservationUnit::Count,
        ObservationValue::U64(1),
        "required-authority",
    );
    let optional = exact_contract(
        "result.optional",
        ObservationRequirement::Optional,
        ObservationUnit::Count,
        ObservationValue::U64(2),
        "optional-authority",
    );
    let contract = ObservationSetContract::new(vec![required, optional]).unwrap();

    assert_eq!(
        ScenarioEvidencePolicy::new(
            evidence_id("acceptance.empty"),
            oracle_id("oracle.empty"),
            Vec::new(),
            contract.clone(),
            Vec::new(),
        )
        .unwrap_err(),
        ScenarioEvidencePolicyError::EmptyOracleObservationSet
    );
    assert_eq!(
        ScenarioEvidencePolicy::new(
            evidence_id("acceptance.unknown"),
            oracle_id("oracle.unknown"),
            vec![observation_id("result.missing")],
            contract.clone(),
            Vec::new(),
        )
        .unwrap_err(),
        ScenarioEvidencePolicyError::UnknownOracleObservation {
            observation_id: observation_id("result.missing"),
        }
    );
    assert_eq!(
        ScenarioEvidencePolicy::new(
            evidence_id("acceptance.optional"),
            oracle_id("oracle.optional"),
            vec![observation_id("result.optional")],
            contract.clone(),
            Vec::new(),
        )
        .unwrap_err(),
        ScenarioEvidencePolicyError::OptionalOracleObservation {
            observation_id: observation_id("result.optional"),
        }
    );
    assert_eq!(
        ScenarioEvidencePolicy::new(
            evidence_id("acceptance.duplicate"),
            oracle_id("oracle.duplicate"),
            vec![
                observation_id("result.required"),
                observation_id("result.required"),
            ],
            contract,
            Vec::new(),
        )
        .unwrap_err(),
        ScenarioEvidencePolicyError::DuplicateOracleObservationIds(vec![observation_id(
            "result.required"
        )])
    );
}

#[test]
fn policy_rejects_unknown_and_duplicate_negative_control_links() {
    let oracle = oracle_id("oracle.primary");
    let contract = one_required_contract("result.primary");
    let unknown = negative_control(
        "control.unknown",
        "mutation.unknown",
        "oracle.other",
        "substitute a wrong result",
    );
    assert_eq!(
        ScenarioEvidencePolicy::new(
            evidence_id("acceptance.unknown-control"),
            oracle.clone(),
            vec![observation_id("result.primary")],
            contract.clone(),
            vec![bind_control(unknown, "result.primary")],
        )
        .unwrap_err(),
        ScenarioEvidencePolicyError::UnknownNegativeControlOracle {
            control_id: control_id("control.unknown"),
            oracle_id: oracle_id("oracle.other"),
        }
    );

    let support_contract = ObservationSetContract::new(vec![
        exact_contract(
            "result.primary",
            ObservationRequirement::Required,
            ObservationUnit::Unitless,
            ObservationValue::Bool(true),
            "primary-authority",
        ),
        exact_contract(
            "result.support",
            ObservationRequirement::Required,
            ObservationUnit::Unitless,
            ObservationValue::Bool(true),
            "support-authority",
        ),
    ])
    .unwrap();
    let wrong_observation = negative_control(
        "control.wrong-observation",
        "mutation.wrong-observation",
        oracle.as_str(),
        "substitute a support observation",
    );
    assert_eq!(
        ScenarioEvidencePolicy::new(
            evidence_id("acceptance.wrong-observation"),
            oracle.clone(),
            vec![observation_id("result.primary")],
            support_contract,
            vec![bind_control(wrong_observation, "result.support")],
        )
        .unwrap_err(),
        ScenarioEvidencePolicyError::UnknownNegativeControlObservation {
            control_id: control_id("control.wrong-observation"),
            observation_id: observation_id("result.support"),
        }
    );

    let duplicated_control = negative_control(
        "control.duplicate",
        "mutation.first",
        oracle.as_str(),
        "substitute the first wrong result",
    );
    let duplicate_control_error = ScenarioEvidencePolicy::new(
        evidence_id("acceptance.duplicate-control"),
        oracle.clone(),
        vec![observation_id("result.primary")],
        contract.clone(),
        vec![
            bind_control(duplicated_control.clone(), "result.primary"),
            bind_control(
                NegativeControl {
                    mutation_id: mutation_id("mutation.second"),
                    ..duplicated_control
                },
                "result.primary",
            ),
        ],
    )
    .unwrap_err();
    assert_eq!(
        duplicate_control_error,
        ScenarioEvidencePolicyError::DuplicateNegativeControlId {
            control_id: control_id("control.duplicate"),
        }
    );

    let first = negative_control(
        "control.first",
        "mutation.duplicate",
        oracle.as_str(),
        "substitute the first wrong result",
    );
    let second = negative_control(
        "control.second",
        "mutation.duplicate",
        oracle.as_str(),
        "substitute the second wrong result",
    );
    assert_eq!(
        ScenarioEvidencePolicy::new(
            evidence_id("acceptance.duplicate-mutation"),
            oracle,
            vec![observation_id("result.primary")],
            contract,
            vec![
                bind_control(first, "result.primary"),
                bind_control(second, "result.primary"),
            ],
        )
        .unwrap_err(),
        ScenarioEvidencePolicyError::DuplicateMutationId {
            mutation_id: mutation_id("mutation.duplicate"),
        }
    );
}

#[test]
fn catalog_rejects_global_policy_identity_collisions() {
    let first = catalog_entry(
        "policy-first-001",
        "acceptance.policy-first",
        "oracle.first",
        Vec::new(),
        classification(
            ScenarioReviewStatus::Approved,
            RequirementCriticality::Required,
            OracleClass::ReferenceModel,
            OracleIndependence::IndependentlyDerived,
        ),
    );
    let duplicate_oracle = catalog_entry(
        "policy-second-001",
        "acceptance.policy-second",
        "oracle.first",
        Vec::new(),
        classification(
            ScenarioReviewStatus::Approved,
            RequirementCriticality::Required,
            OracleClass::ReferenceModel,
            OracleIndependence::IndependentlyDerived,
        ),
    );
    assert!(
        ScenarioCatalog::new(vec![first.clone(), duplicate_oracle])
            .unwrap_err()
            .contains("duplicate oracle ID `oracle.first`")
    );

    let duplicate_evidence = catalog_entry(
        "policy-second-001",
        "acceptance.policy-first",
        "oracle.second",
        Vec::new(),
        classification(
            ScenarioReviewStatus::Approved,
            RequirementCriticality::Required,
            OracleClass::ReferenceModel,
            OracleIndependence::IndependentlyDerived,
        ),
    );
    assert!(
        ScenarioCatalog::new(vec![first, duplicate_evidence])
            .unwrap_err()
            .contains("duplicate evidence ID `acceptance.policy-first`")
    );

    let first_control = negative_control(
        "control.shared",
        "mutation.first",
        "oracle.first",
        "substitute first result",
    );
    let second_control = negative_control(
        "control.shared",
        "mutation.second",
        "oracle.second",
        "substitute second result",
    );
    let controlled_first = catalog_entry(
        "policy-first-001",
        "acceptance.policy-first",
        "oracle.first",
        vec![first_control],
        classification(
            ScenarioReviewStatus::Approved,
            RequirementCriticality::Required,
            OracleClass::ReferenceModel,
            OracleIndependence::IndependentlyDerived,
        ),
    );
    let controlled_second = catalog_entry(
        "policy-second-001",
        "acceptance.policy-second",
        "oracle.second",
        vec![second_control],
        classification(
            ScenarioReviewStatus::Approved,
            RequirementCriticality::Required,
            OracleClass::ReferenceModel,
            OracleIndependence::IndependentlyDerived,
        ),
    );
    assert!(
        ScenarioCatalog::new(vec![controlled_first, controlled_second])
            .unwrap_err()
            .contains("duplicate negative-control ID `control.shared`")
    );

    let first_mutation = negative_control(
        "control.first",
        "mutation.shared",
        "oracle.first",
        "substitute first result",
    );
    let second_mutation = negative_control(
        "control.second",
        "mutation.shared",
        "oracle.second",
        "substitute second result",
    );
    let mutated_first = catalog_entry(
        "policy-first-001",
        "acceptance.policy-first",
        "oracle.first",
        vec![first_mutation],
        classification(
            ScenarioReviewStatus::Approved,
            RequirementCriticality::Required,
            OracleClass::ReferenceModel,
            OracleIndependence::IndependentlyDerived,
        ),
    );
    let mutated_second = catalog_entry(
        "policy-second-001",
        "acceptance.policy-second",
        "oracle.second",
        vec![second_mutation],
        classification(
            ScenarioReviewStatus::Approved,
            RequirementCriticality::Required,
            OracleClass::ReferenceModel,
            OracleIndependence::IndependentlyDerived,
        ),
    );
    assert!(
        ScenarioCatalog::new(vec![mutated_first, mutated_second])
            .unwrap_err()
            .contains("duplicate mutation ID `mutation.shared`")
    );
}

#[test]
fn approved_critical_policy_requires_a_qualified_controlled_oracle() {
    let coupled = catalog_entry(
        "critical-coupled-001",
        "acceptance.critical-coupled",
        "oracle.critical-coupled",
        vec![negative_control(
            "control.critical-coupled",
            "mutation.critical-coupled",
            "oracle.critical-coupled",
            "substitute a coupled result",
        )],
        classification(
            ScenarioReviewStatus::Approved,
            RequirementCriticality::Critical,
            OracleClass::ReferenceModel,
            OracleIndependence::ImplementationCoupled,
        ),
    );
    assert!(
        ScenarioCatalog::new(vec![coupled])
            .unwrap_err()
            .contains("requires an independent oracle")
    );

    let weak = catalog_entry(
        "critical-weak-001",
        "acceptance.critical-weak",
        "oracle.critical-weak",
        vec![negative_control(
            "control.critical-weak",
            "mutation.critical-weak",
            "oracle.critical-weak",
            "substitute a weak result",
        )],
        classification(
            ScenarioReviewStatus::Approved,
            RequirementCriticality::Critical,
            OracleClass::Property,
            OracleIndependence::IndependentlyDerived,
        ),
    );
    assert!(
        ScenarioCatalog::new(vec![weak])
            .unwrap_err()
            .contains("cannot qualify critical evidence")
    );

    let uncontrolled = catalog_entry(
        "critical-uncontrolled-001",
        "acceptance.critical-uncontrolled",
        "oracle.critical-uncontrolled",
        Vec::new(),
        classification(
            ScenarioReviewStatus::Approved,
            RequirementCriticality::Critical,
            OracleClass::ReferenceModel,
            OracleIndependence::IndependentlyDerived,
        ),
    );
    assert!(
        ScenarioCatalog::new(vec![uncontrolled])
            .unwrap_err()
            .contains("requires a negative control")
    );

    let qualified = catalog_entry(
        "critical-qualified-001",
        "acceptance.critical-qualified",
        "oracle.critical-qualified",
        vec![negative_control(
            "control.critical-qualified",
            "mutation.critical-qualified",
            "oracle.critical-qualified",
            "substitute the independently derived result",
        )],
        classification(
            ScenarioReviewStatus::Approved,
            RequirementCriticality::Critical,
            OracleClass::ReferenceModel,
            OracleIndependence::IndependentlyDerived,
        ),
    );
    assert!(ScenarioCatalog::new(vec![qualified]).is_ok());
}

#[test]
fn disputed_status_cannot_bypass_critical_oracle_controls() {
    let entry = catalog_entry(
        "critical-disputed-uncontrolled-001",
        "acceptance.critical-disputed-uncontrolled",
        "oracle.critical-disputed-uncontrolled",
        Vec::new(),
        classification(
            ScenarioReviewStatus::Disputed,
            RequirementCriticality::Critical,
            OracleClass::ReferenceModel,
            OracleIndependence::IndependentlyDerived,
        ),
    );

    assert!(
        ScenarioCatalog::new(vec![entry])
            .unwrap_err()
            .contains("requires a negative control")
    );
}

#[test]
fn disputed_policy_is_auditable_but_cannot_claim_pass_authority() {
    let entry = catalog_entry(
        "required-disputed-001",
        "acceptance.required-disputed",
        "oracle.required-disputed",
        Vec::new(),
        classification(
            ScenarioReviewStatus::Disputed,
            RequirementCriticality::Required,
            OracleClass::Property,
            OracleIndependence::ImplementationCoupled,
        ),
    );
    let catalog = ScenarioCatalog::new(vec![entry]).unwrap();
    let scenario_id = GherkinScenarioId::parse("required-disputed-001").unwrap();

    assert!(catalog.audit_evidence_policy(&scenario_id).is_some());
    assert_eq!(
        catalog.entries()[0].review_status(),
        ScenarioReviewStatus::Disputed
    );
}

pub(super) fn catalog_entry(
    scenario: &str,
    evidence: &str,
    oracle: &str,
    controls: Vec<NegativeControl>,
    classification: CatalogEntryClassification,
) -> ScenarioCatalogEntry {
    let evidence_id = evidence_id(evidence);
    let observation_id = observation_id("scenario.result");
    let policy = ScenarioEvidencePolicy::new(
        evidence_id.clone(),
        oracle_id(oracle),
        vec![observation_id.clone()],
        ObservationSetContract::new(vec![exact_contract(
            observation_id.as_str(),
            ObservationRequirement::Required,
            ObservationUnit::Unitless,
            ObservationValue::Bool(true),
            "catalog-entry-authority",
        )])
        .unwrap(),
        controls
            .into_iter()
            .map(|control| ScenarioNegativeControlBinding::new(control, observation_id.clone()))
            .collect(),
    )
    .unwrap();
    ScenarioCatalogEntry {
        binding: GherkinScenarioBinding::new(
            GherkinScenarioId::parse(scenario).unwrap(),
            RequirementId::parse(format!("runtime.policy.{scenario}")).unwrap(),
            evidence_id,
        ),
        criticality: classification.criticality,
        oracle_class: classification.oracle_class,
        oracle_independence: classification.oracle_independence,
        automation: AutomationMode::Automated,
        clock: ClockControl::Fixed(FixedTimestep::parse("1/60").unwrap()),
        randomness: RandomnessControl::None,
        environment: AcceptanceEnvironment::Headless,
        platform_target: None,
        adapters: BTreeSet::from([ScenarioAdapter::RuntimePlay]),
        capabilities: BTreeSet::new(),
        input_authority: ScenarioInputAuthority::Constructed,
        evidence_policy: policy,
        review_status: classification.review_status,
        reviewed_source_path: Some(PathBuf::from(format!(
            "crates/acacia-acceptance/tests/features/{scenario}.feature"
        ))),
        reviewed_source_digest: Some(EvidenceDigest::from_bytes(scenario.as_bytes())),
    }
}

#[derive(Clone, Copy)]
pub(super) struct CatalogEntryClassification {
    review_status: ScenarioReviewStatus,
    criticality: RequirementCriticality,
    oracle_class: OracleClass,
    oracle_independence: OracleIndependence,
}

pub(super) const fn classification(
    review_status: ScenarioReviewStatus,
    criticality: RequirementCriticality,
    oracle_class: OracleClass,
    oracle_independence: OracleIndependence,
) -> CatalogEntryClassification {
    CatalogEntryClassification {
        review_status,
        criticality,
        oracle_class,
        oracle_independence,
    }
}

fn one_required_contract(id: &str) -> ObservationSetContract {
    ObservationSetContract::new(vec![exact_contract(
        id,
        ObservationRequirement::Required,
        ObservationUnit::Unitless,
        ObservationValue::Bool(true),
        "one-contract-authority",
    )])
    .unwrap()
}

pub(super) fn exact_contract(
    id: &str,
    requirement: ObservationRequirement,
    unit: ObservationUnit,
    value: ObservationValue,
    authority: &str,
) -> ObservationContract {
    ObservationContract::new(
        observation_id(id),
        requirement,
        unit,
        ObservationExpectation::Exact(value),
        ExpectedValueAuthority::reviewed_literal(EvidenceDigest::from_bytes(authority.as_bytes())),
    )
    .unwrap()
}

fn negative_control(
    id: &str,
    mutation: &str,
    oracle: &str,
    mutation_description: &str,
) -> NegativeControl {
    NegativeControl {
        id: control_id(id),
        oracle_id: oracle_id(oracle),
        mutation_id: mutation_id(mutation),
        mutation: mutation_description.to_owned(),
        expected_detection: "the bound oracle observation mismatches".to_owned(),
    }
}

fn bind_control(
    negative_control: NegativeControl,
    oracle_observation_id: &str,
) -> ScenarioNegativeControlBinding {
    ScenarioNegativeControlBinding::new(negative_control, observation_id(oracle_observation_id))
}

pub(super) fn evidence_id(value: &str) -> EvidenceDefinitionId {
    EvidenceDefinitionId::parse(value).unwrap()
}

pub(super) fn oracle_id(value: &str) -> OracleId {
    OracleId::parse(value).unwrap()
}

pub(super) fn observation_id(value: &str) -> ObservationId {
    ObservationId::parse(value).unwrap()
}

fn control_id(value: &str) -> NegativeControlId {
    NegativeControlId::parse(value).unwrap()
}

fn mutation_id(value: &str) -> MutationId {
    MutationId::parse(value).unwrap()
}
