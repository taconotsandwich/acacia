use std::{collections::BTreeMap, fmt};

use serde::{Deserialize, Serialize};

use crate::{
    CatalogCompleteness, EvidenceDefinitionId, MutationId, NegativeControlId, Oracle, OracleClass,
    OracleId, OracleIndependence, OracleStrength, Requirement, RequirementCriticality,
    RequirementId, SourceAuthority, SourceDisposition, SourceUse, VerificationBoundary,
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ValidationCatalog {
    pub scope: String,
    pub completeness: CatalogCompleteness,
    pub requirements: Vec<Requirement>,
}

impl ValidationCatalog {
    pub fn validate(&self) -> Result<(), CatalogValidationError> {
        let mut issues = Vec::new();

        if self.scope.trim().is_empty() {
            issues.push(CatalogIssue::MissingCatalogScope);
        }
        if self.requirements.is_empty() {
            issues.push(CatalogIssue::EmptyCatalog);
        }
        validate_completeness(&self.completeness, &self.requirements, &mut issues);

        let mut id_counts = BTreeMap::<&RequirementId, usize>::new();
        let mut evidence_counts = BTreeMap::<&EvidenceDefinitionId, usize>::new();
        let mut control_counts = BTreeMap::<&NegativeControlId, usize>::new();
        let mut mutation_counts = BTreeMap::<&MutationId, usize>::new();
        let complete = self.completeness.is_complete();
        for requirement in &self.requirements {
            *id_counts.entry(&requirement.id).or_default() += 1;
            for evidence in &requirement.evidence {
                *evidence_counts.entry(&evidence.id).or_default() += 1;
            }
            for control in &requirement.negative_controls {
                *control_counts.entry(&control.id).or_default() += 1;
                *mutation_counts.entry(&control.mutation_id).or_default() += 1;
            }
            validate_requirement(requirement, complete, &mut issues);
        }
        for (id, count) in id_counts {
            if count > 1 {
                issues.push(CatalogIssue::DuplicateRequirementId { id: id.clone() });
            }
        }
        for (id, count) in evidence_counts {
            if count > 1 {
                issues.push(CatalogIssue::DuplicateEvidenceDefinitionId { id: id.clone() });
            }
        }
        for (id, count) in control_counts {
            if count > 1 {
                issues.push(CatalogIssue::DuplicateNegativeControlId { id: id.clone() });
            }
        }
        for (id, count) in mutation_counts {
            if count > 1 {
                issues.push(CatalogIssue::DuplicateMutationId { id: id.clone() });
            }
        }

        if issues.is_empty() {
            Ok(())
        } else {
            Err(CatalogValidationError { issues })
        }
    }

    pub fn requirement(&self, id: &RequirementId) -> Option<&Requirement> {
        self.requirements
            .iter()
            .find(|requirement| requirement.id == *id)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogValidationError {
    issues: Vec<CatalogIssue>,
}

impl CatalogValidationError {
    pub fn issues(&self) -> &[CatalogIssue] {
        &self.issues
    }
}

impl fmt::Display for CatalogValidationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "validation catalog contains {} issue(s)",
            self.issues.len()
        )
    }
}

