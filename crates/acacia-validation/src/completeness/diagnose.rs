use std::collections::{BTreeMap, BTreeSet};

use crate::{
    EvidenceDefinitionId, OracleClass, Requirement, RequirementCriticality, RequirementId,
    SourceDisposition, SourceUse, ValidationCatalog, VerificationBoundary,
};

use super::{CompletenessFinding, CompletenessInventory, CompletenessReport, CompletenessSubject};

#[derive(Clone, Copy, Debug, Default)]
pub struct CompletenessRatchet;

impl CompletenessRatchet {
    #[must_use]
    pub fn diagnose(
        catalog: &ValidationCatalog,
        inventory: &CompletenessInventory,
    ) -> CompletenessReport {
        let mut findings = BTreeSet::new();
        match catalog.digest() {
            Ok(actual_catalog_digest) if &actual_catalog_digest != inventory.catalog_digest() => {
                findings.insert(CompletenessFinding::CatalogDigestMismatch {
                    inventory_catalog_digest: inventory.catalog_digest().clone(),
                    actual_catalog_digest,
                });
            }
            Ok(_) => {}
            Err(_) => {
                findings.insert(CompletenessFinding::InvalidCatalog);
            }
        }
        if !catalog.completeness.is_complete() {
            findings.insert(CompletenessFinding::CatalogDeclaresPartialCoverage);
        }
        diagnose_exclusions(inventory, &mut findings);
        diagnose_workspace_coverage(inventory, &mut findings);
        diagnose_configurations(inventory, &mut findings);
        diagnose_evidence(catalog, inventory, &mut findings);
        diagnose_requirements(catalog, &mut findings);
        CompletenessReport {
            findings: findings.into_iter().collect(),
        }
    }
}

fn diagnose_exclusions(
    inventory: &CompletenessInventory,
    findings: &mut BTreeSet<CompletenessFinding>,
) {
    for exclusion in &inventory.exclusions {
        if exclusion.rationale.trim().is_empty() {
            findings.insert(CompletenessFinding::ExclusionWithoutRationale {
                subject: exclusion.subject.clone(),
            });
        }
    }
}

fn diagnose_workspace_coverage(
    inventory: &CompletenessInventory,
    findings: &mut BTreeSet<CompletenessFinding>,
) {
    let mapped = inventory
        .coverage
        .iter()
        .filter(|mapping| !mapping.evidence_ids.is_empty())
        .map(|mapping| &mapping.subject)
        .collect::<BTreeSet<_>>();
    let excluded = inventory
        .exclusions
        .iter()
        .filter(|exclusion| !exclusion.rationale.trim().is_empty())
        .filter_map(|exclusion| match &exclusion.subject {
            CompletenessSubject::Workspace(subject) => Some(subject),
            CompletenessSubject::Configuration(_) => None,
        })
        .collect::<BTreeSet<_>>();

    for subject in &inventory.workspace_subjects {
        if !mapped.contains(subject) && !excluded.contains(subject) {
            findings.insert(CompletenessFinding::UnmappedWorkspaceSubject {
                subject: subject.clone(),
            });
        }
    }
}

fn diagnose_configurations(
    inventory: &CompletenessInventory,
    findings: &mut BTreeSet<CompletenessFinding>,
) {
    for configuration in &inventory.configurations {
        if !configuration.reachable {
            findings.insert(CompletenessFinding::UnreachableConfiguration {
                configuration: configuration.identity.clone(),
            });
        }
    }
}

fn diagnose_evidence(
    catalog: &ValidationCatalog,
    inventory: &CompletenessInventory,
    findings: &mut BTreeSet<CompletenessFinding>,
) {
    let mut declarations = BTreeMap::<&EvidenceDefinitionId, BTreeSet<&RequirementId>>::new();
    for requirement in &catalog.requirements {
        for evidence in &requirement.evidence {
            declarations
                .entry(&evidence.id)
                .or_default()
                .insert(&requirement.id);
        }
    }
    let registered = inventory
        .evidence
        .iter()
        .map(|evidence| &evidence.id)
        .collect::<BTreeSet<_>>();

    for registration in &inventory.evidence {
        let valid = registration.requirement_id.as_ref().is_some_and(|id| {
            declarations
                .get(&registration.id)
                .is_some_and(|requirements| requirements.len() == 1 && requirements.contains(id))
        });
        if !valid {
            findings.insert(CompletenessFinding::EvidenceWithoutRequirement {
                evidence_id: registration.id.clone(),
                declared_requirement: registration.requirement_id.clone(),
            });
        }
    }
    for (evidence_id, requirements) in &declarations {
        if requirements.len() != 1 {
            continue;
        }
        let requirement_id = (*requirements
            .iter()
            .next()
            .expect("a single declaration has one requirement"))
        .clone();
        let exact_registration_count = inventory
            .evidence
            .iter()
            .filter(|registration| {
                &registration.id == *evidence_id
                    && registration.requirement_id.as_ref() == Some(&requirement_id)
            })
            .count();
        if exact_registration_count != 1 {
            findings.insert(CompletenessFinding::CatalogEvidenceUnregistered {
                evidence_id: (*evidence_id).clone(),
                requirement_id,
            });
        }
    }
    for mapping in &inventory.coverage {
        for evidence_id in &mapping.evidence_ids {
            if !registered.contains(evidence_id) {
                findings.insert(CompletenessFinding::EvidenceWithoutRequirement {
                    evidence_id: evidence_id.clone(),
                    declared_requirement: None,
                });
            }
        }
    }
}

fn diagnose_requirements(
    catalog: &ValidationCatalog,
    findings: &mut BTreeSet<CompletenessFinding>,
) {
    for requirement in &catalog.requirements {
        if requirement_is_accepted(requirement) {
            if !requirement
                .oracles
                .iter()
                .any(|oracle| oracle.boundary != VerificationBoundary::ImplementationInternal)
            {
                findings.insert(CompletenessFinding::AcceptedRequirementWithoutBoundary {
                    requirement_id: requirement.id.clone(),
                });
            }
            if !requirement.oracles.is_empty()
                && requirement
                    .oracles
                    .iter()
                    .all(|oracle| oracle.class == OracleClass::RegressionSnapshot)
            {
                findings.insert(CompletenessFinding::SnapshotOnlySemanticClaim {
                    requirement_id: requirement.id.clone(),
                });
            }
        }
        if requirement.criticality == RequirementCriticality::Critical
            && !requirement
                .oracles
                .iter()
                .any(|oracle| oracle.independence.is_independent())
        {
            findings.insert(CompletenessFinding::CriticalClaimWithoutIndependentOracle {
                requirement_id: requirement.id.clone(),
            });
        }
    }
}

fn requirement_is_accepted(requirement: &Requirement) -> bool {
    requirement.sources.iter().any(|source| {
        source.source_use == SourceUse::Normative
            && source.disposition == SourceDisposition::Accepted
    })
}
