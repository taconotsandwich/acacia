fn write_registry_toml(entries: &[(AssetId, &str)]) -> String {
    let mut s = String::from("schema = 1\n\n");
    for (id, path) in entries {
        let registry_path = if path.starts_with("assets/") {
            (*path).to_string()
        } else {
            format!("assets/{path}")
        };
        let type_name = acacia_asset::asset_type_for_path(path);
        s.push_str(&format!(
            "[[assets]]\nid = \"{id}\"\npath = \"{registry_path}\"\nkey = \"project://{registry_path}\"\ntype_name = \"{type_name}\"\n\n",
        ));
    }
    s
}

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
enabled = []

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

    let cache_dir = project_dir.join(".acacia-cache");
    std::fs::create_dir_all(&cache_dir).unwrap();
    std::fs::write(cache_dir.join(format!("{id_a}.bin")), b"asset-a-data").unwrap();
    std::fs::write(cache_dir.join(format!("{id_b}.bin")), b"asset-b-data").unwrap();

    let registry_toml =
        write_registry_toml(&[(id_a, "textures/ui_button.png"), (id_b, "audio/click.wav")]);
    std::fs::write(project_dir.join("assets.registry"), registry_toml).unwrap();

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    step_pack_content_groups(&ctx).unwrap();

    let group_file = ctx.build_dir.join("data/groups/core.group");
    assert!(group_file.exists(), "group file should exist");

    let group_data = std::fs::read(&group_file).unwrap();
    let group = acacia_asset::AssetGroupV1::from_bytes(&group_data).unwrap();
    assert_eq!(
        group.compression(),
        acacia_asset::AssetGroupCompressionV1::Lz4
    );
    assert_eq!(group.records().len(), 2);
    assert!(group.record(id_a).is_some());
    assert!(group.record(id_b).is_some());
}

#[test]
fn pack_content_groups_default_group_for_unassigned() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();

    let id_assigned = AssetId::new();
    let id_unassigned = AssetId::new();

    std::fs::write(
        project_dir.join("acacia.toml"),
        format!(
            r#"
[project]
name = "test"
[engine]
version = "0.1.0"

[engine.packages]
enabled = []

[assets.labels]
core_label = ["{id_assigned}"]

[assets.content_groups.core]
labels = ["core_label"]
always_loaded = true
compression = ""
"#,
        ),
    )
    .unwrap();

    std::fs::create_dir_all(project_dir.join("assets")).unwrap();

    let cache_dir = project_dir.join(".acacia-cache");
    std::fs::create_dir_all(&cache_dir).unwrap();
    std::fs::write(cache_dir.join(format!("{id_assigned}.bin")), b"assigned").unwrap();
    std::fs::write(
        cache_dir.join(format!("{id_unassigned}.bin")),
        b"unassigned",
    )
    .unwrap();

    let registry_toml = write_registry_toml(&[
        (id_assigned, "meshes/hero.glb"),
        (id_unassigned, "textures/grass.png"),
    ]);
    std::fs::write(project_dir.join("assets.registry"), registry_toml).unwrap();

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    step_pack_content_groups(&ctx).unwrap();

    assert!(
        ctx.build_dir.join("data/groups/core.group").exists(),
        "core group should exist"
    );
    assert!(
        ctx.build_dir.join("data/groups/default.group").exists(),
        "default group should exist for unassigned assets"
    );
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
enabled = []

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

    let cache_dir = project_dir.join(".acacia-cache");
    std::fs::create_dir_all(&cache_dir).unwrap();
    std::fs::write(cache_dir.join(format!("{id_a}.bin")), b"data-a-contents").unwrap();
    std::fs::write(cache_dir.join(format!("{id_b}.bin")), b"data-b-contents").unwrap();

    let registry_toml =
        write_registry_toml(&[(id_a, "textures/button.png"), (id_b, "audio/click.wav")]);
    std::fs::write(project_dir.join("assets.registry"), registry_toml).unwrap();

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    step_pack_content_groups(&ctx).unwrap();
    step_generate_catalog(&ctx).unwrap();

    let catalog_path = ctx.build_dir.join("data/catalog.bin");
    assert!(catalog_path.exists(), "catalog.bin should exist");

    let catalog_bytes = std::fs::read(&catalog_path).unwrap();
    let catalog = BinaryCatalog::from_bytes(&catalog_bytes).expect("should parse catalog");

    let entry_a = catalog.resolve_id(id_a).expect("should find asset A");
    assert_eq!(entry_a.type_name, "Texture");
    assert_eq!(entry_a.keys, vec!["project://assets/textures/button.png"]);
    assert!(entry_a.labels.contains(&"ui".to_string()));

    let entry_b = catalog.resolve_id(id_b).expect("should find asset B");
    assert_eq!(entry_b.type_name, "AudioClip");
    assert_eq!(entry_b.keys, vec!["project://assets/audio/click.wav"]);

    let toml_path = ctx.build_dir.join("data/catalog.toml");
    assert!(
        toml_path.exists(),
        "catalog.toml should exist for Dev builds"
    );
}

