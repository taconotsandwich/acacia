mod aggregate;
#[cfg(test)]
mod binding_tests;
mod manual;
mod published;
mod report_mapping;
mod repository;
mod run_authority;
#[cfg(test)]
mod test_support;

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
};

use acacia_validation::{
    AssessmentError, CatalogAssessment, CatalogCompleteness, CatalogValidationError,
    EvidenceBundle, EvidenceValidationError, Oracle, OracleClass, OracleIndependence,
    OracleStrength, RequiredEvidence, Requirement, RequirementCriticality, RequirementId,
    RequirementInventory, ValidationCatalog, ValidationOutcome, VerificationBoundary,
};

use crate::{
    fixture_inventory_digest, AutomatedEvidenceEnvelope, AutomatedRunAuthority,
    AutomatedRunSubject, ExecutionTarget, FixtureIdentity, ReviewedFeatureCorpus, ScenarioCatalog,
    ScenarioMetadata,
};

use report_mapping::{evidence_from_automated_projection, EvidenceArtifactTemplate};
pub use repository::acceptance_catalog_digest;
use repository::TrustedRepository;

pub use aggregate::{
    qualify_acceptance_reports, AcceptanceAggregateQualification, AcceptanceEvidenceSubmission,
    AcceptanceExecutionQualification,
};
pub use manual::qualify_manual_evidence;
pub use published::qualify_published_acceptance_report;
pub use run_authority::AcceptanceRunAuthoritySeed;

const AUTOMATED_EVIDENCE_MEDIA_TYPE: &str =
    "application/vnd.acacia.acceptance.automated-evidence+ndjson";
const INVENTORY_DOCUMENT: &str = "crates/acacia-acceptance/tests/features";

#[derive(Debug)]
pub struct AcceptanceQualification {
    pub target: ExecutionTarget,
    pub catalog: ValidationCatalog,
    pub evidence: EvidenceBundle,
    pub assessment: CatalogAssessment,
    outcome: ValidationOutcome,
}

impl AcceptanceQualification {
    #[must_use]
    pub const fn outcome(&self) -> ValidationOutcome {
        self.outcome
    }

    #[must_use]
    pub fn qualifies_scope(&self) -> bool {
        self.outcome == ValidationOutcome::Passed && self.assessment.qualifies_scope()
    }
}

#[derive(Debug)]
pub enum AcceptanceQualificationError {
    InvalidInput(String),
    Catalog(CatalogValidationError),
    Evidence(EvidenceValidationError),
    Assessment(AssessmentError),
}

impl fmt::Display for AcceptanceQualificationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidInput(message) => formatter.write_str(message),
            Self::Catalog(error) => error.fmt(formatter),
            Self::Evidence(error) => error.fmt(formatter),
            Self::Assessment(error) => error.fmt(formatter),
        }
    }
}

impl std::error::Error for AcceptanceQualificationError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::InvalidInput(_) => None,
            Self::Catalog(error) => Some(error),
            Self::Evidence(error) => Some(error),
            Self::Assessment(error) => Some(error),
        }
    }
}

impl From<CatalogValidationError> for AcceptanceQualificationError {
    fn from(error: CatalogValidationError) -> Self {
        Self::Catalog(error)
    }
}

impl From<EvidenceValidationError> for AcceptanceQualificationError {
    fn from(error: EvidenceValidationError) -> Self {
        Self::Evidence(error)
    }
}

impl From<AssessmentError> for AcceptanceQualificationError {
    fn from(error: AssessmentError) -> Self {
        Self::Assessment(error)
    }
}

