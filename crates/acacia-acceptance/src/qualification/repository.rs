use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Component, Path, PathBuf},
};

use acacia_validation::{
    EvidenceDigest, SourceAuthority, SourceDisposition, SourceProvenance, SourceUse,
    ValidationCatalog,
};

use crate::{ExecutionTarget, ReviewedFeatureCorpus, ScenarioCatalog, ScenarioMetadata};

use super::{
    AcceptanceQualificationError, INVENTORY_DOCUMENT, catalog_from_metadata, invalid_input,
    require_nonempty,
};

pub(super) struct TrustedRepository<'corpus> {
    root: PathBuf,
    inventory: PathBuf,
    inventory_document: String,
    reviewed: &'corpus ReviewedFeatureCorpus,
}

pub fn acceptance_catalog_digest(
    reviewed: &ReviewedFeatureCorpus,
    repository_revision: &str,
    target: ExecutionTarget,
) -> Result<EvidenceDigest, AcceptanceQualificationError> {
    require_nonempty(repository_revision, "repository revision")?;
    let metadata = reviewed.metadata();
    let repository = TrustedRepository::open(reviewed)?;
    repository.require_complete_inventory(metadata, reviewed.catalog())?;
    let selected = metadata
        .iter()
        .filter(|scenario| target.matches(scenario))
        .cloned()
        .collect::<Vec<_>>();
    catalog_from_metadata(
        &repository,
        reviewed.catalog(),
        &selected,
        repository_revision,
        Some(target),
    )?
    .digest()
    .map_err(AcceptanceQualificationError::Catalog)
}

pub fn acceptance_catalog(
    reviewed: &ReviewedFeatureCorpus,
    repository_revision: &str,
) -> Result<ValidationCatalog, AcceptanceQualificationError> {
    require_nonempty(repository_revision, "repository revision")?;
    let metadata = reviewed.metadata();
    let repository = TrustedRepository::open(reviewed)?;
    repository.require_complete_inventory(metadata, reviewed.catalog())?;
    catalog_from_metadata(
        &repository,
        reviewed.catalog(),
        metadata,
        repository_revision,
        None,
    )
}

impl<'corpus> TrustedRepository<'corpus> {
    pub(super) fn open(
        reviewed: &'corpus ReviewedFeatureCorpus,
    ) -> Result<Self, AcceptanceQualificationError> {
        let root = reviewed.repository_root().to_path_buf();
        let inventory = root.join(INVENTORY_DOCUMENT);
        if reviewed.snapshot().sources().is_empty() {
            return Err(invalid_input(
                "trusted feature snapshot must not be empty".to_owned(),
            ));
        }
        if let Some(source) = reviewed
            .snapshot()
            .sources()
            .iter()
            .find(|source| !source.source_path.starts_with(&inventory))
        {
            return Err(invalid_input(format!(
                "immutable feature source {} is outside trusted feature inventory {}",
                source.source_path.display(),
                inventory.display()
            )));
        }
        Ok(Self {
            root,
            inventory,
            inventory_document: INVENTORY_DOCUMENT.to_owned(),
            reviewed,
        })
    }

    pub(super) fn inventory_source(&self, revision: &str) -> SourceProvenance {
        repository_source(
            revision,
            &self.inventory_document,
            "strictly validated immutable scenario metadata inventory",
        )
    }