#[test]
fn generate_catalog_no_toml_in_release() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();

    let id = AssetId::new();

    std::fs::write(
        project_dir.join("acacia.toml"),
        format!(
            r#"
[project]
name = "test"
[engine]
version = "0.1.0"

[engine.packages]
enabled = []

[assets.labels]
all = ["{id}"]

[assets.content_groups.main]
labels = ["all"]
compression = ""
"#,
        ),
    )
    .unwrap();

    std::fs::create_dir_all(project_dir.join("assets")).unwrap();

    let cache_dir = project_dir.join(".acacia-cache");
    std::fs::create_dir_all(&cache_dir).unwrap();
    std::fs::write(cache_dir.join(format!("{id}.bin")), b"data").unwrap();

    let registry_toml = write_registry_toml(&[(id, "models/hero.glb")]);
    std::fs::write(project_dir.join("assets.registry"), registry_toml).unwrap();

    let ctx = BuildContext::new(project_dir, BuildProfile::Release, TargetPlatform::Linux).unwrap();
    step_pack_content_groups(&ctx).unwrap();
    step_generate_catalog(&ctx).unwrap();

    assert!(ctx.build_dir.join("data/catalog.bin").exists());
    assert!(
        !ctx.build_dir.join("data/catalog.toml").exists(),
        "catalog.toml should NOT exist for Release builds"
    );
}

/// Release builds must emit a `catalog.bin` whose group descriptors list
/// the on-disk `.group` files, because the web loader fetches the group
/// blobs by reading those filenames out of `catalog.bin`. If this
/// regresses (e.g. groups disappear from `catalog.bin` in release, or the
/// release catalog stops being emitted at all), the browser loader boots
/// with no playable content.
#[test]
fn generate_catalog_release_bin_lists_group_files() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();

    let id = AssetId::new();

    std::fs::write(
        project_dir.join("acacia.toml"),
        format!(
            r#"
[project]
name = "test"
[engine]
version = "0.1.0"

[engine.packages]
enabled = []

[assets.labels]
all = ["{id}"]

[assets.content_groups.main]
labels = ["all"]
compression = ""
"#,
        ),
    )
    .unwrap();

    std::fs::create_dir_all(project_dir.join("assets")).unwrap();

    let cache_dir = project_dir.join(".acacia-cache");
    std::fs::create_dir_all(&cache_dir).unwrap();
    std::fs::write(cache_dir.join(format!("{id}.bin")), b"data").unwrap();

    let registry_toml = write_registry_toml(&[(id, "models/hero.glb")]);
    std::fs::write(project_dir.join("assets.registry"), registry_toml).unwrap();

    let ctx = BuildContext::new(project_dir, BuildProfile::Release, TargetPlatform::Linux).unwrap();
    step_pack_content_groups(&ctx).unwrap();
    step_generate_catalog(&ctx).unwrap();

    let catalog_path = ctx.build_dir.join("data/catalog.bin");
    let catalog_bytes = std::fs::read(&catalog_path).expect("catalog.bin should exist");
    let catalog = BinaryCatalog::from_bytes(&catalog_bytes).expect("catalog.bin should decode");

    let entry = catalog.resolve_id(id).expect("asset should be cataloged");
    let group = catalog
        .group_descriptor(entry.content_group)
        .expect("group descriptor should be present");
    assert!(
        group.file.ends_with(".group"),
        "group file should be a .group blob, got {:?}",
        group.file
    );
    assert!(
        ctx.build_dir.join("data").join(&group.file).exists(),
        "group blob {} should exist on disk for the loader to fetch",
        group.file
    );
}

