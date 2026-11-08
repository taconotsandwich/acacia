use super::*;

#[test]
fn live_model_dirty_tracking_gate_matches_its_feature_sets() {
    let inventory = CargoInventory::workspace(&acacia_dev_support::workspace_root().unwrap())
        .expect("live inventory");
    let model_dirty = &inventory.packages["acacia-import"]
        .targets
        .iter()
        .find(|target| target.name == "integration")
        .expect("acacia-import integration target")
        .module_feature_gates["model_dirty_tracking"]
        .predicate;
    assert_eq!(
        model_dirty.canonical(),
        "all(+import-worker-fixtures,any(+acacia-import-obj,all(+acacia-animation3d,+acacia-import-gltf)))"
    );
    for enabled in [
        BTreeSet::from([
            "acacia-import-obj".to_owned(),
            "import-worker-fixtures".to_owned(),
        ]),
        BTreeSet::from([
            "acacia-animation3d".to_owned(),
            "acacia-import-gltf".to_owned(),
            "import-worker-fixtures".to_owned(),
        ]),
    ] {
        assert!(model_dirty.matches(&enabled), "{enabled:?}");
    }
    for disabled in [
        BTreeSet::from(["acacia-import-obj".to_owned()]),
        BTreeSet::from([
            "acacia-import-gltf".to_owned(),
            "import-worker-fixtures".to_owned(),
        ]),
    ] {
        assert!(!model_dirty.matches(&disabled), "{disabled:?}");
    }
}
