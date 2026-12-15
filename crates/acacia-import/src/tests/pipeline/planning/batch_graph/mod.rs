use acacia_asset::REGISTRY_SCHEMA as FIXTURE_REGISTRY_SCHEMA;

use std::fs;

use acacia_asset::{
    AssetRegistry, ImportActionIdentity, ImportAnalysis, ImportAnalyzeRequest, ImportPrimaryInput,
    ImporterActionIdentity, ImporterImplementation, ImporterSettings, Sha256Digest, hash_bytes,
};

use super::*;
use crate::pipeline::planning::PlannedImport;

#[test]
fn suppressed_claimed_candidate_dependency_resolves_to_retained_owner() {
    let owner = AssetKey::project("assets/owner.source").unwrap();
    let claimed = AssetKey::project("assets/claimed.source").unwrap();
    let dependency = AssetId::new();
    let index_by_source = BTreeMap::from([(owner.clone(), 0)]);
    let claimed_candidates = BTreeMap::from([(claimed.clone(), dependency)]);
    let claimed_source_by_id = HashMap::from([(dependency, claimed.clone())]);
    let claimed_owner_by_source = BTreeMap::from([(claimed, owner)]);
    let target = ImportTarget::default();

    assert_eq!(
        resolve_dependency_owner(
            dependency,
            &[],
            &index_by_source,
            &HashMap::new(),
            &claimed_candidates,
            &claimed_source_by_id,
            &claimed_owner_by_source,
            &AssetRegistry::new(),
            &ImportManifest::new(target.clone()),
            Path::new("/project"),
            &target,
        )
        .unwrap(),
        Some(DependencyOwner::ClaimOwner(0))
    );
}

#[test]
fn direct_and_claimed_owner_conflict_is_rejected() {
    let direct_owner = AssetKey::project("assets/direct.source").unwrap();
    let claim_owner = AssetKey::project("assets/claim-owner.source").unwrap();
    let claimed = AssetKey::project("assets/claimed.source").unwrap();
    let direct_id = AssetId::new();
    let index_by_source = BTreeMap::from([(direct_owner, 0), (claim_owner.clone(), 1)]);
    let index_by_primary = HashMap::from([(direct_id, 0)]);
    let claimed_owner_by_source = BTreeMap::from([(claimed, claim_owner)]);
    let target = ImportTarget::default();

    let failure = resolve_dependency_owner(
        direct_id,
        &["project://assets/claimed.source".to_string()],
        &index_by_source,
        &index_by_primary,
        &BTreeMap::new(),
        &HashMap::new(),
        &claimed_owner_by_source,
        &AssetRegistry::new(),
        &ImportManifest::new(target.clone()),
        Path::new("/project"),
        &target,
    )
    .unwrap_err();
    assert!(
        failure.message().contains("resolves to conflicting import sources"),
        "{failure}"
    );
}