#[test]
fn pack_content_groups_empty_project() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();

    std::fs::write(
        project_dir.join("acacia.toml"),
        r#"
[project]
name = "test"
[engine]
version = "0.1.0"

[engine.packages]
enabled = []
"#,
    )
    .unwrap();

    std::fs::create_dir_all(project_dir.join("assets")).unwrap();

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    step_pack_content_groups(&ctx).unwrap();
    step_generate_catalog(&ctx).unwrap();

    let staging_path = ctx.build_dir.join("data/.catalog_staging/staging.toml");
    assert!(
        !staging_path.exists(),
        "staging should be cleaned up after catalog generation"
    );
}

#[test]
fn cache_index_rejects_multiple_outputs_for_one_asset() {
    let dir = tempfile::tempdir().unwrap();
    let cache_dir = dir.path();
    let profile_dir = cache_dir.join("desktop");
    std::fs::create_dir_all(&profile_dir).unwrap();
    let id = AssetId::new();
    std::fs::write(profile_dir.join(format!("{id}.bin")), b"first").unwrap();
    std::fs::write(profile_dir.join(format!("{id}.tex")), b"second").unwrap();

    let error = CacheFileIndex::build(cache_dir, "desktop")
        .err()
        .expect("duplicate cache outputs must fail");
    assert!(error.to_string().contains("multiple cache outputs"));
}

#[test]
fn parse_compression_variants() {
    // Explicit settings ignore the supplied default entirely.
    let d = Compression::Lz4;
    assert_eq!(
        parse_compression("core", "lz4", d).unwrap(),
        Compression::Lz4
    );
    assert_eq!(
        parse_compression("core", "LZ4", d).unwrap(),
        Compression::Lz4
    );
    assert_eq!(
        parse_compression("core", "zstd", d).unwrap(),
        Compression::Zstd
    );
    assert_eq!(
        parse_compression("core", "Zstd", d).unwrap(),
        Compression::Zstd
    );
    assert_eq!(
        parse_compression("core", "none", d).unwrap(),
        Compression::None
    );
    // An empty setting resolves to whatever default the caller supplies.
    assert_eq!(
        parse_compression("core", "", Compression::Lz4).unwrap(),
        Compression::Lz4
    );
    assert_eq!(
        parse_compression("core", "", Compression::Zstd).unwrap(),
        Compression::Zstd
    );
    assert!(parse_compression("core", "invalid", d).is_err());
}

#[test]
fn pack_content_groups_rejects_invalid_compression() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();

    std::fs::write(
        project_dir.join("acacia.toml"),
        r#"
[project]
name = "test"
[engine]
version = "0.1.0"

[engine.packages]
enabled = []

[assets.content_groups.core]
labels = []
compression = "brotli"
"#,
    )
    .unwrap();

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    let err = step_pack_content_groups(&ctx).unwrap_err().to_string();
    assert!(err.contains("invalid compression"), "error: {err}");
}

#[test]
fn pack_content_groups_rejects_labeled_asset_missing_registry_entry() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    let id = AssetId::new();

    std::fs::write(
        project_dir.join("acacia.toml"),
        format!(
            r#"
[project]
name = "test"
[engine]
version = "0.1.0"

[engine.packages]
enabled = []

[assets.labels]
core = ["{id}"]

[assets.content_groups.core]
labels = ["core"]
compression = "lz4"
"#
        ),
    )
    .unwrap();
    let cache_dir = project_dir.join(".acacia-cache");
    std::fs::create_dir_all(&cache_dir).unwrap();
    std::fs::write(cache_dir.join(format!("{id}.bin")), b"data").unwrap();

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    let err = step_pack_content_groups(&ctx).unwrap_err().to_string();
    assert!(err.contains("assets.registry"), "error: {err}");
}

#[test]
fn merge_package_assets_rejects_exported_assets_without_registry() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path().join("project");
    let package_dir = dir.path().join("pixel-fx");
    std::fs::create_dir_all(&project_dir).unwrap();
    std::fs::create_dir_all(&package_dir).unwrap();

    std::fs::write(
        project_dir.join("acacia.toml"),
        r#"
[project]
name = "test"
[engine]
version = "0.1.0"

[engine.packages]
enabled = []
"#,
    )
    .unwrap();
    std::fs::write(
        package_dir.join("package.toml"),
        r#"
[package]
name = "pixel-fx"
version = "0.1.0"

[exports]
assets = ["assets/**"]
"#,
    )
    .unwrap();

    let mut ctx =
        BuildContext::new(&project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    ctx.package_dirs
        .push(("pixel-fx".to_string(), package_dir.clone()));

    let err = step_merge_package_assets(&ctx).unwrap_err().to_string();
    assert!(err.contains("assets.registry"), "error: {err}");
}

