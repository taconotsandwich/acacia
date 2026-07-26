use std::{
    collections::{BTreeMap, BTreeSet},
    fmt, fs,
    path::{Component, Path, PathBuf},
};

use acacia_validation::{
    AssessmentError, CatalogAssessment, CatalogCompleteness, CatalogValidationError,
    EvidenceArtifact, EvidenceBundle, EvidenceMapping, EvidenceValidationError, Oracle,
    Requirement, RequirementCriticality, RequirementId, RequirementInventory, RunIdentity,
    SourceAuthority, SourceProvenance, SourceUse, TargetCardinality, ValidationCatalog,
    ValidationOutcome,
};

use crate::{
    load_features, validate_feature_metadata, EvidenceReport, ExecutionClass, ScenarioEvidence,
    ScenarioMetadata,
};

const EVIDENCE_MEDIA_TYPE: &str = "text/tab-separated-values";
const INVENTORY_DOCUMENT: &str = "crates/acacia-acceptance/tests/features";

#[derive(Debug)]
pub struct AcceptanceQualification {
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
    report: &EvidenceReport,
    run: RunIdentity,
    repository_revision: &str,
    evidence_locator: &str,
) -> Result<AcceptanceQualification, AcceptanceQualificationError> {
    require_nonempty(repository_revision, "repository revision")?;
    require_nonempty(evidence_locator, "evidence locator")?;
    if metadata.is_empty() {
        return Err(AcceptanceQualificationError::InvalidInput(
            "acceptance qualification requires validated scenario metadata".to_owned(),
        ));
    }

    let repository = TrustedRepository::open(repository_root)?;
    let catalog = catalog_from_metadata(&repository, metadata, repository_revision)?;
    catalog.validate()?;
    let evidence = evidence_from_report(metadata, report, run, evidence_locator)?;
    let assessment = catalog.assess(&evidence)?;
    Ok(AcceptanceQualification {
        catalog,
        evidence,
        assessment,
    })
}

fn catalog_from_metadata(
    repository: &TrustedRepository,
    metadata: &[ScenarioMetadata],
    repository_revision: &str,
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
            oracles: seed
                .scenarios
                .iter()
                .map(|scenario| Oracle {
                    id: scenario.scenario_id.clone(),
                    class: scenario.oracle_class,
                    independence: scenario.oracle_independence,
                    description: format!(
                        "{} [{} / {}]",
                        scenario.scenario,
                        scenario.environment.as_str(),
                        scenario.execution_class.tag()
                    ),
                })
                .collect(),
            negative_control: None,
        });
    }
    repository.require_complete_inventory(metadata)?;

    Ok(ValidationCatalog {
        scope: "checked-in Acacia Gherkin acceptance requirements".to_owned(),
        completeness: CatalogCompleteness::Complete {
            inventory: RequirementInventory {
                provenance: inventory_source,
                expected_requirement_ids,
            },
        },
        requirements,
    })
}

