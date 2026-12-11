use std::collections::BTreeMap;

use acacia_asset::{
    AssetKey, ImportActionIdentity, ImportAnalyzeRequest, ImportAssetDependency, ImportExecuteRequest,
    ImportPrimaryInput, ImportTarget, Importer, ImporterActionIdentity, ImporterImplementation, ImporterSettings,
    hash_bytes,
};
use acacia_core::AssetId;

use super::{DependencyChainImporter, required_asset_reference};

fn analyze_chain_file(
    file_name: &str,
    mut asset_ids_by_key: BTreeMap<AssetKey, AssetId>,
) -> Result<Vec<AssetId>, String> {
    let source_key = AssetKey::project(format!("assets/{file_name}")).unwrap();
    let asset_id = *asset_ids_by_key.entry(source_key.clone()).or_default();
    let request = ImportAnalyzeRequest::new(
        asset_id,
        source_key,
        format!("/project/assets/{file_name}"),
        "/project/assets",
        ImporterSettings::empty(),
        ImportTarget::default(),
        asset_ids_by_key,
    )
    .unwrap();
    DependencyChainImporter::new()
        .analyze(&request)
        .map(|analysis| analysis.asset_dependencies().to_vec())
        .map_err(|error| error.to_string())
}

#[test]
fn dependency_chain_importer_resolves_middle_and_root_links() {
    let root_key = AssetKey::project("assets/a-root.chain").unwrap();
    let middle_key = AssetKey::project("assets/b-middle.chain").unwrap();
    let leaf_key = AssetKey::project("assets/c-leaf.chain").unwrap();
    let root_id = AssetId::new();
    let middle_id = AssetId::new();
    let leaf_id = AssetId::new();
    let by_key = BTreeMap::from([(root_key, root_id), (middle_key, middle_id), (leaf_key, leaf_id)]);

    assert_eq!(
        analyze_chain_file("c-leaf.chain", by_key.clone()).unwrap(),
        Vec::<AssetId>::new()
    );
    assert_eq!(
        analyze_chain_file("b-middle.chain", by_key.clone()).unwrap(),
        vec![leaf_id]
    );
    assert_eq!(
        analyze_chain_file("a-root.chain", by_key.clone()).unwrap(),
        vec![middle_id]
    );
    let error = analyze_chain_file("unknown.chain", by_key).expect_err("unknown chain file must fail");
    assert!(error.contains("unexpected dependency-chain source"), "{error}");
}

/// An execute request of the dependency-chain importer whose action holds
/// `dependency` under `reference`.
fn execute_request_with(reference: &str, dependency: AssetId) -> ImportExecuteRequest {
    let primary = ImportPrimaryInput::new(
        AssetId::new(),
        AssetKey::project("assets/b-middle.chain").unwrap(),
        hash_bytes(b"middle"),
    )
    .unwrap();
    let identity = ImportActionIdentity::new(
        primary,
        Vec::new(),
        vec![ImportAssetDependency::new(dependency, None, vec![reference.to_string()]).unwrap()],
        ImporterSettings::empty(),
        ImportTarget::default(),
        ImporterActionIdentity::new(
            "test-dependency-chain",
            "v1",
            "test",
            super::PACKAGE_DEPENDENCY_CHAIN,
            "test-engine",
            ImporterImplementation::BuiltIn,
        )
        .unwrap(),
    )
    .unwrap();
    ImportExecuteRequest::new(
        identity,
        "/project/assets/b-middle.chain",
        "/project/cache",
        "/project/assets",
    )
    .unwrap()
}

#[test]
fn a_required_reference_is_its_dependency_or_an_error_naming_it() {
    let leaf = AssetId::new();
    let request = execute_request_with("project://assets/c-leaf.chain", leaf);
    assert_eq!(
        required_asset_reference(&request, "project://assets/c-leaf.chain").unwrap(),
        leaf
    );
    let error = required_asset_reference(&request, "project://assets/missing.chain")
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("test dependency did not resolve: project://assets/missing.chain"),
        "{error}"
    );
}
