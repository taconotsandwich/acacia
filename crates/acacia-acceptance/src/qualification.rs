mod aggregate;
#[cfg(test)]
mod binding_tests;
mod repository;

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    path::Path,
};

use acacia_validation::{
    AssessmentError, CatalogAssessment, CatalogCompleteness, CatalogValidationError,
    EvidenceArtifact, EvidenceBundle, EvidenceDefinitionId, EvidenceDigest, EvidenceMapping,
    EvidenceSubject, EvidenceValidationError, Oracle, OracleClass, OracleId, OracleIndependence,
    OracleStrength, RequiredEvidence, Requirement, RequirementCriticality, RequirementId,
    RequirementInventory, RunIdentity, TargetCardinality, ValidationCatalog, ValidationOutcome,
    VerificationBoundary,
};

use crate::{
    fixture_inventory_digest, AutomatedEvidenceEnvelope, EvidenceReport, ExecutionClass,
    FixtureIdentity, ManualEvidenceSubmission, ScenarioEvidence, ScenarioMetadata,
};

use repository::TrustedRepository;

pub use aggregate::{
    qualify_acceptance_reports, AcceptanceAggregateQualification, AcceptanceEvidenceSubmission,
    AcceptanceExecutionQualification,
};

const AUTOMATED_EVIDENCE_MEDIA_TYPE: &str = "application/vnd.acacia.acceptance.automated-evidence";
const INVENTORY_DOCUMENT: &str = "crates/acacia-acceptance/tests/features";

#[derive(Debug)]
pub struct AcceptanceQualification {
    pub execution_class: ExecutionClass,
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
    repository_root: &Path,
    metadata: &[ScenarioMetadata],
    fixtures: &BTreeMap<String, FixtureIdentity>,
    envelope: &AutomatedEvidenceEnvelope,
    repository_revision: &str,
    evidence_locator: &str,
) -> Result<AcceptanceQualification, AcceptanceQualificationError> {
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

    let repository = TrustedRepository::open(repository_root)?;
    repository.require_complete_inventory(metadata)?;
    let authoritative_catalog =
        catalog_from_metadata(&repository, metadata, repository_revision, None)?;
    authoritative_catalog.validate()?;
    require_fixture_inventory(metadata, fixtures)?;
    let current_feature_digest = repository.feature_corpus_digest()?;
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
    let execution_class = report.execution_class();
    if !execution_class.is_automated() || envelope.subject().execution_class() != execution_class {
        return Err(invalid_input(
            "generic automated qualification cannot consume manual or mismatched evidence"
                .to_owned(),
        ));
    }
    let selected = metadata
        .iter()
        .filter(|scenario| scenario.execution_class == execution_class)
        .cloned()
        .collect::<Vec<_>>();
    if selected.is_empty() {
        return Err(AcceptanceQualificationError::InvalidInput(format!(
            "trusted acceptance inventory contains no {execution_class} scenarios"
        )));
    }
    let catalog = catalog_from_metadata(
        &repository,
        &selected,
        repository_revision,
        Some(execution_class),
    )?;
    catalog.validate()?;
    let evidence = evidence_from_report(
        &selected,
        fixtures,
        report,
        envelope.run().clone(),
        evidence_locator,
        AUTOMATED_EVIDENCE_MEDIA_TYPE,
        envelope.encode().into_bytes(),
        true,
    )?;
    let assessment = catalog.assess(&evidence)?;
    Ok(AcceptanceQualification {
        execution_class,
        catalog,
        evidence,
        assessment,
    })
}

pub fn qualify_manual_evidence(
    repository_root: &Path,
    metadata: &[ScenarioMetadata],
    fixtures: &BTreeMap<String, FixtureIdentity>,
    submission: &ManualEvidenceSubmission,
    repository_revision: &str,
) -> Result<AcceptanceQualification, AcceptanceQualificationError> {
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
    let repository = TrustedRepository::open(repository_root)?;
    repository.require_complete_inventory(metadata)?;
    catalog_from_metadata(&repository, metadata, repository_revision, None)?.validate()?;
    require_fixture_inventory(metadata, fixtures)?;
    let selected = metadata
        .iter()
        .filter(|scenario| scenario.execution_class == ExecutionClass::Manual)
        .cloned()
        .collect::<Vec<_>>();
    if selected.is_empty() {
        return Err(invalid_input(
            "trusted acceptance inventory contains no manual scenarios".to_owned(),
        ));
    }
    let catalog = catalog_from_metadata(
        &repository,
        &selected,
        repository_revision,
        Some(ExecutionClass::Manual),
    )?;
    catalog.validate()?;
    let judgment = submission
        .judgment()
        .to_evidence_artifact()
        .map_err(invalid_input)?;
    let evidence = evidence_from_report(
        &selected,
        fixtures,
        submission.report(),
        submission.run().clone(),
        judgment.locator(),
        judgment.media_type(),
        judgment.content().to_vec(),
        false,
    )?;
    let assessment = catalog.assess(&evidence)?;
    Ok(AcceptanceQualification {
        execution_class: ExecutionClass::Manual,
        catalog,
        evidence,
        assessment,
    })
}

