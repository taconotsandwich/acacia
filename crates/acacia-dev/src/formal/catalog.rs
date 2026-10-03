use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

use acacia_acceptance::{acceptance_catalog, review_feature_corpus, FeatureCorpusSnapshot};
use acacia_validation::{
    CatalogCompleteness, Oracle, OracleClass, OracleId, OracleIndependence, OracleStrength,
    RequiredEvidence, Requirement, RequirementCriticality, RequirementId, RequirementInventory,
    SourceAuthority, SourceDisposition, SourceProvenance, SourceUse, ValidationCatalog,
    VerificationBoundary,
};

use crate::step_catalog::catalog_steps;

use super::bindings::{catalog_evidence_records, formal_evidence_domain, CatalogEvidenceRecord};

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

pub(crate) fn live_catalog() -> Result<ValidationCatalog, String> {
    let root = crate::workspace_root()?;
    live_catalog_at_root(&root, catalog_evidence_records(&catalog_steps(&root)?)?)
}

/// The formal catalog of these evidence records, with the reviewed
/// acceptance corpus under `root` folded into its acceptance requirement.
pub(super) fn live_catalog_at_root(
    root: &Path,
    records: Vec<CatalogEvidenceRecord>,
) -> Result<ValidationCatalog, String> {
    let mut verifier = catalog_from_records(records)?;
    let feature_path = root.join("crates/acacia-acceptance/tests/features");
    let snapshot = FeatureCorpusSnapshot::capture(feature_path)
        .map_err(|error| format!("capture reviewed feature corpus for formal catalog: {error}"))?;
    let reviewed = review_feature_corpus(root, snapshot)
        .map_err(|error| format!("review feature corpus for formal catalog: {error}"))?;
    let feature_revision = reviewed.digest().as_str();
    let acceptance = acceptance_catalog(&reviewed, feature_revision)
        .map_err(|error| format!("build reviewed acceptance catalog: {error}"))?;
    let acceptance_digest = acceptance
        .digest()
        .map_err(|error| format!("digest reviewed acceptance catalog: {error}"))?;
    let definition_count = reviewed.metadata().len();
    let execution_count = reviewed
        .metadata()
        .iter()
        .map(|metadata| metadata.execution_ids().len())
        .sum::<usize>();
    let acceptance_requirement = verifier
        .requirements
        .iter_mut()
        .find(|requirement| requirement.id.as_str() == "testing.verifier.acceptance")
        .ok_or_else(|| "live formal catalog has no acceptance verifier requirement".to_owned())?;
    acceptance_requirement.sources.push(SourceProvenance {
        origin: "acacia reviewed feature corpus".to_owned(),
        revision: acceptance_digest.to_string(),
        document: "crates/acacia-acceptance/tests/features".to_owned(),
        locator: format!(
            "approved definitions={definition_count}; expanded executions={execution_count}; \
             feature-corpus={}",
            reviewed.digest()
        ),
        authority: SourceAuthority::RepositoryContract,
        source_use: SourceUse::Normative,
        disposition: SourceDisposition::Accepted,
    });
    if let CatalogCompleteness::Complete { inventory } = &mut verifier.completeness {
        inventory.provenance.revision =
            format!("{CATALOG_REVISION}+acceptance={acceptance_digest}");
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
            class: if definition.id == "kani" { OracleClass::BoundedModelCheck } else { OracleClass::ExternalConformance },
            independence: OracleIndependence::ImplementationCoupled,
            strength: if definition.id == "kani" { OracleStrength::Proof } else { OracleStrength::Behavioral },
            boundary: VerificationBoundary::CrossProcess,
            description: if definition.id == "kani" { format!("Kani bounded proofs with exact source/toolchain provenance and reachability witnesses. Contract: {}", crate::kani::contract()) } else { format!(
                "Compare process output for {} with its repository-registered target, count, status, artifact, and capability contract.",
                definition.subject
            ) },
        }],
        evidence,
        negative_controls: Vec::new(),
    })
}

fn inventory_source(revision: &str, locator: &str) -> SourceProvenance {
    SourceProvenance {
        origin: "acacia repository".to_owned(),
        revision: revision.to_owned(),
        document: "crates/acacia-dev/src/formal/catalog.rs".to_owned(),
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
