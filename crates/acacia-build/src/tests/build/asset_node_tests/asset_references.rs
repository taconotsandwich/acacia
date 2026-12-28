// A node file can only name an asset by id, and nothing between authoring and
// the player checks that the id names anything: the node spawns, the loader
// finds no asset, and the component draws nothing. `step_pack_nodes` holds both
// the node files and the registry the catalog is built from, so it is the last
// place the mistake is still attributable to a file and a field.

#[cfg(feature = "acacia-tilemap")]
const DANGLING_ID: &str = "deadbeef-0000-4000-8000-000000000000";

/// A catalog holding just the image importer, so registry entries these tests
/// register through it validate during packing.
#[cfg(feature = "acacia-tilemap")]
fn image_importer_catalog() -> acacia_asset::ImporterCatalog {
    acacia_asset::ImporterCatalog::new(vec![
        acacia_asset::ImporterCatalogEntry::new(
            acacia_asset::ImporterDeclaration::new(
                acacia_asset::ImporterMetadata::new(
                    "image",
                    "test-binding",
                    "acacia-import-image",
                    ["png"],
                    acacia_asset::ImportStage::Aggregate,
                ),
                acacia_asset::ImporterSettingsSchema::empty(),
            )
            .unwrap(),
            acacia_asset::ImporterImplementation::BuiltIn,
            "0.1.0",
        )
        .unwrap(),
    ])
    .unwrap()
}

/// Writes a project enabling the packages the world below authors, registers
/// `assets/hero.png` and its generated `sprite` subasset, and returns both ids:
/// the root is minted v4 at random, the subasset v5 over the root plus the
/// fragment, so a check that resolves only one of the two would show up here.
#[cfg(feature = "acacia-tilemap")]
fn asset_reference_project(project_dir: &Path, catalog: &acacia_asset::ImporterCatalog) -> (AssetId, AssetId) {
    std::fs::create_dir_all(project_dir.join("assets/worlds")).unwrap();
    std::fs::write(
        project_dir.join("acacia.toml"),
        r#"[project]
name = "asset-references"
[engine]
version = "0.1.0"
[engine.packages]
enabled = ["acacia-rendering2d", "acacia-tilemap"]
"#,
    )
    .unwrap();

    let mut registry = acacia_asset::AssetRegistry::new();
    let root_id = catalog
        .register_imported_source(&mut registry, "assets/hero.png", "acacia.image.texture")
        .unwrap();
    let subasset_id = registry
        .register_generated_subasset(root_id, "sprite", "acacia.render2d.sprite")
        .unwrap();
    write_project_registry(project_dir, &registry.to_toml().unwrap());
    (root_id, subasset_id)
}

fn registry_with_disabled_image_binding() -> acacia_asset::AssetRegistry {
    acacia_asset::AssetRegistry::from_toml(&format!(
        r#"schema = {FIXTURE_REGISTRY_SCHEMA}

[[assets]]
id = "11111111-2222-4333-8444-555555555555"
path = "assets/hero.png"
key = "project://assets/hero.png"
type_name = "acacia.image.texture"

[assets.importer]
importer_id = "image"

[assets.importer.settings]
"#
    ))
    .unwrap()
}