pub fn qualify_acceptance_report(
    reviewed: &ReviewedFeatureCorpus,
    fixtures: &BTreeMap<String, FixtureIdentity>,
    envelope: &AutomatedEvidenceEnvelope,
    original_authority: &AutomatedRunAuthority,
    repository_revision: &str,
    evidence_locator: &str,
) -> Result<AcceptanceQualification, AcceptanceQualificationError> {
    let metadata = reviewed.metadata();
    let scenario_catalog = reviewed.catalog();
    require_nonempty(repository_revision, "repository revision")?;
    require_nonempty(evidence_locator, "evidence locator")?;
    if metadata.is_empty() {
        return Err(AcceptanceQualificationError::InvalidInput(
            "acceptance qualification requires validated scenario metadata".to_owned(),
        ));
    }

    let repository = TrustedRepository::open(reviewed)?;
    repository.require_complete_inventory(metadata, scenario_catalog)?;
    let authoritative_catalog = catalog_from_metadata(
        &repository,
        scenario_catalog,
        metadata,
        repository_revision,
        None,
    )?;
    authoritative_catalog.validate()?;
    require_fixture_inventory(metadata, fixtures)?;
    let current_fixture_digest =
        fixture_inventory_digest(fixtures).map_err(|error| invalid_input(error.to_string()))?;
    let view = envelope.qualification_view();
    let projection = view.evidence;
    let target = projection.subject.target;
    if !target.is_automated() {
        return Err(invalid_input(
            "generic automated qualification cannot consume a manual target".to_owned(),
        ));
    }
    let selected = metadata
        .iter()
        .filter(|scenario| target.matches(scenario))
        .cloned()
        .collect::<Vec<_>>();
    if selected.is_empty() {
        return Err(invalid_input(format!(
            "automated evidence declares unauthored execution target `{target}`"
        )));
    }
    let catalog = catalog_from_metadata(
        &repository,
        scenario_catalog,
        &selected,
        repository_revision,
        Some(target),
    )?;
    catalog.validate()?;
    validate_automated_subject(
        reviewed,
        projection,
        original_authority.subject(),
        repository_revision,
        &current_fixture_digest,
    )?;
    validate_automated_run(
        projection,
        original_authority,
        repository_revision,
        catalog.digest()?,
        &current_fixture_digest,
    )?;
    let evidence = evidence_from_automated_projection(
        reviewed,
        &selected,
        fixtures,
        projection,
        original_authority.run().clone(),
        EvidenceArtifactTemplate {
            locator: evidence_locator,
            media_type: AUTOMATED_EVIDENCE_MEDIA_TYPE,
            content: view.canonical_bytes,
            append_scenario_locator: true,
        },
    )?;
    let assessment = catalog.assess(&evidence)?;
    let outcome = if projection.run_failures.is_empty() {
        assessment.outcome()
    } else {
        ValidationOutcome::Failed
    };
    Ok(AcceptanceQualification {
        target,
        catalog,
        evidence,
        assessment,
        outcome,
    })
}

fn validate_automated_subject(
    reviewed: &ReviewedFeatureCorpus,
    projection: &crate::evidence::AutomatedQualificationProjection,
    original: &AutomatedRunSubject,
    repository_revision: &str,
    fixture_digest: &acacia_validation::EvidenceDigest,
) -> Result<(), AcceptanceQualificationError> {
    let expected = AutomatedRunSubject::new(
        projection.subject.target,
        original.executable_digest().clone(),
        reviewed.digest().clone(),
        fixture_digest.clone(),
        repository_revision,
    );
    if original != &expected {
        return Err(invalid_input(
            "original automated run subject differs from current qualification authority"
                .to_owned(),
        ));
    }
    let subject_matches = projection.subject.target == original.target()
        && projection.subject.closed_catalog_digest == *reviewed.catalog_digest()
        && projection.subject.executable_digest == *original.executable_digest()
        && projection.subject.feature_corpus_digest == *original.feature_corpus_digest()
        && projection.subject.fixture_inventory_digest == *original.fixture_inventory_digest()
        && projection.subject.repository_revision == original.repository_revision()
        && projection.subject.subject_digest == original.digest();
    if subject_matches {
        Ok(())
    } else {
        Err(invalid_input(
            "canonical automated subject differs from its original reviewed authority".to_owned(),
        ))
    }
}

