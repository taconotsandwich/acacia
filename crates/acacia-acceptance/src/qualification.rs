mod aggregate;
#[cfg(test)]
mod binding_tests;
mod repository;
#[cfg(test)]
mod test_support;

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
};

use acacia_validation::{
    AssessmentError, CatalogAssessment, CatalogCompleteness, CatalogValidationError,
    EvidenceArtifact, EvidenceBundle, EvidenceMapping, EvidenceSubject, EvidenceValidationError,
    Oracle, OracleClass, OracleId, OracleIndependence, OracleStrength, RequiredEvidence,
    Requirement, RequirementCriticality, RequirementId, RequirementInventory, RunIdentity,
    TargetCardinality, ValidationCatalog, ValidationOutcome, VerificationBoundary,
};

use crate::{
    fixture_inventory_digest, AutomatedEvidenceEnvelope, AutomationMode, EvidenceReport,
    ExecutionPartition, ExecutionTarget, FixtureIdentity, ManualEvidenceSubmission,
    ReviewedFeatureCorpus, ScenarioCatalog, ScenarioEvidence, ScenarioMetadata,
};

pub use repository::acceptance_catalog_digest;
use repository::TrustedRepository;

pub use aggregate::{
    qualify_acceptance_reports, AcceptanceAggregateQualification, AcceptanceEvidenceSubmission,
    AcceptanceExecutionQualification,
};

const AUTOMATED_EVIDENCE_MEDIA_TYPE: &str = "application/vnd.acacia.acceptance.automated-evidence";
const INVENTORY_DOCUMENT: &str = "crates/acacia-acceptance/tests/features";

#[derive(Debug)]
pub struct AcceptanceQualification {
    pub target: ExecutionTarget,
    pub catalog: ValidationCatalog,
    pub evidence: EvidenceBundle,
    pub assessment: CatalogAssessment,
}

