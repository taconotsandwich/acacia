use std::collections::{BTreeMap, BTreeSet};

use acacia_validation::{
    CatalogCompleteness, Oracle, OracleClass, OracleId, OracleIndependence, OracleStrength,
    RequiredEvidence, Requirement, RequirementCriticality, RequirementId, RequirementInventory,
    SourceAuthority, SourceDisposition, SourceProvenance, SourceUse, ValidationCatalog,
    VerificationBoundary, acceptance_summary::AcceptanceSummary,
};

use super::bindings::{CatalogEvidenceRecord, formal_evidence_domain};

const CATALOG_REVISION: &str = "acacia-dev-formal-registry-v1";

struct DomainDefinition {
    id: &'static str,
    subject: &'static str,
}

const DOMAINS: &[DomainDefinition] = &[
    DomainDefinition {
        id: "kani",
        subject: "bounded classification proof contracts and their explicit assumptions",
    },
    DomainDefinition {
        id: "acceptance",
        subject: "deterministic acceptance contracts",
    },
    DomainDefinition {
        id: "animation",
        subject: "animation authoring workflow contracts",
    },
    DomainDefinition {
        id: "behavior",
        subject: "behavior lifecycle contracts",
    },
    DomainDefinition {
        id: "breadth",
        subject: "workspace breadth contracts",
    },
    DomainDefinition {
        id: "coreclr",
        subject: "managed runtime and CoreCLR contracts",
    },
    DomainDefinition {
        id: "dogfood",
        subject: "isolated dogfood contracts",
    },
    DomainDefinition {
        id: "editor",
        subject: "editor workflow contracts",
    },
    DomainDefinition {
        id: "fast",
        subject: "baseline repository contracts",
    },
    DomainDefinition {
        id: "gpu",
        subject: "required GPU contracts",
    },
    DomainDefinition {
        id: "input",
        subject: "input route contracts",
    },
    DomainDefinition {
        id: "isolation",
        subject: "feature-isolated contracts",
    },
    DomainDefinition {
        id: "net",
        subject: "network transport contracts",
    },
    DomainDefinition {
        id: "physics",
        subject: "physics backend contracts",
    },
    DomainDefinition {
        id: "player",
        subject: "packaged Player runtime contracts",
    },
    DomainDefinition {
        id: "quality",
        subject: "repository quality contracts",
    },
    DomainDefinition {
        id: "release",
        subject: "release and packaging contracts",
    },
    DomainDefinition {
        id: "replay",
        subject: "route and replay contracts",
    },
    DomainDefinition {
        id: "tilemap",
        subject: "tilemap behavior contracts",
    },
    DomainDefinition {
        id: "tween",
        subject: "tween lifecycle, allocation and managed bridge contracts",
    },
    DomainDefinition {
        id: "ui-doc",
        subject: "UI document contracts",
    },
    DomainDefinition {
        id: "ui-mac",
        subject: "macOS graphical-session contracts",
    },
    DomainDefinition {
        id: "video",
        subject: "video playback contracts",
    },
    DomainDefinition {
        id: "viewport",
        subject: "viewport behavior contracts",
    },
    DomainDefinition {
        id: "web",
        subject: "browser runtime contracts",
    },
];

#[cfg(test)]
pub(crate) fn live_catalog() -> Result<ValidationCatalog, String> {
    let root = acacia_dev_support::workspace_root()?;
    let steps = acacia_dev_catalog::step_catalog::catalog_steps(&root)?;
    live_catalog_with_summary(
        super::bindings::catalog_evidence_records(&steps)?,
        &test_acceptance_summary(),
    )
}

/// A fixed acceptance summary for tests, which then need not review the
/// feature corpus.
#[cfg(test)]
pub(crate) fn test_acceptance_summary() -> AcceptanceSummary {
    AcceptanceSummary {
        acceptance_digest: acacia_validation::EvidenceDigest::from_bytes(b"acceptance catalog"),
        feature_corpus_digest: acacia_validation::EvidenceDigest::from_bytes(b"feature corpus"),
        definitions: 57,
        executions: 85,
    }
}

/// The formal catalog of these evidence records, with the exported summary
/// of the reviewed acceptance corpus folded into its acceptance requirement.
pub(super) fn live_catalog_with_summary(
    records: Vec<CatalogEvidenceRecord>,
    acceptance: &AcceptanceSummary,
) -> Result<ValidationCatalog, String> {
    let mut verifier = catalog_from_records(records)?;
    let acceptance_requirement = verifier
        .requirements
        .iter_mut()
        .find(|requirement| requirement.id.as_str() == "testing.verifier.acceptance")
        .ok_or_else(|| "live formal catalog has no acceptance verifier requirement".to_owned())?;
    acceptance_requirement.sources.push(SourceProvenance {
        origin: "acacia reviewed feature corpus".to_owned(),
        revision: acceptance.acceptance_digest.to_string(),
        document: "crates/acacia-acceptance/tests/features".to_owned(),
        locator: format!(
            "approved definitions={}; expanded executions={}; feature-corpus={}",
            acceptance.definitions, acceptance.executions, acceptance.feature_corpus_digest
        ),
        authority: SourceAuthority::RepositoryContract,
        source_use: SourceUse::Normative,
        disposition: SourceDisposition::Accepted,
    });
    if let CatalogCompleteness::Complete { inventory } = &mut verifier.completeness {
        inventory.provenance.revision = format!(
            "{CATALOG_REVISION}+acceptance={}",
            acceptance.acceptance_digest
        );
    }
    verifier
        .validate()
        .map_err(|error| format!("live release formal catalog is invalid: {error}"))?;
    Ok(verifier)
}

