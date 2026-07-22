/// `[texture].sibling_normal` in a `.spriteimport` sidecar must resolve to
/// the companion image's AssetId and land on every emitted `StoredSprite`'s
/// `normal_map` field — proving the sidecar->import->cache wiring for
/// `acacia-light2d` normal-mapped sprites.
#[test]
fn sibling_normal_sidecar_populates_stored_sprite_normal_map() {
    let project = temp_dir("normal-project");
    let cache = temp_dir("normal-cache");
    let asset_dir = project.join("assets");
    fs::create_dir_all(asset_dir.join("textures")).expect("textures dir");

    let sprite_png = asset_dir.join("textures/hero.png");
    write_solid_png(&sprite_png, 16, 16, [255, 255, 255, 255]);
    let normal_png = asset_dir.join("textures/hero_n.png");
    write_solid_png(&normal_png, 16, 16, [128, 128, 255, 255]);
    fs::write(
        asset_dir.join("textures/hero.png.spriteimport"),
        r#"
[texture]
sibling_normal = "project://assets/textures/hero_n.png"

[sprite]
mode = "single"
"#,
    )
    .expect("sidecar");

    let registry = ImporterRegistry::with_defaults();
    let mut pipeline = registry.into_pipeline(&asset_dir, &cache);
    pipeline.import_all().expect("pipeline import");

    let normal_id = pipeline
        .registry()
        .lookup_by_path("assets/textures/hero_n.png")
        .expect("normal map entry")
        .id;
    let sprite_id = pipeline
        .registry()
        .lookup_by_path("assets/textures/hero.png#sprite/single")
        .expect("sprite entry")
        .id;

    let manifest_entry = pipeline.manifest().get(sprite_id).expect("sprite manifest");
    assert!(
        manifest_entry.dependencies.contains(&normal_id),
        "sprite manifest should depend on the normal map"
    );

    let sprite_cache: PathBuf = fs::read_dir(cache.join("desktop"))
        .expect("cache dir")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .find(|p| {
            p.file_name()
                .and_then(|s| s.to_str())
                .is_some_and(|s| s.starts_with(&sprite_id.to_string()) && s.ends_with(".sprite"))
        })
        .expect("sprite cache file");
    let sprite_bytes = fs::read(&sprite_cache).expect("read sprite cache");
    let stored: StoredSprite = acacia_binary::from_value(
        acacia_binary::binary_value::decode(&sprite_bytes).expect("decode sprite AVAL"),
    )
    .expect("parse sprite value");
    assert_eq!(
        stored.normal_map,
        Some(normal_id),
        "StoredSprite.normal_map must hold the normal map's AssetId"
    );

    fs::remove_dir_all(&project).ok();
    fs::remove_dir_all(&cache).ok();
}

