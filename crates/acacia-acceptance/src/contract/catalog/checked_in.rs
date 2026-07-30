use std::{collections::BTreeSet, sync::OnceLock};

use acacia_validation::{
    EvidenceDefinitionId, EvidenceDigest, GherkinScenarioBinding, GherkinScenarioId, MutationId,
    NegativeControl, NegativeControlId, OracleClass, OracleId, OracleIndependence,
    RequirementCriticality, RequirementId,
};

use super::{
    ScenarioCatalog, ScenarioCatalogEntry, ScenarioEvidencePolicy, ScenarioNegativeControlBinding,
    ScenarioReviewStatus,
};
use crate::{
    contract::{
        AcceptanceEnvironment, AutomationMode, ClockControl, FixedTimestep, PlatformTarget,
        RandomnessControl, ScenarioAdapter, ScenarioCapability,
    },
    evidence::{
        ExpectedValueAuthority, ObservationContract, ObservationExpectation, ObservationId,
        ObservationRequirement, ObservationSetContract, ObservationUnit, ObservationValue,
    },
};

mod build_platform;
mod editor;
mod managed_gpu;
mod navigation;
mod runtime_core;
mod runtime_io;

#[must_use]
pub fn checked_in_scenario_catalog() -> &'static ScenarioCatalog {
    static CATALOG: OnceLock<ScenarioCatalog> = OnceLock::new();
    CATALOG.get_or_init(|| {
        let mut entries = Vec::new();
        entries.extend(runtime_core::entries());
        entries.extend(navigation::entries());
        entries.extend(runtime_io::entries());
        entries.extend(editor::entries());
        entries.extend(managed_gpu::entries());
        entries.extend(build_platform::entries());
        assert_eq!(
            entries.len(),
            44,
            "the closed Gherkin catalog has exactly 44 scenario definitions"
        );
        ScenarioCatalog::new(entries).expect("checked-in acceptance scenario catalog is valid")
    })
}

pub(super) struct ScenarioSpec<'a> {
    pub scenario: &'static str,
    pub requirement: &'static str,
    pub criticality: RequirementCriticality,
    pub oracle_class: OracleClass,
    pub independence: OracleIndependence,
    pub clock: ClockSpec,
    pub environment: AcceptanceEnvironment,
    pub platform_target: Option<PlatformTarget>,
    pub adapters: &'a [ScenarioAdapter],
    pub capabilities: &'a [ScenarioCapability],
    pub observations: &'a [ObservationSpec],
    pub controls: &'a [ControlSpec],
}

#[derive(Clone, Copy)]
pub(super) enum ClockSpec {
    None,
    Fixed60,
    Wall,
}

#[derive(Clone, Copy)]
pub(super) struct ObservationSpec {
    pub id: &'static str,
    pub unit: ObservationUnit,
    pub expected: ExpectedSpec,
}

