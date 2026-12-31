use std::collections::{BTreeMap, BTreeSet};
use std::fs;

use acacia_asset::{
    AssetKey, ImportActionIdentity, ImportAnalysis, ImportAnalyzeRequest, ImportAssetDependency, ImportPrimaryInput,
    ImportRecord, ImportSourceInput, ImportTarget, ImporterActionIdentity, ImporterImplementation, ImporterSettings,
    ManifestOutput, hash_bytes,
};
use acacia_import_protocol::WorkerInitialization;

use super::*;
use crate::registry::ImporterRegistry;
use crate::test_support::fixture_worker_path;

#[test]
fn current_prerequisite_sources_resolves_published_claim_owner_by_asset_id_only() {
    let project = tempfile::tempdir().expect("create project tempdir");
    let project_root = project.path().canonicalize().expect("canonical project root");
    let asset_dir = project_root.join("assets");
    fs::create_dir(&asset_dir).expect("create assets dir");

    let target = ImportTarget::default();
    let initialization =
        WorkerInitialization::new("acacia-test-engine", target.clone(), vec!["acacia-core".to_owned()])
            .expect("fixture initialization");
    let registry = ImporterRegistry::start_worker(
        &fixture_worker_path(),
        &initialization,
        crate::ImportPreparationControl::default(),
    )
    .expect("start fixture worker");
    let mut pipeline = ImportPipeline::with_importer_registry(&project_root, registry, None);

    let owner_id = pipeline
        .importer_registry
        .register_imported_source(&mut pipeline.registry, "assets/owner.txt", "acacia.loader.text")
        .expect("register owner source");
    let shared_id = pipeline
        .registry
        .register_authored_source("assets/shared.auxiliary", "AuxiliaryAsset")
        .expect("register authored auxiliary source");
    let consumer_id = pipeline
        .importer_registry
        .register_imported_source(&mut pipeline.registry, "assets/consumer.txt", "acacia.loader.text")
        .expect("register consumer source");

    let owner_key = AssetKey::project("assets/owner.txt").expect("owner key");
    let shared_key = AssetKey::project("assets/shared.auxiliary").expect("shared key");
    let consumer_key = AssetKey::project("assets/consumer.txt").expect("consumer key");

    let importer = ImporterActionIdentity::new(
        "copy",
        "v1",
        "v1",
        "acacia-core",
        "acacia-test-engine",
        ImporterImplementation::BuiltIn,
    )
    .expect("importer identity");

    let owner_action = ImportActionIdentity::new(
        ImportPrimaryInput::new(owner_id, owner_key.clone(), hash_bytes(b"owner")).expect("owner primary"),
        vec![ImportSourceInput::new(shared_key.clone(), Some(hash_bytes(b"shared")), true).expect("claimed input")],
        Vec::new(),
        ImporterSettings::empty(),
        target.clone(),
        importer.clone(),
    )
    .expect("owner action");
    pipeline
        .manifest
        .upsert(ImportRecord {
            action: owner_action,
            outputs: vec![ManifestOutput {
                asset_id: owner_id,
                subasset: None,
                type_name: "acacia.loader.text".to_owned(),
                object_sha256: hash_bytes(b"owner-out"),
                dependencies: Vec::new(),
                references: Vec::new(),
            }],
        })
        .expect("record published owner claim");

    let consumer_path = asset_dir.join("consumer.txt");
    let analyze_request = ImportAnalyzeRequest::new(
        consumer_id,
        consumer_key.clone(),
        consumer_path.to_string_lossy(),
        asset_dir.to_string_lossy(),
        ImporterSettings::empty(),
        target.clone(),
        BTreeMap::from([
            (owner_key.clone(), owner_id),
            (shared_key, shared_id),
            (consumer_key.clone(), consumer_id),
        ]),
    )
    .expect("consumer analyze request");
    let analysis = ImportAnalysis::new("v1")
        .expect("consumer analysis")
        .with_asset_dependencies(vec![shared_id])
        .expect("asset-id dependency without string references");
    let planning_action = ImportActionIdentity::new(
        ImportPrimaryInput::new(consumer_id, consumer_key, hash_bytes(b"consumer")).expect("consumer primary"),
        Vec::new(),
        vec![ImportAssetDependency::new(shared_id, None, Vec::new()).expect("asset-id dependency")],
        ImporterSettings::empty(),
        target,
        importer,
    )
    .expect("consumer planning action");

    let candidate = Candidate {
        planned: PlannedImport {
            path: consumer_path,
            asset_id: consumer_id,
            importer_id: "copy".to_owned(),
            relative_path: "consumer.txt".to_owned(),
            analyze_request,
            analysis,
            planning_action,
            internal_dependencies: Vec::new(),
        },
    };

    assert_eq!(
        pipeline.current_prerequisite_sources(&[candidate]),
        BTreeSet::from([owner_key])
    );
}