fn evidence_from_report(
    metadata: &[ScenarioMetadata],
    report: &EvidenceReport,
    run: RunIdentity,
    evidence_locator: &str,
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
    let encoded = report.encode().into_bytes();
    let mut mappings = Vec::with_capacity(metadata.len());
    for scenario in metadata {
        let reported_scenario = reported.remove(scenario.scenario_id.as_str());
        if let Some(reported_scenario) = reported_scenario {
            validate_reported_metadata(scenario, reported_scenario)?;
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
            format!("{evidence_locator}#{}", scenario.scenario_id),
            EVIDENCE_MEDIA_TYPE,
            encoded.clone(),
        )?;
        let targets = TargetCardinality::new(
            format!("acceptance scenario {}", scenario.scenario_id),
            1,
            observed_targets,
        )?;
        mappings.push(EvidenceMapping::new(
            &run,
            scenario.requirement_id.clone(),
            scenario.scenario_id.clone(),
            outcome,
            artifact,
            targets,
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
    actual: &ScenarioEvidence,
) -> Result<(), AcceptanceQualificationError> {
    let matches = expected.requirement_id == actual.requirement_id
        && expected.criticality == actual.criticality
        && expected.oracle_class == actual.oracle_class
        && expected.oracle_independence == actual.oracle_independence
        && expected.environment == actual.environment
        && expected.execution_class == actual.execution_class;
    if matches {
        Ok(())
    } else {
        Err(AcceptanceQualificationError::InvalidInput(format!(
            "reported qualification metadata for `{}` differs from validated feature metadata",
            expected.scenario_id
        )))
    }
}

fn repository_source(revision: &str, document: &str, locator: &str) -> SourceProvenance {
    SourceProvenance {
        origin: "acacia repository".to_owned(),
        revision: revision.to_owned(),
        document: document.to_owned(),
        locator: locator.to_owned(),
        authority: SourceAuthority::RepositoryContract,
        source_use: SourceUse::Normative,
    }
}

struct TrustedRepository {
    root: PathBuf,
    inventory: PathBuf,
    inventory_document: String,
}

impl TrustedRepository {
    fn open(repository_root: &Path) -> Result<Self, AcceptanceQualificationError> {
        let root = fs::canonicalize(repository_root).map_err(|error| {
            invalid_input(format!(
                "resolve authoritative repository root {}: {error}",
                repository_root.display()
            ))
        })?;
        if !fs::metadata(&root)
            .map_err(|error| {
                invalid_input(format!(
                    "inspect authoritative repository root {}: {error}",
                    root.display()
                ))
            })?
            .is_dir()
        {
            return Err(invalid_input(format!(
                "authoritative repository root {} is not a directory",
                root.display()
            )));
        }

        let inventory_candidate = root.join(INVENTORY_DOCUMENT);
        reject_symlink_components(&inventory_candidate)?;
        let inventory = fs::canonicalize(&inventory_candidate).map_err(|error| {
            invalid_input(format!(
                "resolve trusted feature inventory {}: {error}",
                inventory_candidate.display()
            ))
        })?;
        if !inventory.starts_with(&root) {
            return Err(invalid_input(format!(
                "trusted feature inventory {} resolves outside authoritative repository {}",
                inventory_candidate.display(),
                root.display()
            )));
        }
        if !fs::metadata(&inventory)
            .map_err(|error| {
                invalid_input(format!(
                    "inspect trusted feature inventory {}: {error}",
                    inventory.display()
                ))
            })?
            .is_dir()
        {
            return Err(invalid_input(format!(
                "trusted feature inventory {} is not a directory",
                inventory.display()
            )));
        }
        let inventory_document = repository_relative_document(&root, &inventory)?;
        Ok(Self {
            root,
            inventory,
            inventory_document,
        })
    }

    fn inventory_source(&self, revision: &str) -> SourceProvenance {
        repository_source(
            revision,
            &self.inventory_document,
            "strictly validated scenario metadata inventory",
        )
    }

    fn scenario_source(
        &self,
        revision: &str,
        scenario: &ScenarioMetadata,
    ) -> Result<SourceProvenance, AcceptanceQualificationError> {
        if scenario.source_line == 0 {
            return Err(invalid_input(format!(
                "scenario `{}` has no source line",
                scenario.scenario_id
            )));
        }
        let candidate = if scenario.source_path.is_absolute() {
            scenario.source_path.clone()
        } else {
            self.root.join(&scenario.source_path)
        };
        reject_symlink_components(&candidate)?;
        let source = fs::canonicalize(&candidate).map_err(|error| {
            invalid_input(format!(
                "resolve source for scenario `{}` at {}: {error}",
                scenario.scenario_id,
                candidate.display()
            ))
        })?;
        if !source.starts_with(&self.root) {
            return Err(invalid_input(format!(
                "source for scenario `{}` at {} resolves outside authoritative repository {}",
                scenario.scenario_id,
                candidate.display(),
                self.root.display()
            )));
        }
        if !source.starts_with(&self.inventory) {
            return Err(invalid_input(format!(
                "source for scenario `{}` at {} is outside trusted feature inventory {}",
                scenario.scenario_id,
                candidate.display(),
                self.inventory.display()
            )));
        }
        if !fs::metadata(&source)
            .map_err(|error| {
                invalid_input(format!(
                    "inspect source for scenario `{}` at {}: {error}",
                    scenario.scenario_id,
                    source.display()
                ))
            })?
            .is_file()
        {
            return Err(invalid_input(format!(
                "source for scenario `{}` at {} is not a regular file",
                scenario.scenario_id,
                source.display()
            )));
        }
        if source.extension().and_then(|extension| extension.to_str()) != Some("feature") {
            return Err(invalid_input(format!(
                "source for scenario `{}` at {} is not a .feature file",
                scenario.scenario_id,
                source.display()
            )));
        }
        let features = load_features(&source).map_err(|error| {
            invalid_input(format!(
                "parse source for scenario `{}` at {}: {error}",
                scenario.scenario_id,
                source.display()
            ))
        })?;
        let parsed_metadata = validate_feature_metadata(&features).map_err(|error| {
            invalid_input(format!(
                "validate source for scenario `{}` at {}: {error}",
                scenario.scenario_id,
                source.display()
            ))
        })?;
        let mut canonical_metadata = scenario.clone();
        canonical_metadata.source_path.clone_from(&source);
        if !parsed_metadata.contains(&canonical_metadata) {
            return Err(invalid_input(format!(
                "source line {} for scenario `{}` in {} does not match validated Gherkin metadata",
                scenario.source_line,
                scenario.scenario_id,
                source.display()
            )));
        }
        let document = repository_relative_document(&self.root, &source)?;
        Ok(repository_source(
            revision,
            &document,
            &format!(
                "line {}: scenario `{}` (`{}`)",
                scenario.source_line, scenario.scenario, scenario.scenario_id
            ),
        ))
    }

    fn require_complete_inventory(
        &self,
        metadata: &[ScenarioMetadata],
    ) -> Result<(), AcceptanceQualificationError> {
        let features = load_features(&self.inventory).map_err(|error| {
            invalid_input(format!(
                "load trusted feature inventory {}: {error}",
                self.inventory.display()
            ))
        })?;
        let inventory_metadata = validate_feature_metadata(&features).map_err(|error| {
            invalid_input(format!(
                "validate trusted feature inventory {}: {error}",
                self.inventory.display()
            ))
        })?;
        let expected = inventory_metadata
            .iter()
            .map(|scenario| scenario.scenario_id.as_str())
            .collect::<BTreeSet<_>>();
        let actual = metadata
            .iter()
            .map(|scenario| scenario.scenario_id.as_str())
            .collect::<BTreeSet<_>>();
        if expected == actual {
            return Ok(());
        }
        let missing = expected.difference(&actual).copied().collect::<Vec<_>>();
        let unexpected = actual.difference(&expected).copied().collect::<Vec<_>>();
        Err(invalid_input(format!(
            "scenario metadata does not exactly cover trusted feature inventory; \
             missing={missing:?}, unexpected={unexpected:?}"
        )))
    }
}

fn reject_symlink_components(path: &Path) -> Result<(), AcceptanceQualificationError> {
    let mut walked = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => walked.push(prefix.as_os_str()),
            Component::RootDir => walked.push(component.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                walked.pop();
            }
            Component::Normal(part) => {
                walked.push(part);
                let metadata = fs::symlink_metadata(&walked).map_err(|error| {
                    invalid_input(format!(
                        "inspect repository source path component {}: {error}",
                        walked.display()
                    ))
                })?;
                if metadata.file_type().is_symlink() {
                    return Err(invalid_input(format!(
                        "repository source path {} contains symlink component {}",
                        path.display(),
                        walked.display()
                    )));
                }
            }
        }
    }
    Ok(())
}

fn repository_relative_document(
    repository_root: &Path,
    path: &Path,
) -> Result<String, AcceptanceQualificationError> {
    let relative = path.strip_prefix(repository_root).map_err(|_| {
        invalid_input(format!(
            "repository source {} is outside authoritative repository {}",
            path.display(),
            repository_root.display()
        ))
    })?;
    let parts = relative
        .components()
        .map(|component| {
            let Component::Normal(part) = component else {
                return Err(invalid_input(format!(
                    "repository source {} is not a canonical relative path",
                    path.display()
                )));
            };
            part.to_str().map(str::to_owned).ok_or_else(|| {
                invalid_input(format!(
                    "repository source {} is not valid UTF-8",
                    path.display()
                ))
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    if parts.is_empty() {
        return Err(invalid_input(
            "repository source cannot be the repository root".to_owned(),
        ));
    }
    Ok(parts.join("/"))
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
mod tests;