impl AcceptanceQualification {
    #[must_use]
    pub fn qualifies_scope(&self) -> bool {
        self.assessment.qualifies_scope()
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
    repository_revision: &str,
    evidence_locator: &str,
) -> Result<AcceptanceQualification, AcceptanceQualificationError> {
    let metadata = reviewed.metadata();
    let scenario_catalog = reviewed.catalog();
    require_nonempty(repository_revision, "repository revision")?;
    require_nonempty(evidence_locator, "evidence locator")?;
    if envelope.repository_revision() != repository_revision {
        return Err(invalid_input(
            "automated evidence repository revision does not match qualification revision"
                .to_owned(),
        ));
    }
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
    let current_feature_digest = repository.feature_corpus_digest();
    if envelope.subject().feature_corpus_digest() != &current_feature_digest {
        return Err(invalid_input(
            "automated evidence feature corpus differs from the trusted repository".to_owned(),
        ));
    }
    let current_fixture_digest =
        fixture_inventory_digest(fixtures).map_err(|error| invalid_input(error.to_string()))?;
    if envelope.subject().fixture_inventory_digest() != &current_fixture_digest {
        return Err(invalid_input(
            "automated evidence fixture inventory differs from resolved fixtures".to_owned(),
        ));
    }
    let report = envelope.report();
    let target = report.target();
    if !target.is_automated() || envelope.subject().target() != target {
        return Err(invalid_input(
            "generic automated qualification cannot consume manual or mismatched evidence"
                .to_owned(),
        ));
    }
    let partition = ExecutionPartition::from_reviewed(reviewed, target).map_err(invalid_input)?;
    let selected = metadata
        .iter()
        .filter(|scenario| {
            partition
                .scenario_ids()
                .contains(scenario.scenario_id.as_str())
        })
        .cloned()
        .collect::<Vec<_>>();
    let catalog = catalog_from_metadata(
        &repository,
        scenario_catalog,
        &selected,
        repository_revision,
        Some(target),
    )?;
    catalog.validate()?;
    let evidence = evidence_from_report(
        scenario_catalog,
        &selected,
        fixtures,
        report,
        envelope.run().clone(),
        EvidenceArtifactTemplate {
            locator: evidence_locator,
            media_type: AUTOMATED_EVIDENCE_MEDIA_TYPE,
            content: envelope.encode().into_bytes(),
            append_scenario_locator: true,
        },
    )?;
    let assessment = catalog.assess(&evidence)?;
    Ok(AcceptanceQualification {
        target,
        catalog,
        evidence,
        assessment,
    })
}

pub fn qualify_manual_evidence(
    reviewed: &ReviewedFeatureCorpus,
    fixtures: &BTreeMap<String, FixtureIdentity>,
    submission: &ManualEvidenceSubmission,
    repository_revision: &str,
) -> Result<AcceptanceQualification, AcceptanceQualificationError> {
    let metadata = reviewed.metadata();
    let scenario_catalog = reviewed.catalog();
    require_nonempty(repository_revision, "repository revision")?;
    if submission.repository_revision() != repository_revision {
        return Err(invalid_input(
            "manual evidence repository revision does not match qualification revision".to_owned(),
        ));
    }
    if metadata.is_empty() {
        return Err(invalid_input(
            "manual qualification requires validated scenario metadata".to_owned(),
        ));
    }
    let repository = TrustedRepository::open(reviewed)?;
    repository.require_complete_inventory(metadata, scenario_catalog)?;
    catalog_from_metadata(
        &repository,
        scenario_catalog,
        metadata,
        repository_revision,
        None,
    )?
    .validate()?;
    require_fixture_inventory(metadata, fixtures)?;
    let target = submission.report().target();
    if target.automation() != AutomationMode::Manual {
        return Err(invalid_input(
            "manual qualification requires a manual report target".to_owned(),
        ));
    }
    let partition = ExecutionPartition::from_reviewed(reviewed, target).map_err(invalid_input)?;
    let selected = metadata
        .iter()
        .filter(|scenario| {
            partition
                .scenario_ids()
                .contains(scenario.scenario_id.as_str())
        })
        .cloned()
        .collect::<Vec<_>>();
    let catalog = catalog_from_metadata(
        &repository,
        scenario_catalog,
        &selected,
        repository_revision,
        Some(target),
    )?;
    catalog.validate()?;
    let judgment = submission
        .judgment()
        .to_evidence_artifact()
        .map_err(invalid_input)?;
    let evidence = evidence_from_report(
        scenario_catalog,
        &selected,
        fixtures,
        submission.report(),
        submission.run().clone(),
        EvidenceArtifactTemplate {
            locator: judgment.locator(),
            media_type: judgment.media_type(),
            content: judgment.content().to_vec(),
            append_scenario_locator: false,
        },
    )?;
    let assessment = catalog.assess(&evidence)?;
    Ok(AcceptanceQualification {
        target,
        catalog,
        evidence,
        assessment,
    })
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
        for scenario in &seed.scenarios {
            let oracle_id = OracleId::parse(scenario.scenario_id.as_str()).map_err(|error| {
                invalid_input(format!(
                    "scenario `{}` cannot identify an acceptance oracle: {error}",
                    scenario.scenario_id
                ))
            })?;
            let evidence_id = scenario_catalog
                .evidence_id(&scenario.scenario_id)
                .cloned()
                .ok_or_else(|| {
                    invalid_input(format!(
                        "scenario `{}` has no closed-catalog evidence binding",
                        scenario.scenario_id
                    ))
                })?;
            oracles.push(Oracle {
                id: oracle_id.clone(),
                class: scenario.oracle_class,
                independence: scenario.oracle_independence,
                strength: oracle_strength(scenario.oracle_class, scenario.oracle_independence),
                boundary: oracle_boundary(scenario.oracle_class, scenario.oracle_independence),
                description: format!(
                    "{} [{} / {}]",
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
            negative_controls: Vec::new(),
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

struct EvidenceArtifactTemplate<'a> {
    locator: &'a str,
    media_type: &'a str,
    content: Vec<u8>,
    append_scenario_locator: bool,
}

fn evidence_from_report(
    scenario_catalog: &ScenarioCatalog,
    metadata: &[ScenarioMetadata],
    fixtures: &BTreeMap<String, FixtureIdentity>,
    report: &EvidenceReport,
    run: RunIdentity,
    artifact_template: EvidenceArtifactTemplate<'_>,
) -> Result<EvidenceBundle, AcceptanceQualificationError> {
    let mut reported = report
        .scenarios()
        .iter()
        .map(|scenario| (scenario.scenario_id.as_str(), scenario))
        .collect::<BTreeMap<_, _>>();
    if reported.len() != report.scenarios().len() {
        return Err(AcceptanceQualificationError::InvalidInput(
            "acceptance report contains duplicate scenario IDs".to_owned(),
        ));
    }
    let mut mappings = Vec::with_capacity(metadata.len());
    for scenario in metadata {
        let fixture = fixtures
            .get(scenario.scenario_id.as_str())
            .expect("fixture set equality was checked");
        let reported_scenario = reported.remove(scenario.scenario_id.as_str());
        if let Some(reported_scenario) = reported_scenario {
            validate_reported_metadata(scenario, fixture, reported_scenario)?;
        }
        let outcome = reported_scenario.map_or_else(
            || {
                if scenario.automation == AutomationMode::Manual {
                    ValidationOutcome::ManualRequired
                } else {
                    ValidationOutcome::NotRun
                }
            },
            |evidence| evidence.outcome,
        );
        let observed_targets = reported_scenario
            .map(|_| vec![scenario.scenario_id.to_string()])
            .unwrap_or_default();
        let artifact = EvidenceArtifact::new(
            if artifact_template.append_scenario_locator {
                format!("{}#{}", artifact_template.locator, scenario.scenario_id)
            } else {
                artifact_template.locator.to_owned()
            },
            artifact_template.media_type,
            artifact_template.content.clone(),
        )?;
        let targets = TargetCardinality::new(
            format!("acceptance scenario {}", scenario.scenario_id),
            1,
            observed_targets,
        )?;
        let oracle_id = OracleId::parse(scenario.scenario_id.as_str()).map_err(|error| {
            invalid_input(format!(
                "scenario `{}` cannot identify an acceptance oracle: {error}",
                scenario.scenario_id
            ))
        })?;
        let evidence_id = scenario_catalog
            .evidence_id(&scenario.scenario_id)
            .cloned()
            .ok_or_else(|| {
                invalid_input(format!(
                    "scenario `{}` has no closed-catalog evidence binding",
                    scenario.scenario_id
                ))
            })?;
        let subject = EvidenceSubject::new(
            evidence_id,
            scenario.requirement_id.clone(),
            oracle_id,
            scenario.environment.as_str(),
        )?;
        mappings.push(EvidenceMapping::new(
            &run, subject, outcome, artifact, targets,
        )?);
    }
    if let Some((unknown, _)) = reported.first_key_value() {
        return Err(AcceptanceQualificationError::InvalidInput(format!(
            "acceptance report contains unknown scenario `{unknown}`"
        )));
    }
    Ok(EvidenceBundle::new(run, mappings)?)
}

fn validate_reported_metadata(
    expected: &ScenarioMetadata,
    expected_fixture: &FixtureIdentity,
    actual: &ScenarioEvidence,
) -> Result<(), AcceptanceQualificationError> {
    let metadata_matches = expected.requirement_id == actual.requirement_id
        && expected.criticality == actual.criticality
        && expected.oracle_class == actual.oracle_class
        && expected.oracle_independence == actual.oracle_independence
        && expected.automation == actual.automation
        && expected.clock == actual.clock
        && expected.randomness == actual.randomness
        && expected.environment == actual.environment
        && expected.platform_target == actual.platform_target
        && expected.adapters == actual.adapters
        && expected.capabilities == actual.capabilities;
    if !metadata_matches {
        return Err(AcceptanceQualificationError::InvalidInput(format!(
            "reported qualification metadata for `{}` differs from validated feature metadata",
            expected.scenario_id
        )));
    }
    if expected_fixture != &actual.fixture {
        return Err(AcceptanceQualificationError::InvalidInput(format!(
            "reported fixture identity for `{}` differs from resolved fixture identity",
            expected.scenario_id
        )));
    }
    Ok(())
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
mod tests;