#[cfg(test)]
pub(crate) fn declared_domain_ids() -> BTreeSet<&'static str> {
    DOMAINS.iter().map(|definition| definition.id).collect()
}

pub(crate) fn catalog_from_records(
    records: Vec<CatalogEvidenceRecord>,
) -> Result<ValidationCatalog, String> {
    let definitions = DOMAINS
        .iter()
        .map(|definition| (definition.id, definition))
        .collect::<BTreeMap<_, _>>();
    let attributed_records = records
        .iter()
        .map(|record| formal_evidence_domain(record.id.as_str()).map(|domain| (record, domain)))
        .collect::<Result<Vec<_>, _>>()?;
    let registered_domains = attributed_records
        .iter()
        .map(|(_, domain)| *domain)
        .collect::<BTreeSet<_>>();
    let declared_domains = definitions.keys().copied().collect::<BTreeSet<_>>();
    if registered_domains != declared_domains {
        return Err(format!(
            "formal catalog domains differ: declared {declared_domains:?}, registered {registered_domains:?}"
        ));
    }

    let mut requirements = Vec::with_capacity(DOMAINS.len());
    for definition in DOMAINS {
        let evidence = attributed_records
            .iter()
            .filter(|(_, domain)| *domain == definition.id)
            .map(|(record, _)| RequiredEvidence {
                id: record.id.clone(),
                oracle_id: oracle_id(definition.id),
                environment: record.environment.to_owned(),
                required: true,
            })
            .collect::<Vec<_>>();
        requirements.push(domain_requirement(definition, evidence)?);
    }
    let expected_requirement_ids = requirements
        .iter()
        .map(|requirement| requirement.id.clone())
        .collect();
    let catalog = ValidationCatalog {
        scope: "acacia live verifier and action evidence bindings".to_owned(),
        completeness: CatalogCompleteness::Complete {
            inventory: RequirementInventory {
                provenance: inventory_source(
                    CATALOG_REVISION,
                    "domain requirements derived from the exact verifier evidence registry",
                ),
                expected_requirement_ids,
            },
        },
        requirements,
    };
    catalog
        .validate()
        .map_err(|error| format!("live formal catalog is invalid: {error}"))?;
    Ok(catalog)
}

fn domain_requirement(
    definition: &DomainDefinition,
    evidence: Vec<RequiredEvidence>,
) -> Result<Requirement, String> {
    if evidence.is_empty() {
        return Err(format!(
            "formal catalog domain `{}` has no evidence definitions",
            definition.id
        ));
    }
    Ok(Requirement {
        id: RequirementId::parse(format!("testing.verifier.{}", definition.id))
            .map_err(|error| format!("invalid formal requirement ID: {error}"))?,
        statement: format!(
            "Every registered test-bearing step for {} must qualify its exact declared evidence policy.",
            definition.subject
        ),
        criticality: RequirementCriticality::Required,
        sources: vec![SourceProvenance {
            locator: format!("domain={}", definition.id),
            ..inventory_source(CATALOG_REVISION, "registered verifier evidence domain")
        }],
        oracles: vec![Oracle {
            id: oracle_id(definition.id),
            class: if definition.id == "kani" {
                OracleClass::BoundedModelCheck
            } else {
                OracleClass::ExternalConformance
            },
            independence: OracleIndependence::ImplementationCoupled,
            strength: if definition.id == "kani" {
                OracleStrength::Proof
            } else {
                OracleStrength::Behavioral
            },
            boundary: VerificationBoundary::CrossProcess,
            description: if definition.id == "kani" {
                format!(
                    "Kani bounded proofs with exact source/toolchain provenance and reachability witnesses. Contract: {}",
                    crate::kani::contract()
                )
            } else {
                format!(
                    "Compare process output for {} with its repository-registered target, count, status, artifact, and capability contract.",
                    definition.subject
                )
            },
        }],
        evidence,
        negative_controls: Vec::new(),
    })
}

fn inventory_source(revision: &str, locator: &str) -> SourceProvenance {
    SourceProvenance {
        origin: "acacia repository".to_owned(),
        revision: revision.to_owned(),
        document: "crates/acacia-dev-formal/src/formal/catalog.rs".to_owned(),
        locator: locator.to_owned(),
        authority: SourceAuthority::RepositoryContract,
        source_use: SourceUse::Normative,
        disposition: SourceDisposition::Accepted,
    }
}

fn oracle_id(domain: &str) -> OracleId {
    OracleId::parse(format!("verifier-{domain}-output"))
        .expect("checked-in formal catalog domains produce valid oracle IDs")
}