fn validate_automated_run(
    projection: &crate::evidence::AutomatedQualificationProjection,
    original: &AutomatedRunAuthority,
    repository_revision: &str,
    formal_catalog_digest: acacia_validation::EvidenceDigest,
    fixture_digest: &acacia_validation::EvidenceDigest,
) -> Result<(), AcceptanceQualificationError> {
    let run = original.run();
    let projected_run_matches = projection.run.run_digest == *run.id()
        && projection.run.invocation_id == run.invocation_id()
        && projection.run.payload_digest == *run.subject_digest()
        && projection.run.executor == run.executor()
        && projection.run.environment == run.environment()
        && projection.run.provenance == *run.provenance();
    if !projected_run_matches {
        return Err(invalid_input(
            "canonical run identity differs from the independently retained original".to_owned(),
        ));
    }
    if run.subject_digest() != &projection.payload_digest
        || projection.run.payload_digest != projection.payload_digest
        || projection.binding_run_digest != *run.id()
        || run.environment() != projection.subject.target.environment().as_str()
    {
        return Err(invalid_input(
            "canonical run does not bind its exact payload and execution target".to_owned(),
        ));
    }
    let provenance = run.provenance();
    if provenance.repository().commit().as_str() != repository_revision {
        return Err(invalid_input(
            "automated run repository commit differs from qualification revision".to_owned(),
        ));
    }
    if provenance.catalog_digest() != &formal_catalog_digest {
        return Err(invalid_input(
            "automated run provenance binds a stale formal target catalog".to_owned(),
        ));
    }
    require_exact_named_digest(
        provenance.fixture_digests(),
        "fixture-inventory",
        fixture_digest,
        "automated run provenance",
        "fixture",
    )?;
    require_exact_named_digest(
        provenance.log_digests(),
        "acceptance-report",
        &projection.payload_digest,
        "automated run provenance",
        "payload",
    )
}

fn require_exact_named_digest(
    actual: &[acacia_validation::NamedDigest],
    expected_name: &str,
    expected_digest: &acacia_validation::EvidenceDigest,
    context: &str,
    field: &str,
) -> Result<(), AcceptanceQualificationError> {
    if actual.len() == 1
        && actual[0].name() == expected_name
        && actual[0].digest() == expected_digest
    {
        Ok(())
    } else {
        Err(invalid_input(format!(
            "{context} does not bind the exact {field} digest"
        )))
    }
}

fn catalog_from_metadata(
    repository: &TrustedRepository,
    scenario_catalog: &ScenarioCatalog,
    metadata: &[ScenarioMetadata],
    repository_revision: &str,
    target: Option<ExecutionTarget>,
) -> Result<ValidationCatalog, AcceptanceQualificationError> {
    let mut grouped = BTreeMap::<RequirementId, RequirementSeed>::new();
    let mut scenario_ids = BTreeMap::<&str, &str>::new();
    for scenario in metadata {
        if let Some(first) = scenario_ids.insert(scenario.scenario_id.as_str(), &scenario.scenario)
        {
            return Err(AcceptanceQualificationError::InvalidInput(format!(
                "duplicate scenario metadata `{}` for `{first}` and `{}`",
                scenario.scenario_id, scenario.scenario
            )));
        }
        let seed = grouped
            .entry(scenario.requirement_id.clone())
            .or_insert_with(|| RequirementSeed {
                criticality: scenario.criticality,
                scenarios: Vec::new(),
            });
        if seed.criticality != scenario.criticality {
            return Err(AcceptanceQualificationError::InvalidInput(format!(
                "requirement `{}` has conflicting scenario criticalities",
                scenario.requirement_id
            )));
        }
        seed.scenarios.push(scenario);
    }

    let expected_requirement_ids = grouped.keys().cloned().collect::<Vec<_>>();
    let inventory_source = repository.inventory_source(repository_revision);
    let mut requirements = Vec::with_capacity(grouped.len());
    for (id, mut seed) in grouped {
        seed.scenarios
            .sort_by(|left, right| left.scenario_id.cmp(&right.scenario_id));
        let sources = seed
            .scenarios
            .iter()
            .map(|scenario| {
                repository.scenario_source(scenario_catalog, repository_revision, scenario)
            })
            .collect::<Result<Vec<_>, _>>()?;
        let mut oracles = Vec::with_capacity(seed.scenarios.len());
        let mut evidence = Vec::with_capacity(seed.scenarios.len());
        let mut negative_controls = Vec::new();
        for scenario in &seed.scenarios {
            let policy = scenario_catalog
                .audit_evidence_policy(&scenario.scenario_id)
                .ok_or_else(|| {
                    invalid_input(format!(
                        "scenario `{}` has no declared closed-catalog evidence policy",
                        scenario.scenario_id,
                    ))
                })?;
            let oracle_id = policy.oracle_id().clone();
            let evidence_id = policy.evidence_id().clone();
            let policy_digest = policy.digest();
            oracles.push(Oracle {
                id: oracle_id.clone(),
                class: scenario.oracle_class,
                independence: scenario.oracle_independence,
                strength: oracle_strength(scenario.oracle_class, scenario.oracle_independence),
                boundary: oracle_boundary(scenario.oracle_class, scenario.oracle_independence),
                description: format!(
                    "{} [{} / {}; evidence-policy={policy_digest}]",
                    scenario.scenario,
                    scenario.environment.as_str(),
                    scenario.automation
                ),
            });
            evidence.push(RequiredEvidence {
                id: evidence_id,
                oracle_id,
                environment: scenario.environment.as_str().to_owned(),
                required: true,
            });
            negative_controls.extend(
                policy
                    .negative_control_bindings()
                    .iter()
                    .map(|binding| binding.negative_control().clone()),
            );
        }
        requirements.push(Requirement {
            id,
            statement: seed
                .scenarios
                .iter()
                .map(|scenario| scenario.scenario.as_str())
                .collect::<Vec<_>>()
                .join("; "),
            criticality: seed.criticality,
            sources,
            oracles,
            evidence,
            negative_controls,
        });
    }
    Ok(ValidationCatalog {
        scope: target.map_or_else(
            || "checked-in Acacia Gherkin acceptance requirements".to_owned(),
            |target| format!("checked-in Acacia Gherkin {target} execution requirements"),
        ),
        completeness: CatalogCompleteness::Complete {
            inventory: RequirementInventory {
                provenance: inventory_source,
                expected_requirement_ids,
            },
        },
        requirements,
    })
}