pub fn acceptance_catalog_digest(
    repository_root: &Path,
    metadata: &[ScenarioMetadata],
    repository_revision: &str,
    execution_class: ExecutionClass,
) -> Result<EvidenceDigest, AcceptanceQualificationError> {
    require_nonempty(repository_revision, "repository revision")?;
    if metadata.is_empty() {
        return Err(invalid_input(
            "acceptance catalog digest requires validated scenario metadata".to_owned(),
        ));
    }
    let repository = TrustedRepository::open(repository_root)?;
    repository.require_complete_inventory(metadata)?;
    let selected = metadata
        .iter()
        .filter(|scenario| scenario.execution_class == execution_class)
        .cloned()
        .collect::<Vec<_>>();
    if selected.is_empty() {
        return Err(invalid_input(format!(
            "trusted acceptance inventory contains no {execution_class} scenarios"
        )));
    }
    catalog_from_metadata(
        &repository,
        &selected,
        repository_revision,
        Some(execution_class),
    )?
    .digest()
    .map_err(AcceptanceQualificationError::Catalog)
}

fn catalog_from_metadata(
    repository: &TrustedRepository,
    metadata: &[ScenarioMetadata],
    repository_revision: &str,
    execution_class: Option<ExecutionClass>,
) -> Result<ValidationCatalog, AcceptanceQualificationError> {
    let mut grouped = BTreeMap::<RequirementId, RequirementSeed>::new();
    let mut scenario_ids = BTreeMap::<&str, &str>::new();
    for scenario in metadata {
        if let Some(first) = scenario_ids.insert(&scenario.scenario_id, &scenario.scenario) {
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
            .map(|scenario| repository.scenario_source(repository_revision, scenario))
            .collect::<Result<Vec<_>, _>>()?;
        let mut oracles = Vec::with_capacity(seed.scenarios.len());
        let mut evidence = Vec::with_capacity(seed.scenarios.len());
        for scenario in &seed.scenarios {
            let oracle_id = OracleId::parse(scenario.scenario_id.clone()).map_err(|error| {
                invalid_input(format!(
                    "scenario `{}` cannot identify an acceptance oracle: {error}",
                    scenario.scenario_id
                ))
            })?;
            let evidence_id =
                EvidenceDefinitionId::parse(format!("acceptance.{}", scenario.scenario_id))
                    .map_err(|error| {
                        invalid_input(format!(
                            "scenario `{}` cannot identify required acceptance evidence: {error}",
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
                    scenario.execution_class.tag()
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
        scope: execution_class.map_or_else(
            || "checked-in Acacia Gherkin acceptance requirements".to_owned(),
            |execution_class| {
                format!(
                    "checked-in Acacia Gherkin {} execution requirements",
                    execution_class
                )
            },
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

fn evidence_from_report(
    metadata: &[ScenarioMetadata],
    fixtures: &BTreeMap<String, FixtureIdentity>,
    report: &EvidenceReport,
    run: RunIdentity,
    evidence_locator: &str,
    evidence_media_type: &str,
    encoded: Vec<u8>,
    append_scenario_locator: bool,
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
            .get(&scenario.scenario_id)
            .expect("fixture set equality was checked");
        let reported_scenario = reported.remove(scenario.scenario_id.as_str());
        if let Some(reported_scenario) = reported_scenario {
            validate_reported_metadata(scenario, fixture, reported_scenario)?;
        }
        let outcome = reported_scenario.map_or_else(
            || {
                if scenario.execution_class == ExecutionClass::Manual {
                    ValidationOutcome::ManualRequired
                } else {
                    ValidationOutcome::NotRun
                }
            },
            |evidence| evidence.outcome,
        );
        let observed_targets = reported_scenario
            .map(|_| vec![scenario.scenario_id.clone()])
            .unwrap_or_default();
        let artifact = EvidenceArtifact::new(
            if append_scenario_locator {
                format!("{evidence_locator}#{}", scenario.scenario_id)
            } else {
                evidence_locator.to_owned()
            },
            evidence_media_type,
            encoded.clone(),
        )?;
        let targets = TargetCardinality::new(
            format!("acceptance scenario {}", scenario.scenario_id),
            1,
            observed_targets,
        )?;
        let oracle_id = OracleId::parse(scenario.scenario_id.clone()).map_err(|error| {
            invalid_input(format!(
                "scenario `{}` cannot identify an acceptance oracle: {error}",
                scenario.scenario_id
            ))
        })?;
        let evidence_id =
            EvidenceDefinitionId::parse(format!("acceptance.{}", scenario.scenario_id)).map_err(
                |error| {
                    invalid_input(format!(
                        "scenario `{}` cannot identify required acceptance evidence: {error}",
                        scenario.scenario_id
                    ))
                },
            )?;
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
        && expected.environment == actual.environment
        && expected.execution_class == actual.execution_class;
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
