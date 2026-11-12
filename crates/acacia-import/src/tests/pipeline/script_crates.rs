#[cfg(unix)]
#[test]
fn discovery_never_reads_a_script_crate_below_the_assets() {
    let asset_dir = make_temp_dir();
    let project_root = asset_dir.parent().expect("project root").to_path_buf();
    let script_crate = asset_dir.join("scripts/rust");
    fs::create_dir_all(script_crate.join("tests/editor")).expect("create script crate tests");
    fs::create_dir_all(script_crate.join("target/debug")).expect("create script crate target");
    fs::write(script_crate.join("tests/editor/fixture.txt"), b"embedded").expect("write fixture");
    fs::write(script_crate.join("target/debug/output.txt"), b"built").expect("write output");
    let outside = project_root.join("outside.txt");
    fs::write(&outside, b"outside").expect("write outside file");
    std::os::unix::fs::symlink(&outside, script_crate.join("target/debug/linked.txt"))
        .expect("create build symlink");
    fs::write(asset_dir.join("scripts/rust.txt"), b"asset").expect("write sibling asset");

    let initialization = acacia_import_protocol::WorkerInitialization::new(
        "acacia-test-engine",
        acacia_asset::ImportTarget::default(),
        vec!["acacia-core".to_string()],
        Vec::new(),
    )
    .expect("fixture worker initialization must be valid")
    .with_script_crates(vec![
        acacia_asset::AssetKey::project("scripts/rust").expect("script crate key"),
    ]);
    let registry = crate::registry::ImporterRegistry::start_worker_with_config(
        &crate::test_support::fixture_worker_path(),
        &initialization,
        crate::worker::WorkerPoolConfig::default(),
        crate::ImportPreparationControl::default(),
    )
    .expect("fixture worker must start");
    let mut pipeline = ImportPipeline::with_importer_registry(&project_root, registry, None);

    pipeline
        .import_all()
        .expect("a symlink inside a script crate must not fail discovery");
    let imported = pipeline
        .registry()
        .all_entries()
        .iter()
        .map(|entry| entry.path().to_string())
        .collect::<Vec<_>>();
    assert_eq!(imported, ["assets/scripts/rust.txt"]);

    fs::remove_dir_all(project_root).ok();
}
