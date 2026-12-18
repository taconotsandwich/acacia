fn test_target() -> acacia_asset::ImportTarget {
    acacia_asset::ImportTarget::standard("linux", ImportRole::Client).unwrap()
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

    let registry_toml =
        write_registry_toml(&[(id_a, "textures/ui_button.png"), (id_b, "audio/click.wav")]);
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
    assert_eq!(
        group.compression(),
        PackCompression::Lz4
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
enabled = ["acacia-rendering"]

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

    write_import_output(
        project_dir,
        &test_target(),
        id_assigned,
        "assigned.model",
        b"assigned",
    );
    write_import_output(
        project_dir,
        &test_target(),
        id_unassigned,
        "unassigned.texture",
        b"unassigned",
    );

    let registry_toml = write_registry_toml(&[
        (id_assigned, "meshes/hero.glb"),
        (id_unassigned, "textures/grass.png"),
    ]);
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

    assert!(
        ctx.paths.product_dir().join("data/groups/core.group").exists(),
        "core group should exist"
    );
    assert!(
        ctx.paths.product_dir().join("data/groups/default.group").exists(),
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

    let registry_toml =
        write_registry_toml(&[(id_a, "textures/button.png"), (id_b, "audio/click.wav")]);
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

    write_import_output(project_dir, &test_target(), id, "hero.model", b"data");

    let registry_toml = write_registry_toml(&[(id, "models/hero.glb")]);
    write_project_registry(project_dir, &registry_toml);

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Release,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    build_and_pack_content_groups(&ctx).unwrap();
    step_generate_catalog(&ctx).unwrap();

    assert!(ctx.paths.product_dir().join("data/catalog.bin").exists());
    assert!(
        !ctx.paths.product_dir().join("data/catalog.toml").exists(),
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

    write_import_output(project_dir, &test_target(), id, "hero.model", b"data");

    let registry_toml = write_registry_toml(&[(id, "models/hero.glb")]);
    write_project_registry(project_dir, &registry_toml);

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Release,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    build_and_pack_content_groups(&ctx).unwrap();
    step_generate_catalog(&ctx).unwrap();

    let catalog_path = ctx.paths.product_dir().join("data/catalog.bin");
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
        ctx.paths.product_dir().join("data").join(&group.file).exists(),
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

    let staging_path = ctx.paths.product_dir().join("data/.catalog_staging/staging.toml");
    assert!(
        !staging_path.exists(),
        "staging should be cleaned up after catalog generation"
    );
    assert!(content_compression_cargo_features(&ctx).unwrap().is_empty());
}

#[test]
fn import_output_index_reports_a_missing_recorded_output() {
    let dir = tempfile::tempdir().unwrap();
    let target = test_target();
    let missing = dir.path().join("missing.texture");
    let id = AssetId::new();
    record_import_output(
        dir.path(),
        &target,
        id,
        None,
        "acacia.loader.bytes",
        &missing,
    );

    let error = ImportOutputIndex::load(dir.path(), &target)
        .err()
        .expect("a missing recorded output must fail");
    assert!(
        matches!(
            error,
            BuildError::ContentGroups(ref inner)
                if matches!(
                    inner.as_ref(),
                    crate::error::ContentGroupBuildError::InvalidImportOutputs { target: err_target, .. }
                        if *err_target == target.cache_key()
                )
        ),
        "unexpected error: {error:?}"
    );
}

#[test]
fn import_output_index_rejects_a_tampered_recorded_output() {
    let dir = tempfile::tempdir().unwrap();
    let id = AssetId::new();
    let output = write_import_output(
        dir.path(),
        &test_target(),
        id,
        "artifact.texture",
        b"original",
    );
    std::fs::write(&output, b"tampered").unwrap();

    let error = ImportOutputIndex::load(dir.path(), &test_target())
        .err()
        .expect("a hash-mismatched output must fail");
    assert!(
        matches!(
            error,
            BuildError::ContentGroups(ref inner)
                if matches!(
                    inner.as_ref(),
                    crate::error::ContentGroupBuildError::InvalidImportOutputs { target: err_target, .. }
                        if *err_target == test_target().cache_key()
                )
        ),
        "unexpected error: {error:?}"
    );
}

#[test]
fn import_output_index_requires_the_generated_manifest() {
    let dir = tempfile::tempdir().unwrap();
    let error = ImportOutputIndex::load(dir.path(), &test_target())
        .err()
        .expect("a missing manifest must fail");
    assert!(
        matches!(
            error,
            BuildError::ContentGroups(ref inner)
                if matches!(
                    inner.as_ref(),
                    crate::error::ContentGroupBuildError::MissingImportTarget { target }
                        if *target == test_target().cache_key()
                )
        ),
        "unexpected error: {error:?}"
    );
}

#[test]
fn parse_compression_variants() {
    // Explicit settings ignore the supplied default entirely.
    let d = PackCompression::Lz4;
    assert_eq!(
        parse_compression("core", "lz4", d).unwrap(),
        PackCompression::Lz4
    );
    assert_eq!(
        parse_compression("core", "LZ4", d).unwrap(),
        PackCompression::Lz4
    );
    assert_eq!(
        parse_compression("core", "zstd", d).unwrap(),
        PackCompression::Zstd
    );
    assert_eq!(
        parse_compression("core", "Zstd", d).unwrap(),
        PackCompression::Zstd
    );
    assert_eq!(
        parse_compression("core", "none", d).unwrap(),
        PackCompression::None
    );
    // An empty setting resolves to whatever default the caller supplies.
    assert_eq!(
        parse_compression("core", "", PackCompression::Lz4).unwrap(),
        PackCompression::Lz4
    );
    assert_eq!(
        parse_compression("core", "", PackCompression::Zstd).unwrap(),
        PackCompression::Zstd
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

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    let err = build_and_pack_content_groups(&ctx).unwrap_err();
    assert!(
        matches!(
            err,
            BuildError::ContentGroups(ref inner)
                if matches!(
                    inner.as_ref(),
                    crate::error::ContentGroupBuildError::InvalidCompression { group, compression }
                        if group == "core" && compression == "brotli"
                )
        ),
        "unexpected error: {err:?}"
    );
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
    write_import_output(project_dir, &test_target(), id, "labeled.asset", b"data");

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    let err = build_and_pack_content_groups(&ctx).unwrap_err();
    assert!(
        matches!(
            err,
            BuildError::ContentGroups(ref inner)
                if matches!(
                    inner.as_ref(),
                    crate::error::ContentGroupBuildError::MissingRegistryEntry { group, asset_id }
                        if group == "core" && *asset_id == id
                )
        ),
        "unexpected error: {err:?}"
    );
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
        BuildContext::new(&project_dir, BuildProfile::Dev, TargetPlatform::Linux, RuntimeRole::Client, None).unwrap();
    ctx.package_dirs
        .push(("pixel-fx".to_string(), package_dir.clone()));

    let err = step_merge_package_assets(&ctx).unwrap_err();
    assert!(
        matches!(
            err,
            BuildError::Assets(ref inner)
                if matches!(
                    inner.as_ref(),
                    crate::error::AssetBuildError::PackageExportsWithoutRegistry { package }
                        if package == "pixel-fx"
                )
        ),
        "unexpected error: {err:?}"
    );
}

#[cfg(feature = "acacia-ui")]

include!("content_group_graph_view_tests.rs");
include!("content_group_dependency_tests.rs");
#[cfg(feature = "acacia-ui")]
include!("content_group_editor_folder_tests.rs");
