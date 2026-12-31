//! What a worker resolves references with when the registry changes, when it
//! is replaced and when it serves several passes.

use std::collections::BTreeMap;

use acacia_asset::ImportAnalyzeRequest;

use super::*;
use crate::worker::test_importers::PACKAGE_DEPENDENCY_CHAIN;

const CHAIN_IMPORTER_ID: &str = "test-dependency-chain";

fn chain_registry(max_workers: usize) -> ImporterRegistry {
    let initialization = WorkerInitialization::new(
        ENGINE_IDENTITY,
        ImportTarget::default(),
        vec![
            "acacia-core".to_string(),
            PACKAGE_DEPENDENCY_CHAIN.to_string(),
            PACKAGE_ID.to_string(),
        ],
    )
    .unwrap();
    ImporterRegistry::start_worker_with_config(
        &fixture_worker_path(),
        &initialization,
        pool_config(max_workers, Duration::from_secs(5), Duration::from_secs(5)),
        crate::ImportPreparationControl::default(),
    )
    .unwrap()
}

/// The request to analyze `b-middle.chain`, which depends on `c-leaf.chain`,
/// in a registry that knows the leaf as `leaf`.
fn middle_request(assets: &Path, leaf: AssetId) -> ImportAnalyzeRequest {
    let source_key = AssetKey::project("assets/b-middle.chain").unwrap();
    let leaf_key = AssetKey::project("assets/c-leaf.chain").unwrap();
    let asset_id = source_key.deterministic_id();
    let asset_ids_by_key = BTreeMap::from([(source_key.clone(), asset_id), (leaf_key, leaf)]);
    ImportAnalyzeRequest::new(
        asset_id,
        source_key,
        assets.join("b-middle.chain").to_string_lossy(),
        assets.to_string_lossy(),
        ImporterSettings::empty(),
        ImportTarget::default(),
        asset_ids_by_key,
    )
    .unwrap()
}

fn assert_depends_on(registry: &ImporterRegistry, request: &ImportAnalyzeRequest, leaf: AssetId) {
    let analysis = registry.analyze(CHAIN_IMPORTER_ID, request).unwrap();
    assert_eq!(analysis.asset_dependencies(), [leaf]);
}

#[test]
fn an_analysis_resolves_with_the_asset_ids_of_its_own_pass() {
    let project = tempfile::tempdir().unwrap();
    let registry = chain_registry(1);
    let [before, after] = [AssetId::new(), AssetId::new()];
    let first = middle_request(project.path(), before);
    let second = middle_request(project.path(), after);

    assert_depends_on(&registry, &first, before);
    assert_depends_on(&registry, &second, after);
    assert_depends_on(&registry, &first, before);
}

#[test]
fn a_replacement_worker_resolves_with_the_asset_ids_of_the_pass() {
    let project = tempfile::tempdir().unwrap();
    let registry = chain_registry(1);
    let leaf = AssetId::new();
    let request = middle_request(project.path(), leaf);
    assert_depends_on(&registry, &request, leaf);

    let abort = probe_request(project.path(), "abort.supervisor", "abort");
    registry.execute(IMPORTER_ID, &abort.request, &mut ()).unwrap_err();

    assert_depends_on(&registry, &request, leaf);
    assert_eq!(registry.worker_spawn_count(), 2);
}

#[test]
fn passes_that_share_the_workers_keep_their_own_asset_ids() {
    let project = tempfile::tempdir().unwrap();
    let registry = chain_registry(2);

    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                let leaf = AssetId::new();
                let request = middle_request(project.path(), leaf);
                for _ in 0..25 {
                    assert_depends_on(&registry, &request, leaf);
                }
            });
        }
    });
}
