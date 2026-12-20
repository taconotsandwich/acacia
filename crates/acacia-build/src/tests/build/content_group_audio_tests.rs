#[test]
fn pack_content_groups_writes_group_files() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();

    let id_a = AssetId::new();
    let id_b = AssetId::new();

    std::fs::write(
        project_dir.join("acacia.toml"),
        format!(
            r#"
[project]
name = "test"
[engine]
version = "0.1.0"

[engine.packages]
enabled = ["acacia-rendering", "acacia-audio"]

[assets.labels]
ui = ["{id_a}"]
common = ["{id_a}", "{id_b}"]

[assets.content_groups.core]
labels = ["ui", "common"]
always_loaded = true
compression = "lz4"
"#,
        ),
    )
    .unwrap();

    std::fs::create_dir_all(project_dir.join("assets")).unwrap();

    write_import_output(
        project_dir,
        &test_target(),
        id_a,
        "ui-button.texture",
        b"asset-a-data",
    );
    write_import_output(
        project_dir,
        &test_target(),
        id_b,
        "click.audio",
        b"asset-b-data",
    );

    let registry_toml = write_registry_toml(&[(id_a, "textures/ui_button.png"), (id_b, "audio/click.wav")]);
    write_project_registry(project_dir, &registry_toml);

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    build_and_pack_content_groups(&ctx).unwrap();

    let group_file = ctx.paths.product_dir().join("data/groups/core.group");
    assert!(group_file.exists(), "group file should exist");

    let group_data = std::fs::read(&group_file).unwrap();
    let group = acacia_asset::AssetGroup::from_bytes(&group_data).unwrap();
    assert_eq!(group.compression(), PackCompression::Lz4);
    assert_eq!(group.records().len(), 2);
    assert!(group.record(id_a).is_some());
    assert!(group.record(id_b).is_some());
}

#[test]
fn generate_catalog_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();

    let id_a = AssetId::new();
    let id_b = AssetId::new();

    std::fs::write(
        project_dir.join("acacia.toml"),
        format!(
            r#"
[project]
name = "test"
[engine]
version = "0.1.0"

[engine.packages]
enabled = ["acacia-rendering", "acacia-audio"]

[assets.labels]
ui = ["{id_a}", "{id_b}"]

[assets.content_groups.core]
labels = ["ui"]
always_loaded = true
compression = ""
"#,
        ),
    )
    .unwrap();

    std::fs::create_dir_all(project_dir.join("assets")).unwrap();

    write_import_output(
        project_dir,
        &test_target(),
        id_a,
        "button.texture",
        b"data-a-contents",
    );
    write_import_output(
        project_dir,
        &test_target(),
        id_b,
        "click.audio",
        b"data-b-contents",
    );

    let registry_toml = write_registry_toml(&[(id_a, "textures/button.png"), (id_b, "audio/click.wav")]);
    write_project_registry(project_dir, &registry_toml);

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    build_and_pack_content_groups(&ctx).unwrap();
    step_generate_catalog(&ctx).unwrap();

    let catalog_path = ctx.paths.product_dir().join("data/catalog.bin");
    assert!(catalog_path.exists(), "catalog.bin should exist");

    let catalog_bytes = std::fs::read(&catalog_path).unwrap();
    let catalog = BinaryCatalog::from_bytes(&catalog_bytes).expect("should parse catalog");

    let entry_a = catalog.resolve_id(id_a).expect("should find asset A");
    assert_eq!(entry_a.type_name, "acacia.image.texture");
    assert_eq!(entry_a.keys, vec!["project://assets/textures/button.png"]);
    assert!(entry_a.labels.iter().any(|i| i == "ui"));

    let entry_b = catalog.resolve_id(id_b).expect("should find asset B");
    assert_eq!(entry_b.type_name, "acacia.audio.audioclip");
    assert_eq!(entry_b.keys, vec!["project://assets/audio/click.wav"]);

    let toml_path = ctx.paths.product_dir().join("data/catalog.toml");
    assert!(
        !toml_path.exists(),
        "catalog.toml must not be emitted into Dev player data"
    );
}
