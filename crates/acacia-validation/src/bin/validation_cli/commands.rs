use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

use acacia_validation::{
    CompletenessInventory, CompletenessRatchet, EvidenceBundle, EvidenceBundleSet, EvidenceDigest,
    EvidenceMergeMode, SpecificationCandidate, SpecificationScanner, SpecificationSnapshot,
    SpecificationSnapshotSource, ValidationCatalog, ValidationOutcome,
};
use serde_json::{Value, json};

use super::{
    CliError, VerdictReport,
    parse::{SpecTarget, ValidationCommand},
};

pub(super) fn execute(command: ValidationCommand) -> Result<VerdictReport, CliError> {
    match command {
        ValidationCommand::CheckStructure {
            catalog,
            inventory,
            report_only,
        } => check_structure(&catalog, &inventory, report_only),
        ValidationCommand::Run {
            scope,
            catalog,
            inventory,
            bundle,
            report_only,
        } => run_scope(&scope, &catalog, &inventory, &bundle, report_only),
        ValidationCommand::Merge {
            bundles,
            mode,
            report_only,
        } => merge_bundles(&bundles, mode, report_only),
        ValidationCommand::SpecDiff {
            repository,
            from,
            target,
            report_only,
        } => spec_diff(&repository, &from, target, report_only),
    }
}

fn check_structure(
    catalog_path: &Path,
    inventory_path: &Path,
    report_only: bool,
) -> Result<VerdictReport, CliError> {
    let catalog = read_catalog(catalog_path)?;
    let inventory = read_inventory(inventory_path)?;
    let digest = require_inventory_catalog_match(&catalog, &inventory)?;
    let inventory_identity = inventory_identity(inventory_path, &inventory)?;
    let completeness = CompletenessRatchet::diagnose(&catalog, &inventory);
    let complete = completeness.is_complete();
    Ok(VerdictReport::new(
        "check-structure",
        complete,
        complete,
        report_only,
        if complete {
            "catalog and explicit completeness inventory satisfy the structural ratchet"
        } else {
            "catalog structure is valid but the completeness ratchet found coverage gaps"
        },
        json!({
            "catalogDigest": digest.as_str(),
            "catalogScope": catalog.scope,
            "requirementCount": catalog.requirements.len(),
            "inventoryDigest": inventory_identity.digest,
            "inventoryProvenance": inventory_identity.provenance,
            "findings": completeness.findings(),
        }),
    ))
}

fn run_scope(
    scope: &str,
    catalog_path: &Path,
    inventory_path: &Path,
    bundle_path: &Path,
    report_only: bool,
) -> Result<VerdictReport, CliError> {
    let catalog = read_catalog(catalog_path)?;
    let inventory = read_inventory(inventory_path)?;
    require_inventory_catalog_match(&catalog, &inventory)?;
    let inventory_identity = inventory_identity(inventory_path, &inventory)?;
    let bundle = read_bundle(bundle_path)?;
    if bundle.run().environment() != scope {
        return Ok(VerdictReport::new(
            "run",
            false,
            false,
            report_only,
            "evidence bundle does not belong to the requested scope",
            json!({
                "requestedScope": scope,
                "bundleScope": bundle.run().environment(),
                "runId": bundle.run().id().as_str(),
                "inventoryDigest": inventory_identity.digest,
                "inventoryProvenance": inventory_identity.provenance,
            }),
        ));
    }

    let assessment = match catalog.assess(&bundle) {
        Ok(assessment) => assessment,
        Err(error) => {
            return Ok(VerdictReport::new(
                "run",
                false,
                false,
                report_only,
                "evidence could not satisfy the catalog boundary",
                json!({
                    "scope": scope,
                    "runId": bundle.run().id().as_str(),
                    "inventoryDigest": inventory_identity.digest,
                    "inventoryProvenance": inventory_identity.provenance,
                    "error": error.to_string(),
                }),
            ));
        }
    };
    let gate_passed = !assessment.requirements.is_empty()
        && assessment
            .requirements
            .iter()
            .all(|requirement| requirement.outcome == ValidationOutcome::Passed);
    let completeness = CompletenessRatchet::diagnose(&catalog, &inventory);
    let complete = completeness.is_complete();
    let requirements = assessment
        .requirements
        .iter()
        .map(|requirement| {
            json!({
                "requirementId": requirement.requirement_id.as_str(),
                "outcome": requirement.outcome.as_str(),
                "explanation": requirement.explanation,
            })
        })
        .collect::<Vec<_>>();
    Ok(VerdictReport::new(
        "run",
        gate_passed,
        complete,
        report_only,
        match (gate_passed, complete) {
            (true, true) => "all required evidence passed for a complete catalog",
            (true, false) => "all cataloged evidence passed, but catalog coverage is incomplete",
            _ => "one or more cataloged evidence boundaries did not pass",
        },
        json!({
            "scope": scope,
            "runId": assessment.run_id.as_str(),
            "catalogOutcome": assessment.outcome().as_str(),
            "inventoryDigest": inventory_identity.digest,
            "inventoryProvenance": inventory_identity.provenance,
            "completenessFindings": completeness.findings(),
            "requirements": requirements,
        }),
    ))
}