#[test]
fn direct_subasset_and_claimed_dependencies_populate_expected_internal_outputs() {
    let project = tempfile::tempdir().unwrap();
    let project_root = project.path().canonicalize().unwrap();
    let asset_dir = project_root.join("assets");
    fs::create_dir(&asset_dir).unwrap();
    let owner_path = asset_dir.join("owner.source");
    let claimed_path = asset_dir.join("claimed.source");
    let consumer_path = asset_dir.join("consumer.source");
    fs::write(&owner_path, b"owner").unwrap();
    fs::write(&claimed_path, b"claimed").unwrap();
    fs::write(&consumer_path, b"consumer").unwrap();

    let owner_id = AssetId::new();
    let owner_subasset_id = AssetId::subasset(owner_id, "child/0");
    let claimed_id = AssetId::new();
    let consumer_id = AssetId::new();
    let owner_key = AssetKey::project("assets/owner.source").unwrap();
    let claimed_key = AssetKey::project("assets/claimed.source").unwrap();
    let consumer_key = AssetKey::project("assets/consumer.source").unwrap();
    let target = ImportTarget::default();
    let asset_ids_by_key = BTreeMap::from([
        (owner_key.clone(), owner_id),
        (claimed_key.clone(), claimed_id),
        (consumer_key.clone(), consumer_id),
    ]);

    let make_candidate = |path: &Path, relative: &str, asset_id: AssetId, key: &AssetKey, references: &[&str]| {
        let request = ImportAnalyzeRequest::new(
            asset_id,
            key.clone(),
            path.to_string_lossy(),
            asset_dir.to_string_lossy(),
            ImporterSettings::empty(),
            target.clone(),
            asset_ids_by_key.clone(),
        )
        .unwrap();
        let analysis = ImportAnalysis::new("v1")
            .unwrap()
            .with_resolved_asset_references(&request, references.iter().copied())
            .unwrap();
        let primary = ImportPrimaryInput::new(asset_id, key.clone(), hash_bytes(b"source")).unwrap();
        let deps = analysis
            .asset_dependencies()
            .iter()
            .map(|dep_id| {
                let refs = analysis
                    .resolved_asset_references()
                    .iter()
                    .filter(|(_, id)| **id == *dep_id)
                    .map(|(reference, _)| reference.clone())
                    .collect();
                acacia_asset::ImportAssetDependency::new(*dep_id, None::<Sha256Digest>, refs).unwrap()
            })
            .collect();
        let action = ImportActionIdentity::new(
            primary,
            Vec::new(),
            deps,
            ImporterSettings::empty(),
            target.clone(),
            ImporterActionIdentity::new(
                "test-importer",
                "v1",
                "v1",
                "test-pkg",
                "acacia-test-engine",
                ImporterImplementation::BuiltIn,
            )
            .unwrap(),
        )
        .unwrap();
        Candidate {
            planned: PlannedImport {
                path: path.to_path_buf(),
                asset_id,
                importer_id: "test-importer".to_string(),
                relative_path: relative.to_string(),
                analyze_request: request,
                analysis,
                planning_action: action,
                internal_dependencies: Vec::new(),
            },
        }
    };

    let candidates = vec![
        make_candidate(
            &consumer_path,
            "consumer.source",
            consumer_id,
            &consumer_key,
            &[
                "project://assets/owner.source#child/0",
                "project://assets/claimed.source",
            ],
        ),
        make_candidate(&owner_path, "owner.source", owner_id, &owner_key, &[]),
    ];
    let claimed_candidates = BTreeMap::from([(claimed_key.clone(), claimed_id)]);
    let claimed_owner_by_source = BTreeMap::from([(claimed_key, owner_key)]);

    let plan = build_batch_plan(
        candidates,
        &claimed_candidates,
        &claimed_owner_by_source,
        &AssetRegistry::new(),
        &ImportManifest::new(target.clone()),
        &project_root,
        &target,
    )
    .unwrap();

    let mut expected = vec![owner_id, owner_subasset_id];
    expected.sort_by_key(AssetId::value);
    assert_eq!(plan.actions[0].as_ref().unwrap().internal_dependencies, expected);
    assert_eq!(plan.graph.topological_order().unwrap(), vec![1, 0]);
}

#[test]
fn a_reference_to_an_imported_source_outside_the_batch_fails_the_plan() {
    let source = AssetId::new();
    let registry = acacia_asset::AssetRegistry::from_toml(&format!(
        r#"
schema = {FIXTURE_REGISTRY_SCHEMA}

[[assets]]
id = "{source}"
path = "assets/model.txt"
key = "project://assets/model.txt"
type_name = "acacia.core.text"
labels = []

[assets.importer]
importer_id = "copy"

[assets.importer.settings]
"#
    ))
    .unwrap();
    let target = ImportTarget::default();

    let failure = resolve_dependency_owner(
        AssetId::new(),
        &["project://assets/model.txt".to_string()],
        &BTreeMap::new(),
        &HashMap::new(),
        &BTreeMap::new(),
        &HashMap::new(),
        &BTreeMap::new(),
        &registry,
        &ImportManifest::new(target.clone()),
        Path::new("/project"),
        &target,
    )
    .unwrap_err();
    assert!(
        failure
            .message()
            .contains("requires importer-managed source `project://assets/model.txt` outside the batch"),
        "{failure}"
    );
}