#[test]
fn build_registry_validation_only_tolerates_disabled_importers_for_no_std_hosts() {
    let dir = tempfile::tempdir().unwrap();
    let no_std_project = dir.path().join("no-std");
    let std_project = dir.path().join("std");
    std::fs::create_dir_all(&no_std_project).unwrap();
    std::fs::create_dir_all(&std_project).unwrap();
    std::fs::write(
        no_std_project.join("acacia.toml"),
        r#"[project]
name = "no-std"
[engine.packages]
enabled = []
[build.host]
default = "handheld"
[build.host.handheld]
kind = "no-std"
target = "aarch64-unknown-none"
"#,
    )
    .unwrap();
    std::fs::write(
        std_project.join("acacia.toml"),
        r#"[project]
name = "std"
[engine.packages]
enabled = []
"#,
    )
    .unwrap();
    let registry = registry_with_disabled_image_binding();
    let catalog = acacia_asset::ImporterCatalog::empty();
    let no_std_ctx = BuildContext::new(
        &no_std_project,
        BuildProfile::Dev,
        TargetPlatform::Bare,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    let std_ctx = BuildContext::new(
        &std_project,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();

    assert_eq!(
        assets::validate_registry_for_build(&no_std_ctx, &catalog, &registry).unwrap(),
        ["assets/hero.png"]
    );
    let error = assets::validate_registry_for_build(&std_ctx, &catalog, &registry)
        .unwrap_err()
        .to_string();
    assert!(error.contains("binds importer 'image', but its source is not importable"));
}

#[cfg(feature = "acacia-tilemap")]
#[test]
fn pack_rejects_node_reference_to_unregistered_asset() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    let catalog = image_importer_catalog();
    let (_root_id, subasset_id) = asset_reference_project(project_dir, &catalog);

    // Two components from different packages, so the failure cannot be a
    // special case for the one field the report happened to name. `TileData`
    // resolves; only the two sabotaged fields may be reported.
    std::fs::write(
        project_dir.join("assets/worlds/main.acacia"),
        format!(
            r#"[node_file]
id = "f3a214e9-4c28-4e6a-a264-2e65efaaf920"
name = "main"
format_version = {NODE_FORMAT}

[[node]]
id = "b2f0380c-e332-437f-b66c-6d9a77e050a3"
name = "Body1"
order = 0
dimension = "2d"

[node.transform_2d]
position = [0.0, 0.0]
rotation = 0.0
scale = [1.0, 1.0]

[node.components.SpriteRenderer]
Sprite = "{DANGLING_ID}"

[[node]]
id = "b2f0380c-e332-437f-b66c-6d9a77e050a4"
name = "Ground"
order = 1
dimension = "2d"

[node.transform_2d]
position = [0.0, 0.0]
rotation = 0.0
scale = [1.0, 1.0]

[node.components.Tilemap2D]
Tileset = "{DANGLING_ID}"
TileData = "{subasset_id}"
Projection = "Orthogonal"
"#
        ),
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
    let error = assets::step_pack_nodes_with_catalog(&ctx, &catalog)
        .expect_err("a reference to an unregistered asset id must fail packing");
    let BuildError::Assets(inner) = error else {
        panic!("expected Assets error, got: {error:?}");
    };
    let crate::error::AssetBuildError::UnresolvedAssetReferences { path, unresolved } = *inner else {
        panic!("expected UnresolvedAssetReferences, got: {inner:?}");
    };

    assert!(path.ends_with("main.acacia"), "names the world file: {}", path.display());
    assert!(
        unresolved.iter().any(|entry| {
            entry == &format!(
                "asset {DANGLING_ID} referenced by 'Body1.SpriteRenderer.Sprite' is not in the asset registry"
            )
        }),
        "names the id, node, component and field: {unresolved:?}"
    );
    assert!(
        unresolved.iter().any(|entry| {
            entry == &format!(
                "asset {DANGLING_ID} referenced by 'Ground.Tilemap2D.Tileset' is not in the asset registry"
            )
        }),
        "reports every unresolved field, not only the first: {unresolved:?}"
    );
    assert!(
        !unresolved.iter().any(|entry| entry.contains(&subasset_id.to_string())),
        "does not report the resolvable sibling field: {unresolved:?}"
    );
    assert!(
        !ctx.paths.product_dir().join("data/worlds/main.bin").exists(),
        "a world with an unresolved reference must not ship"
    );
}

#[cfg(feature = "acacia-tilemap")]
#[test]
fn pack_accepts_registered_root_subasset_and_unset_references() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    let catalog = image_importer_catalog();
    let (root_id, subasset_id) = asset_reference_project(project_dir, &catalog);

    // Every legitimate spelling of a reference: a v5 subasset id, the v4 root
    // id it derives from, the nil id an unset `AssetRef` field serializes to,
    // and the field left out of the authored table entirely.
    std::fs::write(
        project_dir.join("assets/worlds/main.acacia"),
        format!(
            r#"[node_file]
id = "f3a214e9-4c28-4e6a-a264-2e65efaaf920"
name = "main"
format_version = {NODE_FORMAT}

[[node]]
id = "b2f0380c-e332-437f-b66c-6d9a77e050a3"
name = "Body1"
order = 0
dimension = "2d"

[node.transform_2d]
position = [0.0, 0.0]
rotation = 0.0
scale = [1.0, 1.0]

[node.components.SpriteRenderer]
Sprite = "{subasset_id}"

[[node]]
id = "b2f0380c-e332-437f-b66c-6d9a77e050a4"
name = "Body2"
order = 1
dimension = "2d"

[node.transform_2d]
position = [0.0, 0.0]
rotation = 0.0
scale = [1.0, 1.0]

[node.components.SpriteRenderer]
Sprite = "{root_id}"

[[node]]
id = "b2f0380c-e332-437f-b66c-6d9a77e050a5"
name = "Body3"
order = 2
dimension = "2d"

[node.transform_2d]
position = [0.0, 0.0]
rotation = 0.0
scale = [1.0, 1.0]

[node.components.SpriteRenderer]
Sprite = "00000000-0000-0000-0000-000000000000"

[[node]]
id = "b2f0380c-e332-437f-b66c-6d9a77e050a6"
name = "Body4"
order = 3
dimension = "2d"

[node.transform_2d]
position = [0.0, 0.0]
rotation = 0.0
scale = [1.0, 1.0]

[node.components.SpriteRenderer]
FlipX = true
"#
        ),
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
    assets::step_pack_nodes_with_catalog(&ctx, &catalog).unwrap();

    let packed = std::fs::read(ctx.paths.product_dir().join("data/worlds/main.bin")).unwrap();
    let node_file = acacia_node::binary::read::read_binary(&packed).unwrap();
    let shipped: Vec<String> = node_file
        .nodes
        .iter()
        .flat_map(|node| node.components.iter())
        .map(|(_, payload)| payload.to_string())
        .collect();
    assert!(
        shipped.iter().any(|payload| payload.contains(&subasset_id.to_string())),
        "the subasset reference ships as authored: {shipped:?}"
    );
    assert!(
        shipped.iter().any(|payload| payload.contains(&root_id.to_string())),
        "the root reference ships as authored: {shipped:?}"
    );

    // The steps that consume packed nodes stay green on the same project.
    build_and_pack_content_groups(&ctx).unwrap();
    step_generate_catalog(&ctx).unwrap();
}

#[test]
fn step_pack_nodes_rejects_ignored_startup_world_and_ignored_instance() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    std::fs::create_dir_all(project_dir.join("assets/worlds")).unwrap();
    std::fs::create_dir_all(project_dir.join("assets/raw")).unwrap();
    std::fs::write(
        project_dir.join("acacia.toml"),
        concat!(
            "[project]\nname = \"ignored-world\"\n",
            "[engine]\nversion = \"0.1.0\"\n",
            "[engine.packages]\nenabled = []\n",
            "[build]\nstartup_world = \"assets/worlds/main.acacia\"\n",
        ),
    )
    .unwrap();
    let world_body = format!(
        r#"[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "main"
format_version = {NODE_FORMAT}

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Prop"
order = 0
dimension = "3d"
instance = "assets/raw/prop.acacia"
"#
    );
    std::fs::write(project_dir.join("assets/worlds/main.acacia"), &world_body).unwrap();
    std::fs::write(project_dir.join("assets/raw/prop.acacia"), &world_body).unwrap();
    std::fs::write(project_dir.join(".acaciaignore"), "assets/raw/\n").unwrap();

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    let catalog = acacia_asset::ImporterCatalog::new(Vec::new()).unwrap();
    let err = assets::step_pack_nodes_with_catalog(&ctx, &catalog).unwrap_err();
    assert!(
        err.to_string().contains("assets/raw/prop.acacia") && err.to_string().contains(".acaciaignore"),
        "expected ignored instance error: {err}"
    );

    std::fs::write(project_dir.join(".acaciaignore"), "assets/worlds/main.acacia\n").unwrap();
    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    let err = assets::step_pack_nodes_with_catalog(&ctx, &catalog).unwrap_err();
    assert!(
        err.to_string().contains("startup world") && err.to_string().contains(".acaciaignore"),
        "expected ignored startup world error: {err}"
    );
}

#[cfg(feature = "acacia-tilemap")]
#[test]
fn step_pack_nodes_reports_acaciaignore_when_world_references_ignored_asset_id() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    let catalog = image_importer_catalog();
    let (root_id, subasset_id) = asset_reference_project(project_dir, &catalog);
    std::fs::write(project_dir.join(".acaciaignore"), "assets/hero.png\n").unwrap();
    std::fs::write(
        project_dir.join("assets/worlds/main.acacia"),
        format!(
            r#"[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "main"
format_version = {NODE_FORMAT}

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Hero"
order = 0
dimension = "2d"

[node.components.SpriteRenderer]
Sprite = "{subasset_id}"
"#
        ),
    )
    .unwrap();

    let world = acacia_node::parse_node_file(
        &std::fs::read_to_string(project_dir.join("assets/worlds/main.acacia")).unwrap(),
    )
    .unwrap();
    let check_issues = crate::NodeComponentValidator::new().validate_node_file(
        &world,
        Some(project_dir),
        Some(&["acacia-rendering2d".to_string(), "acacia-tilemap".to_string()]),
    );
    assert!(
        check_issues
            .iter()
            .any(|issue| issue.contains(&subasset_id.to_string())
                && issue.contains("assets/hero.png")
                && issue.contains(".acaciaignore")),
        "expected check diagnostic for ignored subasset: {check_issues:?}"
    );

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    let err = assets::step_pack_nodes_with_catalog(&ctx, &catalog).unwrap_err();
    let text = err.to_string();
    assert!(
        text.contains(&subasset_id.to_string())
            && text.contains("assets/hero.png")
            && text.contains(".acaciaignore"),
        "expected .acaciaignore diagnostic for ignored subasset of {root_id}: {text}"
    );

    // Un-ignoring makes the world pass check with the preserved subasset id.
    std::fs::write(project_dir.join(".acaciaignore"), "").unwrap();
    let restored_issues = crate::NodeComponentValidator::new().validate_node_file(
        &world,
        Some(project_dir),
        Some(&["acacia-rendering2d".to_string(), "acacia-tilemap".to_string()]),
    );
    assert!(
        restored_issues.is_empty(),
        "world referencing un-ignored asset must pass check: {restored_issues:?}"
    );
}

