use std::collections::BTreeSet;

use acacia_validation::{CatalogProjection, EvidenceRegistration};

pub(super) fn bound_evidence_registrations(
    projection: &CatalogProjection,
) -> Result<Vec<EvidenceRegistration>, String> {
    let bound_ids = projection
        .verifier_steps()
        .iter()
        .flat_map(|step| step.evidence_ids.iter().cloned())
        .collect::<BTreeSet<_>>();
    bound_ids
        .into_iter()
        .map(|evidence_id| {
            let definition = projection.evidence().get(&evidence_id).ok_or_else(|| {
                format!("projected verifier evidence `{evidence_id}` has no catalog definition")
            })?;
            Ok(EvidenceRegistration::new(
                evidence_id,
                Some(definition.requirement_id.clone()),
            ))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use acacia_validation::{
        CatalogCompleteness, CompletenessFindingKind, CompletenessInventory, CompletenessRatchet,
        EvidenceDefinitionId, Oracle, OracleClass, OracleId, OracleIndependence, OracleStrength,
        RequiredEvidence, Requirement, RequirementCriticality, RequirementId, SourceAuthority,
        SourceDisposition, SourceProvenance, SourceUse, ValidationCatalog, VerificationBoundary,
        VerifierCommand, VerifierStepBinding,
    };

    use super::*;

    #[test]
    fn optional_unbound_catalog_evidence_stays_unregistered() {
        let catalog = catalog();
        let projection =
            CatalogProjection::build(&catalog, vec![bound_step()], Vec::new()).unwrap();
        let registrations = bound_evidence_registrations(&projection).unwrap();
        assert_eq!(registrations.len(), 1);
        assert_eq!(registrations[0].id(), &evidence_id("formal.fixture.bound"));

        let inventory = CompletenessInventory::new(
            catalog.digest().unwrap(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            registrations,
            Vec::new(),
        );
        let report = CompletenessRatchet::diagnose(&catalog, &inventory);
        assert_eq!(
            report.count(CompletenessFindingKind::CatalogEvidenceUnregistered),
            1
        );
        assert_eq!(
            report.count(CompletenessFindingKind::EvidenceWithoutRequirement),
            0
        );
    }

    fn catalog() -> ValidationCatalog {
        ValidationCatalog {
            scope: "bound evidence registration fixture".to_owned(),
            completeness: CatalogCompleteness::Partial {
                rationale: "focused completeness fixture".to_owned(),
                omitted_scopes: vec!["unrelated requirements".to_owned()],
            },
            requirements: vec![Requirement {
                id: requirement_id(),
                statement: "Only evidence with an executing verifier binding is registered."
                    .to_owned(),
                criticality: RequirementCriticality::Required,
                sources: vec![SourceProvenance {
                    origin: "repository".to_owned(),
                    revision: "fixture".to_owned(),
                    document: "formal inventory".to_owned(),
                    locator: "bound evidence".to_owned(),
                    authority: SourceAuthority::RepositoryContract,
                    source_use: SourceUse::Normative,
                    disposition: SourceDisposition::Accepted,
                }],
                oracles: vec![Oracle {
                    id: oracle_id(),
                    class: OracleClass::StateTransition,
                    independence: OracleIndependence::IndependentlyDerived,
                    strength: OracleStrength::Independent,
                    boundary: VerificationBoundary::IndependentReference,
                    description: "A fixture oracle independent of the registration logic."
                        .to_owned(),
                }],
                evidence: vec![
                    RequiredEvidence {
                        id: evidence_id("formal.fixture.bound"),
                        oracle_id: oracle_id(),
                        environment: "headless".to_owned(),
                        required: true,
                    },
                    RequiredEvidence {
                        id: evidence_id("formal.fixture.optional"),
                        oracle_id: oracle_id(),
                        environment: "headless".to_owned(),
                        required: false,
                    },
                ],
                negative_controls: Vec::new(),
            }],
        }
    }

    fn bound_step() -> VerifierStepBinding {
        VerifierStepBinding {
            step_id: "fixture.bound-step".to_owned(),
            command: VerifierCommand {
                program: "fixture-runner".to_owned(),
                args: Vec::new(),
                environment: BTreeMap::new(),
                working_directory: "<workspace>".to_owned(),
            },
            evidence_ids: vec![evidence_id("formal.fixture.bound")],
            inputs: Vec::new(),
        }
    }

    fn requirement_id() -> RequirementId {
        RequirementId::parse("ac.fixture.bound-evidence").unwrap()
    }

    fn evidence_id(value: &str) -> EvidenceDefinitionId {
        EvidenceDefinitionId::parse(value).unwrap()
    }

    fn oracle_id() -> OracleId {
        OracleId::parse("bound-evidence-reference").unwrap()
    }
}
