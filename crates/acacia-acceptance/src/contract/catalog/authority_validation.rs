use acacia_validation::{OracleClass, OracleIndependence};

use super::ScenarioCatalogEntry;
use crate::{
    AutomationMode, ScenarioMetadata,
    evidence::{ExpectedValueAuthority, ExpectedValueAuthorityKind, ObservationExpectation},
};

pub(super) fn validate_oracle_authority(entry: &ScenarioCatalogEntry) -> Result<(), String> {
    for observation_id in entry.evidence_policy.oracle_observation_ids() {
        let contract = entry
            .evidence_policy
            .observation_contract()
            .contract(observation_id)
            .expect("oracle observation IDs retain exact contracts");
        let authority_kind = contract.authority().map(ExpectedValueAuthority::kind);
        if entry.automation == AutomationMode::Automated
            && (entry.oracle_independence == OracleIndependence::IndependentHumanJudgment
                || authority_kind == Some(ExpectedValueAuthorityKind::HumanJudgmentArtifact))
        {
            return Err(format!(
                "automated scenario `{}` cannot use human-judgment oracle observation \
                 `{observation_id}`",
                entry.scenario_id()
            ));
        }
        let valid = match entry.oracle_independence {
            OracleIndependence::ImplementationCoupled => true,
            OracleIndependence::IndependentlyDerived => {
                !matches!(
                    contract.expectation(),
                    ObservationExpectation::MatchesObservation(_)
                ) && matches!(
                    authority_kind,
                    Some(
                        ExpectedValueAuthorityKind::ReviewedLiteral
                            | ExpectedValueAuthorityKind::FixtureArtifact
                            | ExpectedValueAuthorityKind::IndependentArtifact
                    )
                )
            }
            OracleIndependence::ExternalAuthority => {
                authority_kind == Some(ExpectedValueAuthorityKind::ExternalArtifact)
            }
            OracleIndependence::IndependentHumanJudgment => {
                authority_kind == Some(ExpectedValueAuthorityKind::HumanJudgmentArtifact)
            }
        };
        if !valid {
            return Err(format!(
                "scenario `{}` labels oracle observation `{observation_id}` as `{}` but its \
                 expected-value authority is {authority_kind:?}",
                entry.scenario_id(),
                independence_name(entry.oracle_independence)
            ));
        }
    }
    Ok(())
}

pub(super) fn oracle_class_qualifies_critical(oracle_class: OracleClass) -> bool {
    !matches!(
        oracle_class,
        OracleClass::Property
            | OracleClass::RoundTrip
            | OracleClass::StructuralInspection
            | OracleClass::RegressionSnapshot
            | OracleClass::HumanReview
    )
}

pub(super) fn metadata_location(metadata: &ScenarioMetadata) -> String {
    let path = metadata
        .source_path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("<unknown>");
    format!("{path}:{}", metadata.source_line)
}

const fn independence_name(independence: OracleIndependence) -> &'static str {
    match independence {
        OracleIndependence::ImplementationCoupled => "implementation-coupled",
        OracleIndependence::IndependentlyDerived => "independently-derived",
        OracleIndependence::ExternalAuthority => "external-authority",
        OracleIndependence::IndependentHumanJudgment => "independent-human-judgment",
    }
}