#[cfg(feature = "acacia-tilemap")]
#[test]
fn step_pack_content_groups_excludes_ignored_still_registered_asset() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    let catalog = image_importer_catalog();
    let (ignored_root_id, ignored_sub_id) = asset_reference_project(project_dir, &catalog);

    // Add a second non-ignored asset to the same registry and target manifest.
    let mut write = acacia_asset::ProjectImportStore::begin_write(project_dir).unwrap();
    let keep_id = catalog
        .register_imported_source(write.registry_mut(), "assets/keep.png", "acacia.image.texture")
        .unwrap();
    write.commit().unwrap();
    let target = acacia_asset::ImportTarget::standard("linux", acacia_asset::ImportRole::Client).unwrap();
    publish_import_output(
        project_dir,
        &target,
        PublishedOutput {
            primary_asset_id: keep_id,
            asset_id: keep_id,
            subasset: None,
            type_name: "acacia.image.texture",
            dependencies: &[],
        },
        "keep.tex",
        b"keep-texture",
    );
    std::fs::write(project_dir.join("assets/keep.png"), b"keep-src").unwrap();
    std::fs::write(project_dir.join(".acaciaignore"), "assets/hero.png\n").unwrap();

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    crate::build::content_groups::step_pack_content_groups(&ctx).unwrap();
    crate::build::content_groups::step_generate_catalog(&ctx).unwrap();

    use acacia_loader::Catalog;
    let catalog_bytes = std::fs::read(ctx.paths.data_dir().join("catalog.bin")).expect("read built catalog");
    let built_catalog = acacia_loader::BinaryCatalog::from_bytes(&catalog_bytes).expect("decode built catalog");
    let packed_ids: std::collections::HashSet<AssetId> = built_catalog
        .all_entries()
        .iter()
        .map(|entry| entry.asset_id)
        .collect();
    assert!(
        packed_ids.contains(&keep_id),
        "non-ignored asset must be packed into catalog"
    );
    assert!(
        !packed_ids.contains(&ignored_root_id) && !packed_ids.contains(&ignored_sub_id),
        "ignored still-registered asset and its subasset must not appear in built catalog"
    );
    let store = acacia_asset::ProjectImportStore::open(project_dir).unwrap();
    assert!(
        store.registry().lookup(ignored_root_id).is_some() && store.registry().lookup(ignored_sub_id).is_some(),
        "building must never delete ignored entries from the committed registry"
    );
}
