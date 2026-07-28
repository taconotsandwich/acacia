use std::{
    collections::BTreeSet,
    fs,
    path::{Component, Path, PathBuf},
};

use acacia_validation::{SourceAuthority, SourceDisposition, SourceProvenance, SourceUse};

use crate::{
    feature_corpus_digest, identify_feature_files, load_features, validate_feature_metadata,
    ScenarioMetadata,
};

use super::{invalid_input, AcceptanceQualificationError, INVENTORY_DOCUMENT};

pub(super) struct TrustedRepository {
    root: PathBuf,
    inventory: PathBuf,
    inventory_document: String,
}

impl TrustedRepository {
    pub(super) fn open(repository_root: &Path) -> Result<Self, AcceptanceQualificationError> {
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

    pub(super) fn inventory_source(&self, revision: &str) -> SourceProvenance {
        repository_source(
            revision,
            &self.inventory_document,
            "strictly validated scenario metadata inventory",
        )
    }

    pub(super) fn scenario_source(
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

    pub(super) fn require_complete_inventory(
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

    pub(super) fn feature_corpus_digest(
        &self,
    ) -> Result<acacia_validation::EvidenceDigest, AcceptanceQualificationError> {
        let features = load_features(&self.inventory).map_err(|error| {
            invalid_input(format!(
                "load trusted feature inventory {}: {error}",
                self.inventory.display()
            ))
        })?;
        let identities = identify_feature_files(&features).map_err(invalid_input)?;
        feature_corpus_digest(&identities).map_err(invalid_input)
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
