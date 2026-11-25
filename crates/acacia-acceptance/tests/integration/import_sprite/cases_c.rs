#[test]
fn sibling_normal_settings_populate_stored_sprite_normal_map() {
    let project = temp_dir("normal-project");
    let cache = temp_dir("normal-cache");
    let asset_dir = project.join("assets");
    fs::create_dir_all(asset_dir.join("textures")).expect("textures dir");

    let sprite_png = asset_dir.join("textures/hero.png");
    write_solid_png(&sprite_png, 16, 16, [255, 255, 255, 255]);
    let normal_png = asset_dir.join("textures/hero_n.png");
    write_solid_png(&normal_png, 16, 16, [128, 128, 255, 255]);
    let sprite_id = AssetId::new();
    let normal_id = AssetId::new();
    let sprite_key = AssetKey::project("assets/textures/hero.png").unwrap();
    let normal_key = AssetKey::project("assets/textures/hero_n.png").unwrap();
    let registry = image_registry(ImportTarget::default());
    let settings = sprite_and_texture_settings(
        &registry,
        "single",
        |_| {},
        |texture| {
            texture.insert(
                "sibling_normal".to_string(),
                Value::String("project://assets/textures/hero_n.png".to_string()),
            );
        },
    );
    let analyze_request = ImportAnalyzeRequest::new(
        sprite_id,
        sprite_key.clone(),
        sprite_png.to_string_lossy(),
        asset_dir.to_string_lossy(),
        settings,
        ImportTarget::default(),
        BTreeMap::from([(sprite_key, sprite_id), (normal_key, normal_id)]),
    )
    .unwrap();
    let ctx = materialized_execute_request(&registry, "image", &analyze_request, &cache);
    let result = registry
        .execute("image", &ctx, &mut ())
        .expect("sprite import");
    let sprite_output = result
        .outputs
        .iter()
        .find(|output| output.type_name == "acacia.render2d.sprite")
        .expect("sprite output");
    assert!(
        sprite_output.dependencies.contains(&normal_id),
        "sprite output should depend on the normal map"
    );

    let sprite_bytes = fs::read(&sprite_output.output_path).expect("read sprite cache");
    let stored: StoredSpriteOutput = acacia_binary::from_value(
        acacia_binary::binary_value::decode(&sprite_bytes).expect("decode sprite AVAL"),
    )
    .expect("parse sprite value");
    assert_eq!(stored.normal_map, Some(normal_id));

    fs::remove_dir_all(&project).ok();
    fs::remove_dir_all(&cache).ok();
}

/// A `.spriteatlas` source resolves its inputs via globs declared in the
/// descriptor. The complete action check in the pipeline must
/// pre-resolve those same globs (via `Importer::analyze`) so a
/// no-op reimport finds zero stale assets. Without that override the
/// importer would re-run on every invocation because pre-flight inputs
/// would be empty while the manifest entry includes every resolved PNG.
#[test]
fn spriteatlas_no_op_reimport_is_silent_when_nothing_changed() {
    let asset_dir = temp_dir("atlas-noop");
    let project_root = asset_dir
        .parent()
        .expect("asset directory has project root")
        .to_path_buf();
    let buttons_dir = asset_dir.join("ui/buttons");
    fs::create_dir_all(&buttons_dir).expect("buttons dir");
    write_solid_png(&buttons_dir.join("a.png"), 8, 8, [255, 0, 0, 255]);
    write_solid_png(&buttons_dir.join("b.png"), 8, 8, [0, 255, 0, 255]);
    fs::write(
        asset_dir.join("ui.spriteatlas"),
        r#"
[atlas]
max_size = 128
padding = 1
trim = false

[[atlas.sources]]
path = "ui/buttons/*.png"
"#,
    )
    .expect("descriptor");

    let service = crate::import_support::import_service(
        &project_root,
        ImportTarget::default(),
        &["acacia-rendering", "acacia-rendering2d", "acacia-animation2d"],
    );
    service.import_all().expect("first run");
    let stale = service.stale_assets().expect("stale check");
    assert!(
        stale.is_empty(),
        ".spriteatlas should not be stale after a no-op reimport: {stale:?}"
    );

    fs::remove_dir_all(&project_root).ok();
}
#[test]
fn no_op_reimport_is_silent_when_nothing_changed() {
    let asset_dir = temp_dir("noop");
    let project_root = asset_dir
        .parent()
        .expect("asset directory has project root")
        .to_path_buf();
    let source = asset_dir.join("plain.png");
    write_solid_png(&source, 4, 4, [255, 255, 255, 255]);
    let registry = image_registry(ImportTarget::default());
    let settings = sprite_settings(&registry, "single", |_| {});
    let service = crate::import_support::import_service(
        &project_root,
        ImportTarget::default(),
        &["acacia-rendering", "acacia-rendering2d", "acacia-animation2d"],
    );
    service
        .configure_importer_settings(&source, settings)
        .expect("configure sprite settings");
    service.import_all().expect("first run");
    let stale = service.stale_assets().expect("stale check");
    assert!(stale.is_empty(), "no assets should be stale: {stale:?}");

    fs::remove_dir_all(&project_root).ok();
}

