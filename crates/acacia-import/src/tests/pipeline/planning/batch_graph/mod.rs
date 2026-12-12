use acacia_asset::REGISTRY_SCHEMA as FIXTURE_REGISTRY_SCHEMA;

use super::*;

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
            &acacia_asset::AssetRegistry::new(),
            &ImportManifest::new(target.clone()),
            Path::new("/project"),
            &target,
        )
        .unwrap(),
        Some(0)
    );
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