fn require_fixture_inventory(
    metadata: &[ScenarioMetadata],
    fixtures: &BTreeMap<String, FixtureIdentity>,
) -> Result<(), AcceptanceQualificationError> {
    let metadata_ids = metadata
        .iter()
        .map(|scenario| scenario.scenario_id.as_str())
        .collect::<BTreeSet<_>>();
    let fixture_ids = fixtures.keys().map(String::as_str).collect::<BTreeSet<_>>();
    if metadata_ids == fixture_ids {
        return Ok(());
    }
    let missing = metadata_ids
        .difference(&fixture_ids)
        .copied()
        .collect::<Vec<_>>();
    let unexpected = fixture_ids
        .difference(&metadata_ids)
        .copied()
        .collect::<Vec<_>>();
    Err(AcceptanceQualificationError::InvalidInput(format!(
        "resolved fixture identities do not exactly cover scenario metadata; \
         missing={missing:?}, unexpected={unexpected:?}"
    )))
}

fn oracle_strength(class: OracleClass, independence: OracleIndependence) -> OracleStrength {
    match class {
        OracleClass::HumanReview => OracleStrength::Manual,
        OracleClass::RegressionSnapshot => OracleStrength::Regression,
        OracleClass::Property | OracleClass::RoundTrip | OracleClass::StructuralInspection => {
            OracleStrength::Behavioral
        }
        _ if independence.is_independent() => OracleStrength::Independent,
        _ => OracleStrength::Behavioral,
    }
}

fn oracle_boundary(class: OracleClass, independence: OracleIndependence) -> VerificationBoundary {
    match independence {
        OracleIndependence::ImplementationCoupled => VerificationBoundary::PublicBehavior,
        OracleIndependence::IndependentlyDerived if class == OracleClass::ReferenceModel => {
            VerificationBoundary::IndependentReference
        }
        OracleIndependence::IndependentlyDerived => VerificationBoundary::PublicBehavior,
        OracleIndependence::ExternalAuthority => VerificationBoundary::ExternalAuthority,
        OracleIndependence::IndependentHumanJudgment => VerificationBoundary::HumanJudgment,
    }
}

fn invalid_input(message: String) -> AcceptanceQualificationError {
    AcceptanceQualificationError::InvalidInput(message)
}

fn require_nonempty(value: &str, field: &str) -> Result<(), AcceptanceQualificationError> {
    if value.trim().is_empty() {
        Err(AcceptanceQualificationError::InvalidInput(format!(
            "{field} must not be empty"
        )))
    } else {
        Ok(())
    }
}

struct RequirementSeed<'a> {
    criticality: RequirementCriticality,
    scenarios: Vec<&'a ScenarioMetadata>,
}

#[cfg(test)]
mod aggregate_tests;
#[cfg(test)]
mod report_mapping_tests;
#[cfg(test)]
mod tests;
