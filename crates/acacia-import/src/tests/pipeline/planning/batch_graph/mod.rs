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
