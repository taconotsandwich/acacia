/// The dependency graph the importers record in the import manifest must
/// reach the shipped catalog. A packed entry whose `dependencies` are empty
/// tells the player an asset stands alone, so its dependencies are never
/// resolved with it.
#[cfg(feature = "acacia-rendering")]
#[test]
fn generate_catalog_carries_declared_dependencies() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();

    let material_id = AssetId::new();
    let texture_id = AssetId::new();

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
ui = ["{material_id}", "{texture_id}"]

[assets.content_groups.core]
labels = ["ui"]
always_loaded = true
compression = ""
"#,
        ),
    )
    .unwrap();

    std::fs::create_dir_all(project_dir.join("assets")).unwrap();

    write_import_output_with_dependencies(
        project_dir,
        &test_target(),
        material_id,
        "hero.model",
        b"hero-model-data",
        &[texture_id],
    );
    write_import_output(
        project_dir,
        &test_target(),
        texture_id,
        "hero.texture",
        b"hero-texture-data",
    );

    let registry_toml = write_registry_toml(&[
        (material_id, "models/hero.glb"),
        (texture_id, "textures/hero.png"),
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
    step_generate_catalog(&ctx).unwrap();

    let catalog_bytes = std::fs::read(ctx.paths.product_dir().join("data/catalog.bin")).unwrap();
    let catalog = BinaryCatalog::from_bytes(&catalog_bytes).expect("catalog.bin should decode");

    let depending = catalog
        .resolve_id(material_id)
        .expect("depending asset should be cataloged");
    assert_eq!(
        depending.dependencies,
        vec![texture_id],
        "the packed catalog entry must carry the dependency the import manifest declares"
    );

    let dependency = catalog
        .resolve_id(texture_id)
        .expect("the dependency itself should be cataloged");
    assert!(
        dependency.dependencies.is_empty(),
        "an asset that declares nothing keeps an empty dependency list"
    );
}

/// A dependency that is in no content group would ship as a graph edge the
/// player can never follow, so packing fails with both ends of the edge named.
#[test]
fn pack_content_groups_rejects_a_dependency_that_is_not_packed() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();

    let material_id = AssetId::new();
    let missing_id = AssetId::new();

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
ui = ["{material_id}"]

[assets.content_groups.core]
labels = ["ui"]
compression = ""
"#,
        ),
    )
    .unwrap();

    std::fs::create_dir_all(project_dir.join("assets")).unwrap();

    // The dependency is declared but never imported and never registered, so
    // no content group can contain it.
    write_import_output_with_dependencies(
        project_dir,
        &test_target(),
        material_id,
        "hero.model",
        b"hero-model-data",
        &[missing_id],
    );

    let registry_toml = write_registry_toml(&[(material_id, "models/hero.glb")]);
    write_project_registry(project_dir, &registry_toml);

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
                    crate::error::ContentGroupBuildError::UnpackedDependency {
                        asset_id,
                        dependency,
                        ..
                    } if *asset_id == material_id && *dependency == missing_id
                )
        ),
        "expected UnpackedDependency for {material_id} -> {missing_id}, got: {err:?}"
    );
    assert!(
        !ctx.paths.product_dir()
            .join("data/.catalog_staging/staging.toml")
            .exists(),
        "a catalog with a dangling dependency must not be staged"
    );
}