/// A `.spriteatlas` source resolves its inputs via globs declared in the
/// descriptor. The pre-flight fingerprint check in the pipeline must
/// pre-resolve those same globs (via `Importer::input_files_for`) so a
/// no-op reimport finds zero stale assets. Without that override the
/// importer would re-run on every invocation because pre-flight inputs
/// would be empty while the manifest entry includes every resolved PNG.
#[test]
fn spriteatlas_no_op_reimport_is_silent_when_nothing_changed() {
    let asset_dir = temp_dir("atlas-noop");
    let cache_dir = temp_dir("atlas-noop-cache");
    let buttons_dir = asset_dir.join("ui/buttons");
    fs::create_dir_all(&buttons_dir).expect("buttons dir");
    write_solid_png(&buttons_dir.join("a.png"), 8, 8, [255, 0, 0, 255]);
    write_solid_png(&buttons_dir.join("b.png"), 8, 8, [0, 255, 0, 255]);
    fs::write(
        asset_dir.join("ui.spriteatlas"),
        r#"
[atlas]
name = "ui"
max_size = 128
padding = 1
trim = false

[[atlas.sources]]
path = "ui/buttons/*.png"
"#,
    )
    .expect("descriptor");

    let registry = ImporterRegistry::with_defaults();
    let mut pipeline = registry.into_pipeline(&asset_dir, &cache_dir);
    pipeline.import_all().expect("first run");
    let stale = pipeline.stale_assets().expect("stale check");
    assert!(
        stale.is_empty(),
        ".spriteatlas should not be stale after a no-op reimport: {stale:?}"
    );

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

/// Re-running the pipeline against the same project with an unchanged PNG +
/// sidecar must not redo work (composite fingerprint stable).
#[test]
fn no_op_reimport_is_silent_when_nothing_changed() {
    let asset_dir = temp_dir("noop");
    let cache_dir = temp_dir("noop-cache");
    let source = asset_dir.join("plain.png");
    write_solid_png(&source, 4, 4, [255, 255, 255, 255]);
    fs::write(
        asset_dir.join("plain.png.spriteimport"),
        r#"
[sprite]
mode = "single"
"#,
    )
    .expect("sidecar");

    let registry = ImporterRegistry::with_defaults();
    let mut pipeline = registry.into_pipeline(&asset_dir, &cache_dir);
    pipeline.import_all().expect("first run");
    let stale = pipeline.stale_assets().expect("stale check");
    assert!(stale.is_empty(), "no assets should be stale: {stale:?}");

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

/// Touching the `.spriteimport` sidecar must trigger reimport via the
/// composite-fingerprint mechanism the pipeline established in Step 1.
#[test]
fn editing_sidecar_triggers_reimport() {
    let asset_dir = temp_dir("sidecar-edit");
    let cache_dir = temp_dir("sidecar-edit-cache");
    let source = asset_dir.join("plain.png");
    write_solid_png(&source, 4, 4, [255, 255, 255, 255]);
    let sidecar = asset_dir.join("plain.png.spriteimport");
    fs::write(&sidecar, "[sprite]\nmode = \"single\"\n").expect("sidecar v1");

    let registry = ImporterRegistry::with_defaults();
    let mut pipeline = registry.into_pipeline(&asset_dir, &cache_dir);
    pipeline.import_all().expect("first run");
    let fp_before = pipeline
        .manifest()
        .get(
            pipeline
                .registry()
                .lookup_by_path("assets/plain.png")
                .expect("plain entry")
                .id,
        )
        .expect("manifest entry")
        .input_fingerprint
        .clone();

    fs::write(
        &sidecar,
        "[sprite]\nmode = \"grid\"\n\n[sprite.grid]\ncell_size = [2, 2]\n",
    )
    .expect("updated sidecar");
    pipeline.import_all().expect("second run");
    let fp_after = pipeline
        .manifest()
        .get(
            pipeline
                .registry()
                .lookup_by_path("assets/plain.png")
                .expect("plain entry")
                .id,
        )
        .expect("manifest entry")
        .input_fingerprint
        .clone();
    assert_ne!(
        fp_before, fp_after,
        "sidecar edit should change fingerprint"
    );

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

/// Sanity check that `.acaciadata` is wired through the typed data importer.
#[test]
fn registry_routes_acaciadata_to_typed_data_importer() {
    let registry = ImporterRegistry::with_defaults();
    let importer = registry.resolve(Path::new("walk.acaciadata")).unwrap();
    assert_eq!(importer.id(), "acaciadata");
}

/// Sanity check that `.spriteatlas` is wired through the default registry.
#[test]
fn registry_routes_spriteatlas_to_atlas_importer() {
    let registry = ImporterRegistry::with_defaults();
    let importer = registry.resolve(Path::new("buttons.spriteatlas")).unwrap();
    assert!(importer.extensions().contains(&"spriteatlas"));
}

/// Build an `ImportPipeline` from the registry helper and confirm it still
/// works for both new and existing assets.
#[test]
fn import_pipeline_from_registry_runs_full_set() {
    let asset_dir = temp_dir("pipe");
    let cache_dir = temp_dir("pipe-cache");
    write_solid_png(&asset_dir.join("plain.png"), 4, 4, [255, 0, 0, 255]);
    let registry = ImporterRegistry::with_defaults();
    let mut pipeline: ImportPipeline = registry.into_pipeline(&asset_dir, &cache_dir);
    pipeline.import_all().expect("pipeline runs");

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}