    pub(super) fn scenario_source(
        &self,
        scenario_catalog: &ScenarioCatalog,
        revision: &str,
        scenario: &ScenarioMetadata,
    ) -> Result<SourceProvenance, AcceptanceQualificationError> {
        if scenario.source_line == 0 {
            return Err(invalid_input(format!(
                "scenario `{}` has no source line",
                scenario.scenario_id
            )));
        }
        if scenario_catalog
            .audit_evidence_policy(&scenario.scenario_id)
            .is_none()
        {
            return Err(invalid_input(format!(
                "scenario `{}` has no declared policy in the reviewed catalog",
                scenario.scenario_id
            )));
        }
        let source = self.resolve_scenario_source(scenario)?;
        let mut normalized = scenario.clone();
        normalized.source_path.clone_from(&source);
        if !self.reviewed.metadata().contains(&normalized) {
            return Err(invalid_input(format!(
                "source line {} for scenario `{}` in {} does not match reviewed Gherkin metadata",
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

    fn resolve_scenario_source(
        &self,
        scenario: &ScenarioMetadata,
    ) -> Result<PathBuf, AcceptanceQualificationError> {
        let candidate = if scenario.source_path.is_absolute() {
            scenario.source_path.clone()
        } else {
            self.root.join(&scenario.source_path)
        };
        let source = self.reviewed.snapshot().source(&candidate).ok_or_else(|| {
            invalid_input(format!(
                "source for scenario `{}` at {} is absent from the immutable feature snapshot",
                scenario.scenario_id,
                candidate.display()
            ))
        })?;
        if !source.source_path.starts_with(&self.root) {
            return Err(invalid_input(format!(
                "source for scenario `{}` at {} is outside authoritative repository {}",
                scenario.scenario_id,
                source.source_path.display(),
                self.root.display()
            )));
        }
        if !source.source_path.starts_with(&self.inventory) {
            return Err(invalid_input(format!(
                "source for scenario `{}` at {} is outside trusted feature inventory {}",
                scenario.scenario_id,
                source.source_path.display(),
                self.inventory.display()
            )));
        }
        Ok(source.source_path.clone())
    }

    fn normalized_metadata_by_id(
        &self,
        metadata: &[ScenarioMetadata],
    ) -> Result<BTreeMap<String, ScenarioMetadata>, AcceptanceQualificationError> {
        let mut by_id = BTreeMap::new();
        for scenario in metadata {
            let mut normalized = scenario.clone();
            normalized.source_path = self.resolve_scenario_source(scenario)?;
            let scenario_id = normalized.scenario_id.to_string();
            if by_id.insert(scenario_id.clone(), normalized).is_some() {
                return Err(invalid_input(format!(
                    "scenario metadata contains duplicate scenario ID `{scenario_id}`"
                )));
            }
        }
        Ok(by_id)
    }

    pub(super) fn require_complete_inventory(
        &self,
        metadata: &[ScenarioMetadata],
        scenario_catalog: &ScenarioCatalog,
    ) -> Result<(), AcceptanceQualificationError> {
        let catalog_violations = scenario_catalog.validate_complete(self.reviewed.metadata());
        if !catalog_violations.is_empty() {
            return Err(invalid_input(format!(
                "reviewed feature inventory does not exactly cover the closed scenario catalog: {}",
                catalog_violations.join("; ")
            )));
        }
        let expected = self.normalized_metadata_by_id(self.reviewed.metadata())?;
        let actual = self.normalized_metadata_by_id(metadata)?;
        let expected_ids = expected.keys().map(String::as_str).collect::<BTreeSet<_>>();
        let actual_ids = actual.keys().map(String::as_str).collect::<BTreeSet<_>>();
        if expected_ids != actual_ids {
            let missing = expected_ids
                .difference(&actual_ids)
                .copied()
                .collect::<Vec<_>>();
            let unexpected = actual_ids
                .difference(&expected_ids)
                .copied()
                .collect::<Vec<_>>();
            return Err(invalid_input(format!(
                "scenario metadata does not exactly cover reviewed feature inventory; \
                 missing={missing:?}, unexpected={unexpected:?}"
            )));
        }
        let mismatched = expected
            .iter()
            .filter_map(|(scenario_id, trusted)| {
                (actual.get(scenario_id) != Some(trusted)).then_some(scenario_id)
            })
            .collect::<Vec<_>>();
        if mismatched.is_empty() {
            Ok(())
        } else {
            Err(invalid_input(format!(
                "scenario metadata does not match reviewed Gherkin metadata; \
                 mismatched={mismatched:?}"
            )))
        }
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
        disposition: SourceDisposition::Accepted,
    }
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
