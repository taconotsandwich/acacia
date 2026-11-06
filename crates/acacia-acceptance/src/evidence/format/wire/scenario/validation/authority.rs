use acacia_validation::{EvidenceDigest, OracleIndependence, RequirementCriticality};

use super::{
    WireDeclaredClock, WireDeclaredControls, WireDeclaredRandomness, WireReviewStatus,
    WireScenarioAuthority, WireScenarioBody, WireScenarioMetadata, platform::adapter_to_domain,
};

pub(super) fn validate(value: &WireScenarioBody) -> Result<(), String> {
    validate_parts(&value.metadata, &value.declared_controls, &value.authority)
}

pub(super) fn validate_parts(
    metadata: &WireScenarioMetadata,
    controls: &WireDeclaredControls,
    authority: &WireScenarioAuthority,
) -> Result<(), String> {
    if expected_digest(metadata, controls, authority) == authority.authority_digest {
        Ok(())
    } else {
        Err("scenario authority digest does not match its carried metadata and policy".to_owned())
    }
}

pub(super) fn expected_digest(
    metadata: &WireScenarioMetadata,
    controls: &WireDeclaredControls,
    authority: &WireScenarioAuthority,
) -> EvidenceDigest {
    let mut encoded = Vec::new();
    push_text(&mut encoded, "acacia-scenario-evidence-authority");
    push_text(&mut encoded, &metadata.execution.scenario_id);
    push_text(
        &mut encoded,
        metadata.execution.case_id.as_deref().unwrap_or_default(),
    );
    push_text(&mut encoded, metadata.requirement_id.as_str());
    push_text(&mut encoded, criticality_name(metadata.criticality));
    push_text(&mut encoded, metadata.oracle_class.as_str());
    push_text(
        &mut encoded,
        independence_name(metadata.oracle_independence),
    );
    push_text(&mut encoded, metadata.automation.as_str());
    push_text(&mut encoded, &clock_field(controls.clock));
    push_text(&mut encoded, &randomness_field(controls.randomness));
    push_text(&mut encoded, metadata.environment.as_str());
    push_text(
        &mut encoded,
        metadata
            .platform_target
            .map_or("", |target| target.as_str()),
    );
    push_count(&mut encoded, controls.adapters.len());
    for adapter in &controls.adapters {
        push_text(&mut encoded, adapter_to_domain(*adapter).as_str());
    }
    push_count(&mut encoded, controls.capabilities.len());
    for capability in &controls.capabilities {
        push_text(&mut encoded, capability.to_domain().as_str());
    }
    push_text(&mut encoded, authority.policy_digest.as_str());
    push_text(
        &mut encoded,
        match authority.review_status {
            WireReviewStatus::Approved => "approved",
            WireReviewStatus::Disputed => "disputed",
        },
    );
    push_text(&mut encoded, &metadata.reviewed_source_path);
    push_text(&mut encoded, authority.reviewed_source_digest.as_str());
    push_text(&mut encoded, authority.feature_corpus_digest.as_str());
    EvidenceDigest::from_bytes(&encoded)
}

fn clock_field(value: WireDeclaredClock) -> String {
    match value {
        WireDeclaredClock::None => "none".to_owned(),
        WireDeclaredClock::Fixed {
            numerator,
            denominator,
        } => format!("timestep:{numerator}/{denominator}"),
        WireDeclaredClock::Wall => "wall".to_owned(),
    }
}

fn randomness_field(value: WireDeclaredRandomness) -> String {
    match value {
        WireDeclaredRandomness::None => "none".to_owned(),
        WireDeclaredRandomness::Seed(seed) => format!("seed:{seed}"),
    }
}

const fn criticality_name(value: RequirementCriticality) -> &'static str {
    match value {
        RequirementCriticality::Advisory => "advisory",
        RequirementCriticality::Required => "required",
        RequirementCriticality::Critical => "critical",
    }
}

const fn independence_name(value: OracleIndependence) -> &'static str {
    match value {
        OracleIndependence::ImplementationCoupled => "implementation-coupled",
        OracleIndependence::IndependentlyDerived => "independently-derived",
        OracleIndependence::ExternalAuthority => "external-authority",
        OracleIndependence::IndependentHumanJudgment => "independent-human-judgment",
    }
}

fn push_count(encoded: &mut Vec<u8>, count: usize) {
    encoded.extend_from_slice(&(count as u64).to_be_bytes());
}

fn push_text(encoded: &mut Vec<u8>, value: &str) {
    push_count(encoded, value.len());
    encoded.extend_from_slice(value.as_bytes());
}
