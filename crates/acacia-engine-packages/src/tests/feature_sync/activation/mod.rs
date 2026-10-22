use super::*;

#[test]
fn weak_forward_keeps_feature_escalation_on_an_existing_data_dependency() {
    let package_ids = catalog().iter().map(|spec| spec.id).collect();
    let manifest = CargoManifestInfo {
        features: BTreeMap::from([
            ("data".into(), vec!["dep:acacia-render2d".into()]),
            ("ffi".into(), vec!["acacia-render2d/render".into()]),
        ]),
        dependencies: BTreeMap::new(),
        build_dependencies: BTreeMap::new(),
    };
    assert_eq!(
        incremental_feature_dependencies(
            &manifest,
            &package_ids,
            "ffi",
            &BTreeSet::from(["data".into()]),
        ),
        BTreeSet::from(["acacia-render2d".into()]),
        "a new feature on an existing dependency still needs attribution",
    );
}

#[test]
fn weak_forward_attributes_new_edges_beyond_its_owners_data_features() {
    let package_ids = catalog().iter().map(|spec| spec.id).collect();
    let manifest = CargoManifestInfo {
        features: BTreeMap::from([
            ("data".into(), vec!["dep:acacia-render2d".into()]),
            (
                "physics".into(),
                vec!["data".into(), "dep:acacia-physics2d".into()],
            ),
            (
                "ffi".into(),
                vec!["data".into(), "dep:acacia-render".into()],
            ),
        ]),
        dependencies: BTreeMap::new(),
        build_dependencies: BTreeMap::new(),
    };
    assert_eq!(
        incremental_feature_dependencies(
            &manifest,
            &package_ids,
            "physics",
            &BTreeSet::from(["data".into()]),
        ),
        BTreeSet::from(["acacia-physics2d".into()]),
    );
    assert_eq!(
        incremental_feature_dependencies(
            &manifest,
            &package_ids,
            "ffi",
            &BTreeSet::from(["data".into(), "ffi".into()]),
        ),
        BTreeSet::from(["acacia-render".into()]),
        "the forwarded feature cannot hide its own new render dependency",
    );
}
