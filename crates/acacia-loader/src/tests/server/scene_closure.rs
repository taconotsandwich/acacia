#[test]
fn scene_closures_can_follow_dependencies_discovered_by_loaders() {
    let parent = AssetId::new();
    let leaf = AssetId::new();
    let (catalog, _) = make_dep_catalog(&[(parent, "parent", &[]), (leaf, "leaf", &[])]);
    let payload = format!("parent|{leaf}");
    let server = dependency_test_server(&catalog, &[(parent, payload.as_bytes()), (leaf, b"leaf")]);
    let handle = server.load::<TextAsset>(parent);
    wait_for_dependency_graph(&server, &handle);
    assert_eq!(handle.state(), HandleState::Loaded);
    assert_eq!(server.dependencies_of(parent), vec![leaf]);
    assert_eq!(server.dependents_of(leaf), vec![parent]);
    server.perform_reload(parent, b"parent without dependencies").unwrap();
    assert!(server.dependencies_of(parent).is_empty());
    assert!(server.dependents_of(leaf).is_empty());
}