#[test]
fn pack_content_groups_excludes_graph_view_html_and_linked_css() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();

    let assigned_runtime = AssetId::new();
    let assigned_view = AssetId::new();
    let assigned_css = AssetId::new();
    let default_runtime = AssetId::new();
    let default_view = AssetId::new();
    let default_css = AssetId::new();

    std::fs::write(
        project_dir.join("acacia.toml"),
        format!(
            r#"
[project]
name = "graph-view-pack-boundary"
[engine]
version = "0.1.0"

[engine.packages]
enabled = []

[assets.labels]
core = ["{assigned_runtime}", "{assigned_view}", "{assigned_css}"]

[assets.content_groups.core]
labels = ["core"]
compression = "none"
"#,
        ),
    )
    .unwrap();

    let graph_ui = project_dir.join("assets/ui/graph");
    std::fs::create_dir_all(&graph_ui).unwrap();
    let assigned_markup =
        r#"<html><head><link rel="stylesheet" href="assigned.css"></head><body></body></html>"#;
    let default_markup =
        r#"<html><head><link rel="stylesheet" href="default.css"></head><body></body></html>"#;
    std::fs::write(graph_ui.join("assigned.html"), assigned_markup).unwrap();
    std::fs::write(graph_ui.join("assigned.css"), ".node { color: red; }").unwrap();
    std::fs::write(graph_ui.join("default.html"), default_markup).unwrap();
    std::fs::write(graph_ui.join("default.css"), ".node { color: blue; }").unwrap();

    let cache_dir = project_dir.join(".acacia-cache");
    std::fs::create_dir_all(&cache_dir).unwrap();
    for (id, bytes) in [
        (assigned_runtime, b"assigned-runtime".as_slice()),
        (assigned_view, assigned_markup.as_bytes()),
        (assigned_css, b"assigned-editor-css".as_slice()),
        (default_runtime, b"default-runtime".as_slice()),
        (default_view, default_markup.as_bytes()),
        (default_css, b"default-editor-css".as_slice()),
    ] {
        std::fs::write(cache_dir.join(format!("{id}.bin")), bytes).unwrap();
    }
    std::fs::remove_file(graph_ui.join("default.html")).unwrap();

    std::fs::write(
        project_dir.join("assets.registry"),
        format!(
            r#"
schema = 1

[[assets]]
id = "{assigned_runtime}"
path = "assets/textures/assigned.png"
key = "project://assets/textures/assigned.png"
type_name = "Texture"

[[assets]]
id = "{assigned_view}"
path = "assets/ui/graph/assigned.html"
key = "project://assets/ui/graph/assigned.html"
type_name = "UIDocument"
labels = ["graph-view:acacia.test.node.assigned"]

[[assets]]
id = "{assigned_css}"
path = "assets/ui/graph/assigned.css"
key = "project://assets/ui/graph/assigned.css"
type_name = "TextAsset"

[[assets]]
id = "{default_runtime}"
path = "assets/textures/default.png"
key = "project://assets/textures/default.png"
type_name = "Texture"

[[assets]]
id = "{default_view}"
path = "assets/ui/graph/default.html"
key = "project://assets/ui/graph/default.html"
type_name = "UIDocument"
labels = ["graph-view:acacia.test.node.default"]

[[assets]]
id = "{default_css}"
path = "assets/ui/graph/default.css"
key = "project://assets/ui/graph/default.css"
type_name = "TextAsset"
"#,
        ),
    )
    .unwrap();

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    step_pack_content_groups(&ctx).unwrap();
    step_generate_catalog(&ctx).unwrap();

    for group in ["core.group", "default.group"] {
        let bytes = std::fs::read(ctx.build_dir.join("data/groups").join(group)).unwrap();
        assert_eq!(u32::from_le_bytes(bytes[8..12].try_into().unwrap()), 1);
    }

    let catalog =
        BinaryCatalog::from_bytes(&std::fs::read(ctx.build_dir.join("data/catalog.bin")).unwrap())
            .unwrap();
    assert!(catalog.resolve_id(assigned_runtime).is_some());
    assert!(catalog.resolve_id(default_runtime).is_some());
    for editor_only in [assigned_view, assigned_css, default_view, default_css] {
        assert!(
            catalog.resolve_id(editor_only).is_none(),
            "editor-only Graph view asset {editor_only} entered the player catalog"
        );
    }
}