#[derive(Clone, Copy)]
pub(super) enum ExpectedSpec {
    Text(&'static str),
    U64(u64),
    I64(i64),
}

#[derive(Clone, Copy)]
pub(super) struct ControlSpec {
    pub id: &'static str,
    pub mutation_id: &'static str,
    pub observation_id: &'static str,
    pub mutation: &'static str,
    pub expected_detection: &'static str,
}

pub(super) fn entry(spec: ScenarioSpec<'_>) -> ScenarioCatalogEntry {
    let scenario_id =
        GherkinScenarioId::parse(spec.scenario).expect("checked-in scenario ID is valid");
    let requirement_id =
        RequirementId::parse(spec.requirement).expect("checked-in requirement ID is valid");
    let evidence_id = EvidenceDefinitionId::parse(format!("acceptance.{}", spec.scenario))
        .expect("checked-in evidence ID is valid");
    let oracle_id = OracleId::parse(spec.scenario).expect("checked-in oracle ID is valid");
    let contracts = spec
        .observations
        .iter()
        .map(|observation| observation_contract(spec.scenario, *observation))
        .collect::<Vec<_>>();
    let oracle_observation_ids = spec
        .observations
        .iter()
        .map(|observation| {
            ObservationId::parse(observation.id).expect("checked-in observation ID is valid")
        })
        .collect::<Vec<_>>();
    let controls = spec
        .controls
        .iter()
        .map(|control| control_binding(&oracle_id, *control))
        .collect::<Vec<_>>();
    let evidence_policy = ScenarioEvidencePolicy::new(
        evidence_id.clone(),
        oracle_id,
        oracle_observation_ids,
        ObservationSetContract::new(contracts).expect("checked-in observation contract is valid"),
        controls,
    )
    .expect("checked-in evidence policy is valid");
    ScenarioCatalogEntry {
        binding: GherkinScenarioBinding::new(scenario_id, requirement_id, evidence_id),
        criticality: spec.criticality,
        oracle_class: spec.oracle_class,
        oracle_independence: spec.independence,
        automation: AutomationMode::Automated,
        clock: match spec.clock {
            ClockSpec::None => ClockControl::None,
            ClockSpec::Fixed60 => ClockControl::Fixed(
                FixedTimestep::parse("1/60").expect("checked-in timestep is canonical"),
            ),
            ClockSpec::Wall => ClockControl::Wall,
        },
        randomness: RandomnessControl::None,
        environment: spec.environment,
        platform_target: spec.platform_target,
        adapters: spec.adapters.iter().copied().collect::<BTreeSet<_>>(),
        capabilities: spec.capabilities.iter().copied().collect::<BTreeSet<_>>(),
        evidence_policy,
        review_status: ScenarioReviewStatus::Disputed,
        reviewed_source_path: None,
        reviewed_source_digest: None,
    }
}

fn observation_contract(scenario: &str, spec: ObservationSpec) -> ObservationContract {
    let value = match spec.expected {
        ExpectedSpec::Text(value) => ObservationValue::Text(value.to_owned()),
        ExpectedSpec::U64(value) => ObservationValue::U64(value),
        ExpectedSpec::I64(value) => ObservationValue::I64(value),
    };
    let authority_value = match spec.expected {
        ExpectedSpec::Text(value) => format!("text:{value}"),
        ExpectedSpec::U64(value) => format!("u64:{value}"),
        ExpectedSpec::I64(value) => format!("i64:{value}"),
    };
    ObservationContract::new(
        ObservationId::parse(spec.id).expect("checked-in observation ID is valid"),
        ObservationRequirement::Required,
        spec.unit,
        ObservationExpectation::Exact(value),
        ExpectedValueAuthority::reviewed_literal(EvidenceDigest::from_bytes(
            format!(
                "acacia-disputed-policy-literal\0{scenario}\0{}\0{authority_value}",
                spec.id
            )
            .as_bytes(),
        )),
    )
    .expect("checked-in observation contract is valid")
}

fn control_binding(oracle_id: &OracleId, spec: ControlSpec) -> ScenarioNegativeControlBinding {
    ScenarioNegativeControlBinding::new(
        NegativeControl {
            id: NegativeControlId::parse(spec.id).expect("checked-in negative-control ID is valid"),
            oracle_id: oracle_id.clone(),
            mutation_id: MutationId::parse(spec.mutation_id)
                .expect("checked-in mutation ID is valid"),
            mutation: spec.mutation.to_owned(),
            expected_detection: spec.expected_detection.to_owned(),
        },
        ObservationId::parse(spec.observation_id)
            .expect("checked-in control observation ID is valid"),
    )
}

pub(super) const fn text(id: &'static str, expected: &'static str) -> ObservationSpec {
    ObservationSpec {
        id,
        unit: ObservationUnit::Unitless,
        expected: ExpectedSpec::Text(expected),
    }
}

pub(super) const fn count(id: &'static str, expected: u64) -> ObservationSpec {
    ObservationSpec {
        id,
        unit: ObservationUnit::Count,
        expected: ExpectedSpec::U64(expected),
    }
}

pub(super) const fn unsigned(id: &'static str, expected: u64) -> ObservationSpec {
    ObservationSpec {
        id,
        unit: ObservationUnit::Unitless,
        expected: ExpectedSpec::U64(expected),
    }
}

pub(super) const fn bytes(id: &'static str, expected: u64) -> ObservationSpec {
    ObservationSpec {
        id,
        unit: ObservationUnit::Bytes,
        expected: ExpectedSpec::U64(expected),
    }
}

pub(super) const fn frames(id: &'static str, expected: u64) -> ObservationSpec {
    ObservationSpec {
        id,
        unit: ObservationUnit::Frames,
        expected: ExpectedSpec::U64(expected),
    }
}

pub(super) const fn integer(id: &'static str, expected: i64) -> ObservationSpec {
    ObservationSpec {
        id,
        unit: ObservationUnit::Unitless,
        expected: ExpectedSpec::I64(expected),
    }
}

pub(super) const fn pixels(id: &'static str, expected: u64) -> ObservationSpec {
    ObservationSpec {
        id,
        unit: ObservationUnit::Pixels,
        expected: ExpectedSpec::U64(expected),
    }
}

pub(super) const fn world_units(id: &'static str, expected: u64) -> ObservationSpec {
    ObservationSpec {
        id,
        unit: ObservationUnit::WorldUnits,
        expected: ExpectedSpec::U64(expected),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closed_catalog_is_disputed_and_has_exact_policy_cardinality() {
        let entries = checked_in_scenario_catalog().entries();
        assert_eq!(entries.len(), 44);
        assert_eq!(
            entries
                .iter()
                .map(|entry| entry
                    .evidence_policy
                    .observation_contract()
                    .contracts()
                    .len())
                .sum::<usize>(),
            187
        );
        assert_eq!(
            entries
                .iter()
                .map(|entry| entry.evidence_policy.negative_control_bindings().len())
                .sum::<usize>(),
            9
        );
        for entry in entries {
            assert_eq!(entry.review_status(), ScenarioReviewStatus::Disputed);
            assert!(entry.reviewed_source_path.is_none());
            assert!(entry.reviewed_source_digest().is_none());
            assert_eq!(
                entry.evidence_id().as_str(),
                format!("acceptance.{}", entry.scenario_id())
            );
            assert_eq!(
                entry.evidence_policy.oracle_id().as_str(),
                entry.scenario_id().as_str()
            );
        }
    }

    #[test]
    fn disputed_literal_policy_cannot_be_promoted_without_a_reviewed_source() {
        let mut promoted = checked_in_scenario_catalog().entries()[0].clone();
        promoted.review_status = ScenarioReviewStatus::Approved;
        let features = crate::load_features(crate::default_features_path()).unwrap();
        let metadata = crate::validate_feature_metadata(&features).unwrap();
        let scenario = metadata
            .iter()
            .find(|scenario| scenario.scenario_id == *promoted.scenario_id())
            .unwrap();
        let execution_id = scenario.execution_ids().into_iter().next().unwrap();
        let source_digest = EvidenceDigest::from_bytes(b"reviewed source candidate");
        let corpus_digest = EvidenceDigest::from_bytes(b"reviewed corpus candidate");

        assert!(promoted
            .evidence_authority(
                execution_id,
                scenario,
                &scenario.source_path,
                &source_digest,
                &corpus_digest,
            )
            .unwrap_err()
            .contains("approved scenario evidence authority requires a catalog-reviewed source"));
    }

    #[test]
    fn critical_negative_control_bindings_match_the_closed_review_packet() {
        let actual = checked_in_scenario_catalog()
            .entries()
            .iter()
            .flat_map(|entry| entry.evidence_policy.negative_control_bindings())
            .map(|binding| {
                let control = binding.negative_control();
                (
                    control.id.to_string(),
                    control.mutation_id.to_string(),
                    control.oracle_id.to_string(),
                    binding.oracle_observation_id().to_string(),
                )
            })
            .collect::<BTreeSet<_>>();
        let expected = [
            (
                "persistence-corrupt-rollback",
                "runtime-persistence-corrupt-rollback-001",
                "accepts-malformed-slot",
                "load.error-class",
            ),
            (
                "persistence-corrupt-rollback",
                "runtime-persistence-corrupt-rollback-001",
                "commits-live-state",
                "live-state.projection-digest",
            ),
            (
                "persistence-corrupt-rollback",
                "runtime-persistence-corrupt-rollback-001",
                "rewrites-slot",
                "save-slot.digest",
            ),
            (
                "persistence-unsupported-schema-rollback",
                "runtime-persistence-unsupported-schema-rollback-001",
                "accepts-schema-two",
                "load.error-class",
            ),
            (
                "persistence-unsupported-schema-rollback",
                "runtime-persistence-unsupported-schema-rollback-001",
                "commits-live-state",
                "live-state.projection-digest",
            ),
            (
                "persistence-unsupported-schema-rollback",
                "runtime-persistence-unsupported-schema-rollback-001",
                "rewrites-slot",
                "save-slot.digest",
            ),
            (
                "managed-abi-marker",
                "managed-abi-marker-001",
                "wrong-marker",
                "handshake.abi-marker",
            ),
            (
                "managed-abi-marker",
                "managed-abi-marker-001",
                "not-ready",
                "session.readiness",
            ),
            (
                "managed-abi-marker",
                "managed-abi-marker-001",
                "wrong-assembly-provenance",
                "assembly.provenance",
            ),
        ]
        .map(|(scope, oracle, suffix, observation)| {
            (
                format!("control.{scope}.{suffix}"),
                format!("mutation.{scope}.{suffix}"),
                oracle.to_owned(),
                observation.to_owned(),
            )
        })
        .into_iter()
        .collect::<BTreeSet<_>>();

        assert_eq!(actual, expected);
    }
}