#[test]
fn editing_registry_settings_triggers_reimport() {
    let asset_dir = temp_dir("settings-edit");
    let project_root = asset_dir
        .parent()
        .expect("asset directory has project root")
        .to_path_buf();
    let source = asset_dir.join("plain.png");
    write_solid_png(&source, 4, 4, [255, 255, 255, 255]);

    let registry = image_registry(ImportTarget::default());
    let single_settings = sprite_settings(&registry, "single", |_| {});
    let grid_settings = sprite_settings(&registry, "grid", |sprite| {
        let Some(Value::Table(grid)) = sprite.get_mut("grid") else {
            panic!("grid settings table");
        };
        grid.insert(
            "cell_size".to_string(),
            Value::Array(vec![Value::Integer(2), Value::Integer(2)]),
        );
    });
    let service = crate::import_support::import_service(
        &project_root,
        ImportTarget::default(),
        &["acacia-rendering", "acacia-rendering2d", "acacia-animation2d"],
    );
    service
        .configure_importer_settings(&source, single_settings)
        .expect("configure single sprite settings");
    service.import_all().expect("first run");
    let source_key = AssetKey::project("assets/plain.png").unwrap();
    let initial = service.begin().expect("inspect first run");
    let action_before = initial
        .manifest()
        .get(&source_key)
        .expect("manifest entry")
        .action
        .sha256();
    drop(initial);

    service
        .configure_importer_settings(&source, grid_settings)
        .expect("configure grid sprite settings");
    service.import_all().expect("second run");
    let updated = service.begin().expect("inspect second run");
    let action_after = updated
        .manifest()
        .get(&source_key)
        .expect("manifest entry")
        .action
        .sha256();
    assert_ne!(action_before, action_after);

    fs::remove_dir_all(&project_root).ok();
}

#[test]
fn registry_routes_acaciadata_to_typed_data_importer() {
    let registry = crate::import_support::fixture_importer_registry(ImportTarget::default(), &[]);
    let importer = registry
        .catalog()
        .entry_for_source(Path::new("walk.acaciadata"))
        .expect("typed data importer for acaciadata");
    assert_eq!(importer.metadata().id, "acaciadata");
}

#[test]
fn registry_routes_spriteatlas_to_atlas_importer() {
    let registry = crate::import_support::fixture_importer_registry(
        ImportTarget::default(),
        &["acacia-rendering2d"],
    );
    let importer = registry
        .catalog()
        .entry_for_source(Path::new("buttons.spriteatlas"))
        .expect("atlas importer for spriteatlas");
    assert!(importer
        .metadata()
        .extensions
        .iter()
        .any(|extension| extension == "spriteatlas"));
}

#[test]
fn import_pipeline_from_registry_runs_full_set() {
    let asset_dir = temp_dir("pipe");
    let project_root = asset_dir
        .parent()
        .expect("asset directory has project root")
        .to_path_buf();
    write_solid_png(&asset_dir.join("plain.png"), 4, 4, [255, 0, 0, 255]);
    let service = crate::import_support::import_service(
        &project_root,
        ImportTarget::default(),
        &["acacia-rendering"],
    );
    service.import_all().expect("pipeline runs");

    fs::remove_dir_all(&project_root).ok();
}
