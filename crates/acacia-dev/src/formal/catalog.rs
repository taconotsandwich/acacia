use std::collections::{BTreeMap, BTreeSet};

use acacia_validation::{
    CatalogCompleteness, Oracle, OracleClass, OracleId, OracleIndependence, OracleStrength,
    RequiredEvidence, Requirement, RequirementCriticality, RequirementId, SourceAuthority,
    SourceDisposition, SourceProvenance, SourceUse, ValidationCatalog, VerificationBoundary,
};

use super::bindings::{catalog_evidence_records, formal_evidence_domain, CatalogEvidenceRecord};

const CATALOG_REVISION: &str = "acacia-dev-formal-registry-v1";

struct DomainDefinition {
    id: &'static str,
    subject: &'static str,
}

const DOMAINS: &[DomainDefinition] = &[
    DomainDefinition {
        id: "acceptance",
        subject: "deterministic acceptance contracts",
    },
    DomainDefinition {
        id: "breadth",
        subject: "Apple Silicon workspace breadth contracts",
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
        id: "physics",
        subject: "physics backend contracts",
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
        id: "ui-doc",
        subject: "UI document contracts",
    },
    DomainDefinition {
        id: "ui-linux",
        subject: "Linux graphical-session contracts",
    },
    DomainDefinition {
        id: "ui-mac",
        subject: "macOS graphical-session contracts",
    },
    DomainDefinition {
        id: "viewport",
        subject: "viewport behavior contracts",
    },
];

pub(crate) fn live_catalog() -> Result<ValidationCatalog, String> {
    catalog_from_records(catalog_evidence_records()?)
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
    let catalog = ValidationCatalog {
        scope: "acacia live verifier and action evidence bindings".to_owned(),
        completeness: CatalogCompleteness::Partial {
            rationale: "This catalog is authoritative for registered verifier/action bindings, but product requirement and platform coverage remains incomplete."
                .to_owned(),
            omitted_scopes: vec![
                "unmapped workspace crates and Cargo targets".to_owned(),
                "unimplemented and deferred product actions".to_owned(),
                "complete cross-platform formal evidence".to_owned(),
            ],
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
            origin: "acacia repository".to_owned(),
            revision: CATALOG_REVISION.to_owned(),
            document: "crates/acacia-dev/src/formal/registry/catalog_evidence.tsv".to_owned(),
            locator: format!("domain={}", definition.id),
            authority: SourceAuthority::RepositoryContract,
            source_use: SourceUse::Normative,
            disposition: SourceDisposition::Accepted,
        }],
        oracles: vec![Oracle {
            id: oracle_id(definition.id),
            class: OracleClass::ExternalConformance,
            independence: OracleIndependence::ImplementationCoupled,
            strength: OracleStrength::Behavioral,
            boundary: VerificationBoundary::CrossProcess,
            description: format!(
                "Compare process output for {} with its repository-registered target, count, status, artifact, and capability contract.",
                definition.subject
            ),
        }],
        evidence,
        negative_controls: Vec::new(),
    })
}

fn oracle_id(domain: &str) -> OracleId {
    OracleId::parse(format!("verifier-{domain}-output"))
        .expect("checked-in formal catalog domains produce valid oracle IDs")
}