struct InventoryIdentity {
    digest: String,
    provenance: Value,
}

fn inventory_identity(
    path: &Path,
    inventory: &CompletenessInventory,
) -> Result<InventoryIdentity, CliError> {
    let digest = inventory
        .digest()
        .map_err(|error| CliError::new(error.to_string()))?;
    Ok(InventoryIdentity {
        digest: digest.as_str().to_owned(),
        provenance: json!({
            "artifact": path.display().to_string(),
            "encoding": "canonical-json",
            "workspaceSubjectCount": inventory.workspace_subjects().len(),
            "coverageMappingCount": inventory.coverage().len(),
            "configurationCount": inventory.configurations().len(),
            "evidenceRegistrationCount": inventory.evidence().len(),
            "exclusionCount": inventory.exclusions().len(),
        }),
    })
}

fn merge_bundles(
    bundle_paths: &[PathBuf],
    mode: EvidenceMergeMode,
    report_only: bool,
) -> Result<VerdictReport, CliError> {
    let bundles = bundle_paths
        .iter()
        .map(|path| read_bundle(path))
        .collect::<Result<Vec<_>, _>>()?;
    let bundle_count = bundles.len();
    let merged = match EvidenceBundleSet::merge(mode, bundles) {
        Ok(merged) => merged,
        Err(error) => {
            return Ok(VerdictReport::new(
                "merge",
                false,
                false,
                report_only,
                "evidence bundles cannot be merged",
                json!({
                    "mode": merge_mode_name(mode),
                    "bundleCount": bundle_count,
                    "error": error.to_string(),
                }),
            ));
        }
    };
    let encoded = merged.encode_json();
    let bundle_set = serde_json::from_str::<Value>(&encoded)
        .expect("a canonical evidence bundle set is valid JSON");
    Ok(VerdictReport::new(
        "merge",
        true,
        false,
        report_only,
        "evidence bundles merged; requirement completeness was not assessed",
        json!({
            "mode": merge_mode_name(mode),
            "bundleCount": bundle_count,
            "repositoryCommit": merged.repository_commit().as_str(),
            "catalogDigest": merged.catalog_digest().as_str(),
            "bundleSet": bundle_set,
        }),
    ))
}