impl std::error::Error for CatalogValidationError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CatalogIssue {
    MissingCatalogScope,
    EmptyCatalog,
    MissingPartialRationale,
    MissingOmittedScope,
    EmptyCompleteInventory,
    MissingInventorySourceField {
        field: &'static str,
    },
    UntrustedCompleteInventory,
    CompleteInventoryIsNotNormative,
    DuplicateInventoryRequirementId {
        id: RequirementId,
    },
    InventoryRequirementMissingFromCatalog {
        id: RequirementId,
    },
    CatalogRequirementMissingFromInventory {
        id: RequirementId,
    },
    DuplicateRequirementId {
        id: RequirementId,
    },
    MissingRequirementStatement {
        id: RequirementId,
    },
    MissingSourceProvenance {
        id: RequirementId,
    },
    MissingSourceField {
        id: RequirementId,
        source_index: usize,
        field: &'static str,
    },
    UntrustedNormativeRequirementSource {
        id: RequirementId,
        source_index: usize,
    },
    NonacceptedNormativeRequirementSource {
        id: RequirementId,
        source_index: usize,
        disposition: SourceDisposition,
    },
    CompleteRequirementLacksTrustedNormativeSource {
        id: RequirementId,
    },
    MissingOracle {
        id: RequirementId,
    },
    DuplicateOracleId {
        id: RequirementId,
        oracle_id: OracleId,
    },
    MissingOracleField {
        id: RequirementId,
        oracle_index: usize,
        field: &'static str,
    },
    OracleStrengthContradictsClass {
        id: RequirementId,
        oracle_id: OracleId,
        class: OracleClass,
        strength: OracleStrength,
    },
    OracleIndependenceContradictsBoundary {
        id: RequirementId,
        oracle_id: OracleId,
    },
    CriticalRequirementLacksIndependentOracle {
        id: RequirementId,
    },
    CriticalRequirementLacksQualifiedOracle {
        id: RequirementId,
    },
    MissingEvidenceDefinition {
        id: RequirementId,
    },
    CompleteRequirementLacksRequiredEvidence {
        id: RequirementId,
    },
    DuplicateEvidenceDefinitionId {
        id: EvidenceDefinitionId,
    },
    MissingEvidenceField {
        id: RequirementId,
        evidence_index: usize,
        field: &'static str,
    },
    EvidenceReferencesUnknownOracle {
        id: RequirementId,
        evidence_id: EvidenceDefinitionId,
        oracle_id: OracleId,
    },
    CriticalRequirementLacksNegativeControl {
        id: RequirementId,
    },
    DuplicateNegativeControlId {
        id: NegativeControlId,
    },
    DuplicateMutationId {
        id: MutationId,
    },
    MissingNegativeControlField {
        id: RequirementId,
        control_index: usize,
        field: &'static str,
    },
    NegativeControlReferencesUnknownOracle {
        id: RequirementId,
        control_id: NegativeControlId,
        oracle_id: OracleId,
    },
    NegativeControlOracleLacksEvidence {
        id: RequirementId,
        control_id: NegativeControlId,
        oracle_id: OracleId,
    },
    CriticalNegativeControlUsesUnqualifiedOracle {
        id: RequirementId,
        control_id: NegativeControlId,
        oracle_id: OracleId,
    },
}

fn validate_completeness(
    completeness: &CatalogCompleteness,
    requirements: &[Requirement],
    issues: &mut Vec<CatalogIssue>,
) {
    match completeness {
        CatalogCompleteness::Partial {
            rationale,
            omitted_scopes,
        } => {
            if rationale.trim().is_empty() {
                issues.push(CatalogIssue::MissingPartialRationale);
            }
            if omitted_scopes.is_empty()
                || omitted_scopes.iter().any(|scope| scope.trim().is_empty())
            {
                issues.push(CatalogIssue::MissingOmittedScope);
            }
        }
        CatalogCompleteness::Complete { inventory } => {
            for (field, value) in [
                ("origin", inventory.provenance.origin.as_str()),
                ("revision", inventory.provenance.revision.as_str()),
                ("document", inventory.provenance.document.as_str()),
                ("locator", inventory.provenance.locator.as_str()),
            ] {
                if value.trim().is_empty() {
                    issues.push(CatalogIssue::MissingInventorySourceField { field });
                }
            }
            if inventory.provenance.authority == SourceAuthority::UntrustedCandidate {
                issues.push(CatalogIssue::UntrustedCompleteInventory);
            }
            if inventory.provenance.source_use != SourceUse::Normative {
                issues.push(CatalogIssue::CompleteInventoryIsNotNormative);
            }
            if inventory.expected_requirement_ids.is_empty() {
                issues.push(CatalogIssue::EmptyCompleteInventory);
            }

            let mut inventory_counts = BTreeMap::<&RequirementId, usize>::new();
            for id in &inventory.expected_requirement_ids {
                *inventory_counts.entry(id).or_default() += 1;
            }
            for (id, count) in &inventory_counts {
                if *count > 1 {
                    issues
                        .push(CatalogIssue::DuplicateInventoryRequirementId { id: (*id).clone() });
                }
            }

            let requirement_ids = requirements
                .iter()
                .map(|requirement| &requirement.id)
                .collect::<std::collections::BTreeSet<_>>();
            for id in inventory_counts.keys() {
                if !requirement_ids.contains(id) {
                    issues.push(CatalogIssue::InventoryRequirementMissingFromCatalog {
                        id: (*id).clone(),
                    });
                }
            }
            for id in requirement_ids {
                if !inventory_counts.contains_key(id) {
                    issues.push(CatalogIssue::CatalogRequirementMissingFromInventory {
                        id: id.clone(),
                    });
                }
            }
        }
    }
}

