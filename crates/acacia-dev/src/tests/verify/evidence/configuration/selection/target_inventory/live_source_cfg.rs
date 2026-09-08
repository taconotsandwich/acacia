use super::*;

#[test]
fn live_source_cfg_inventory_pins_feature_and_platform_projection() {
    let roots = CargoInventory::workspace_source_cfg_roots(&crate::workspace_root().unwrap())
        .expect("live source cfg roots");
    assert_eq!(roots.len(), 43, "source cfg roots: {roots:#?}");
    assert_eq!(
        roots
            .iter()
            .filter(|(_, _, predicate)| predicate.is_some())
            .count(),
        37
    );
    assert_eq!(
        roots
            .iter()
            .find(|(package, target, _)| {
                package == "acacia-dev" && target == "backend_conformance"
            })
            .map(|(_, _, predicate)| predicate.as_ref()),
        Some(None)
    );
    assert_eq!(
        roots
            .iter()
            .find(|(package, target, _)| { package == "acacia-dev" && target == "net_impairment" })
            .map(|(_, _, predicate)| predicate.as_ref()),
        Some(None)
    );
    assert_eq!(
        roots
            .iter()
            .find(|(package, target, _)| package == "acacia-dev" && target == "mutants")
            .map(|(_, _, predicate)| predicate.as_ref()),
        Some(None)
    );
    let video_presentation = roots
        .iter()
        .find(|(package, target, _)| {
            package == "acacia-editor-runtime" && target == "video_presentation"
        })
        .and_then(|(_, _, predicate)| predicate.as_ref())
        .expect("video presentation source predicate");
    assert_eq!(
        video_presentation.canonical(),
        "all(+editor-package-acacia-rendering,+editor-package-acacia-video)"
    );
    let model_dirty = roots
        .iter()
        .find(|(package, target, _)| package == "acacia-import" && target == "model_dirty_tracking")
        .and_then(|(_, _, predicate)| predicate.as_ref())
        .expect("model dirty source predicate");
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