fn spec_diff(
    repository: &Path,
    from: &str,
    target: SpecTarget,
    report_only: bool,
) -> Result<VerdictReport, CliError> {
    let base = SpecificationScanner::scan_revision(repository, from)
        .map_err(|error| CliError::new(error.to_string()))?;
    let target = match target {
        SpecTarget::Revision(revision) => {
            SpecificationScanner::scan_revision(repository, &revision)
                .map_err(|error| CliError::new(error.to_string()))?
        }
        SpecTarget::Worktree(path) => SpecificationScanner::scan_worktree(path)
            .map_err(|error| CliError::new(error.to_string()))?,
    };
    ensure_comparable_sources(&base.source, &target.source)?;
    let base_candidates = candidate_index(&base);
    let target_candidates = candidate_index(&target);
    let added = target_candidates
        .iter()
        .filter(|(id, _)| !base_candidates.contains_key(*id))
        .map(|(_, candidate)| candidate_json(candidate))
        .collect::<Vec<_>>();
    let removed = base_candidates
        .iter()
        .filter(|(id, _)| !target_candidates.contains_key(*id))
        .map(|(_, candidate)| candidate_json(candidate))
        .collect::<Vec<_>>();
    let changed = target_candidates
        .iter()
        .filter_map(|(id, candidate)| {
            let previous = base_candidates.get(id)?;
            (previous.content_digest != candidate.content_digest).then(|| {
                json!({
                    "id": id,
                    "beforeDigest": previous.content_digest,
                    "afterDigest": candidate.content_digest,
                })
            })
        })
        .collect::<Vec<_>>();
    let gate_passed = added.is_empty() && removed.is_empty() && changed.is_empty();
    Ok(VerdictReport::new(
        "spec-diff",
        gate_passed,
        gate_passed,
        report_only,
        if gate_passed {
            "specification candidate set is unchanged"
        } else {
            "specification candidates changed and require explicit triage"
        },
        json!({
            "baseDigest": base.digest,
            "targetDigest": target.digest,
            "targetDirty": target.source.is_dirty(),
            "added": added,
            "changed": changed,
            "removed": removed,
        }),
    ))
}

fn read_catalog(path: &Path) -> Result<ValidationCatalog, CliError> {
    let encoded = read_text(path, "catalog")?;
    ValidationCatalog::parse_json(&encoded).map_err(|error| CliError::new(error.to_string()))
}

fn read_bundle(path: &Path) -> Result<EvidenceBundle, CliError> {
    let encoded = read_text(path, "evidence bundle")?;
    EvidenceBundle::parse_json(&encoded).map_err(|error| CliError::new(error.to_string()))
}

fn read_inventory(path: &Path) -> Result<CompletenessInventory, CliError> {
    let encoded = read_text(path, "completeness inventory")?;
    CompletenessInventory::parse_json(&encoded).map_err(|error| CliError::new(error.to_string()))
}

fn require_inventory_catalog_match(
    catalog: &ValidationCatalog,
    inventory: &CompletenessInventory,
) -> Result<EvidenceDigest, CliError> {
    let actual = catalog
        .digest()
        .map_err(|error| CliError::new(error.to_string()))?;
    if inventory.catalog_digest() != &actual {
        return Err(CliError::new(format!(
            "completeness inventory is bound to catalog digest {}, but the loaded catalog digest is {}",
            inventory.catalog_digest(),
            actual
        )));
    }
    Ok(actual)
}

fn read_text(path: &Path, label: &str) -> Result<String, CliError> {
    fs::read_to_string(path).map_err(|error| {
        CliError::new(format!(
            "could not read {label} {}: {error}",
            path.display()
        ))
    })
}

fn merge_mode_name(mode: EvidenceMergeMode) -> &'static str {
    match mode {
        EvidenceMergeMode::Development => "development",
        EvidenceMergeMode::Release => "release",
    }
}

fn candidate_index(snapshot: &SpecificationSnapshot) -> BTreeMap<&str, &SpecificationCandidate> {
    snapshot
        .candidates
        .iter()
        .map(|candidate| (candidate.id.as_str(), candidate))
        .collect()
}

fn candidate_json(candidate: &SpecificationCandidate) -> Value {
    json!({
        "id": candidate.id.as_str(),
        "contentDigest": candidate.content_digest,
    })
}

fn ensure_comparable_sources(
    base: &SpecificationSnapshotSource,
    target: &SpecificationSnapshotSource,
) -> Result<(), CliError> {
    let base_repository = source_repository(base);
    let target_repository = source_repository(target);
    if base_repository != target_repository {
        return Err(CliError::new(
            "spec-diff inputs resolve to different repositories",
        ));
    }
    if let SpecificationSnapshotSource::Worktree {
        repository,
        selected_path,
        ..
    } = target
    {
        if selected_path != repository {
            return Err(CliError::new(
                "spec-diff worktree path must select the repository root",
            ));
        }
    }
    Ok(())
}

fn source_repository(source: &SpecificationSnapshotSource) -> &Path {
    match source {
        SpecificationSnapshotSource::GitRevision { repository, .. }
        | SpecificationSnapshotSource::Worktree { repository, .. } => repository,
    }
}