fn validate_requirement(
    requirement: &Requirement,
    complete_catalog: bool,
    issues: &mut Vec<CatalogIssue>,
) {
    if requirement.statement.trim().is_empty() {
        issues.push(CatalogIssue::MissingRequirementStatement {
            id: requirement.id.clone(),
        });
    }

    if requirement.sources.is_empty() {
        issues.push(CatalogIssue::MissingSourceProvenance {
            id: requirement.id.clone(),
        });
    }
    for (source_index, source) in requirement.sources.iter().enumerate() {
        for (field, value) in [
            ("origin", source.origin.as_str()),
            ("revision", source.revision.as_str()),
            ("document", source.document.as_str()),
            ("locator", source.locator.as_str()),
        ] {
            if value.trim().is_empty() {
                issues.push(CatalogIssue::MissingSourceField {
                    id: requirement.id.clone(),
                    source_index,
                    field,
                });
            }
        }
        if complete_catalog
            && source.source_use == SourceUse::Normative
            && !source.authority.is_trusted()
        {
            issues.push(CatalogIssue::UntrustedNormativeRequirementSource {
                id: requirement.id.clone(),
                source_index,
            });
        }
        if source.source_use == SourceUse::Normative
            && source.disposition != SourceDisposition::Accepted
        {
            issues.push(CatalogIssue::NonacceptedNormativeRequirementSource {
                id: requirement.id.clone(),
                source_index,
                disposition: source.disposition,
            });
        }
    }
    if complete_catalog
        && !requirement.sources.iter().any(|source| {
            source.source_use == SourceUse::Normative
                && source.authority.is_trusted()
                && source.disposition == SourceDisposition::Accepted
        })
    {
        issues.push(
            CatalogIssue::CompleteRequirementLacksTrustedNormativeSource {
                id: requirement.id.clone(),
            },
        );
    }

    if requirement.oracles.is_empty() {
        issues.push(CatalogIssue::MissingOracle {
            id: requirement.id.clone(),
        });
    }
    let mut oracle_counts = BTreeMap::<&OracleId, usize>::new();
    for (oracle_index, oracle) in requirement.oracles.iter().enumerate() {
        *oracle_counts.entry(&oracle.id).or_default() += 1;
        if oracle.description.trim().is_empty() {
            issues.push(CatalogIssue::MissingOracleField {
                id: requirement.id.clone(),
                oracle_index,
                field: "description",
            });
        }
        let weak_semantic_class = matches!(
            oracle.class,
            OracleClass::Property
                | OracleClass::RoundTrip
                | OracleClass::StructuralInspection
                | OracleClass::RegressionSnapshot
        );
        if (weak_semantic_class && oracle.strength.qualifies_critical())
            || (oracle.class == OracleClass::BoundedModelCheck
                && oracle.strength != OracleStrength::Proof)
        {
            issues.push(CatalogIssue::OracleStrengthContradictsClass {
                id: requirement.id.clone(),
                oracle_id: oracle.id.clone(),
                class: oracle.class,
                strength: oracle.strength,
            });
        }
        if oracle.boundary == VerificationBoundary::ImplementationInternal
            && oracle.independence != OracleIndependence::ImplementationCoupled
        {
            issues.push(CatalogIssue::OracleIndependenceContradictsBoundary {
                id: requirement.id.clone(),
                oracle_id: oracle.id.clone(),
            });
        }
    }
    for (oracle_id, count) in oracle_counts {
        if count > 1 {
            issues.push(CatalogIssue::DuplicateOracleId {
                id: requirement.id.clone(),
                oracle_id: oracle_id.clone(),
            });
        }
    }

    if requirement.evidence.is_empty() {
        issues.push(CatalogIssue::MissingEvidenceDefinition {
            id: requirement.id.clone(),
        });
    }
    if complete_catalog
        && !requirement
            .evidence
            .iter()
            .any(|evidence| evidence.required)
    {
        issues.push(CatalogIssue::CompleteRequirementLacksRequiredEvidence {
            id: requirement.id.clone(),
        });
    }
    for (evidence_index, evidence) in requirement.evidence.iter().enumerate() {
        if evidence.environment.trim().is_empty() {
            issues.push(CatalogIssue::MissingEvidenceField {
                id: requirement.id.clone(),
                evidence_index,
                field: "environment",
            });
        }
        if !requirement
            .oracles
            .iter()
            .any(|oracle| oracle.id == evidence.oracle_id)
        {
            issues.push(CatalogIssue::EvidenceReferencesUnknownOracle {
                id: requirement.id.clone(),
                evidence_id: evidence.id.clone(),
                oracle_id: evidence.oracle_id.clone(),
            });
        }
    }

    if requirement.criticality == RequirementCriticality::Critical {
        if !requirement
            .oracles
            .iter()
            .any(|oracle| oracle.independence != OracleIndependence::ImplementationCoupled)
        {
            issues.push(CatalogIssue::CriticalRequirementLacksIndependentOracle {
                id: requirement.id.clone(),
            });
        }
        if !requirement.oracles.iter().any(|oracle| {
            oracle.independence.is_independent()
                && oracle.strength.qualifies_critical()
                && oracle.boundary.qualifies_critical()
                && !matches!(
                    oracle.class,
                    OracleClass::Property
                        | OracleClass::RoundTrip
                        | OracleClass::StructuralInspection
                        | OracleClass::RegressionSnapshot
                )
        }) {
            issues.push(CatalogIssue::CriticalRequirementLacksQualifiedOracle {
                id: requirement.id.clone(),
            });
        }
        if requirement.negative_controls.is_empty() {
            issues.push(CatalogIssue::CriticalRequirementLacksNegativeControl {
                id: requirement.id.clone(),
            });
        }
    }

    for (control_index, control) in requirement.negative_controls.iter().enumerate() {
        for (field, value) in [
            ("mutation", control.mutation.as_str()),
            ("expected_detection", control.expected_detection.as_str()),
        ] {
            if value.trim().is_empty() {
                issues.push(CatalogIssue::MissingNegativeControlField {
                    id: requirement.id.clone(),
                    control_index,
                    field,
                });
            }
        }
        let Some(oracle) = requirement
            .oracles
            .iter()
            .find(|oracle| oracle.id == control.oracle_id)
        else {
            issues.push(CatalogIssue::NegativeControlReferencesUnknownOracle {
                id: requirement.id.clone(),
                control_id: control.id.clone(),
                oracle_id: control.oracle_id.clone(),
            });
            continue;
        };
        if !requirement
            .evidence
            .iter()
            .any(|evidence| evidence.oracle_id == control.oracle_id)
        {
            issues.push(CatalogIssue::NegativeControlOracleLacksEvidence {
                id: requirement.id.clone(),
                control_id: control.id.clone(),
                oracle_id: control.oracle_id.clone(),
            });
        }
        if requirement.criticality == RequirementCriticality::Critical
            && !oracle_qualifies_critical(oracle)
        {
            issues.push(CatalogIssue::CriticalNegativeControlUsesUnqualifiedOracle {
                id: requirement.id.clone(),
                control_id: control.id.clone(),
                oracle_id: control.oracle_id.clone(),
            });
        }
    }
}

fn oracle_qualifies_critical(oracle: &Oracle) -> bool {
    oracle.independence.is_independent()
        && oracle.strength.qualifies_critical()
        && oracle.boundary.qualifies_critical()
        && !matches!(
            oracle.class,
            OracleClass::Property
                | OracleClass::RoundTrip
                | OracleClass::StructuralInspection
                | OracleClass::RegressionSnapshot
        )
}
