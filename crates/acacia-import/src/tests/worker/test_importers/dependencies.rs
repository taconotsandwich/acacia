use std::collections::BTreeMap;

use acacia_asset::{AssetKey, ImportAnalyzeRequest, ImportTarget, Importer, ImporterSettings};
use acacia_core::AssetId;

use super::DependencyChainImporter;

fn analyze_chain_file(
    file_name: &str,
    mut asset_ids_by_key: BTreeMap<AssetKey, AssetId>,
) -> Result<Vec<AssetId>, String> {
    let source_key = AssetKey::project(format!("assets/{file_name}")).unwrap();
    let asset_id = *asset_ids_by_key.entry(source_key.clone()).or_insert_with(AssetId::new);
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
