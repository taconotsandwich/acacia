// Imported node assets stage into content groups through the same
// canonicalize-and-validate path the world packer uses, so the name-form
// component keys the node importer preserves never reach a player that
// decodes descriptor ids only.

#[cfg(feature = "acacia-rendering")]
fn read_group_asset(path: &std::path::Path, asset_id: AssetId) -> (Vec<AssetId>, Vec<u8>) {
    let bytes = std::fs::read(path).unwrap();
    let group = acacia_asset::AssetGroup::from_bytes(&bytes).unwrap();
    let ids = group.records().iter().map(|record| record.asset_id).collect();
    let payload = acacia_loader::decompress(
        group.encoded_asset(asset_id).expect("asset must be present in group"),
        group.compression(),
    )
    .unwrap();
    (ids, payload)
}

/// The 2D camera fixture, authored with the human-readable `Camera2D`
/// component name exactly as `samples/sample-2d-minimal` writes it. `zoom` is
/// parameterized so a test can prove the authored value survives staging.
#[cfg(feature = "acacia-rendering2d")]
fn authored_camera_node(zoom: f64) -> acacia_node::NodeFile {
    acacia_node::parse_node_file(&format!(
        r#"[node_file]
id = "f3a214e9-4c28-4e6a-a264-2e65efaaf920"
name = "main"
format_version = {NODE_FORMAT}

[[node]]
id = "b2f0380c-e332-437f-b66c-6d9a77e050a3"
name = "Camera"
order = 0
dimension = "2d"

[node.transform_2d]
position = [3.0, -4.0]
rotation = 0.5
scale = [1.0, 1.0]

[node.scripts."Game.CameraRig"]
Speed = 5.0

[node.components.Camera2D]
Zoom = {zoom}
BackgroundR = 0.08
BackgroundG = 0.10
BackgroundB = 0.14
BackgroundA = 1.0
Priority = 0
"#,
    ))
    .unwrap()
}

/// A name-form imported node must leave content-group staging in canonical
/// descriptor-id form with its authored field values intact.
#[cfg(feature = "acacia-rendering2d")]
#[test]
fn imported_name_form_node_stages_canonical() {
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
enabled = ["acacia-rendering2d"]

[assets.labels]
world = ["{id}"]

[assets.content_groups.core]
labels = ["world"]
compression = "none"
"#,
        ),
    )
    .unwrap();
    std::fs::create_dir_all(project_dir.join("assets")).unwrap();

    // Write the node into the import cache exactly as the node importer does:
    // verbatim binary, keeping the `Camera2D` name-form component key.
    let imported = acacia_node::binary::write::write_binary(&authored_camera_node(2.5)).unwrap();
    write_node_import_output(project_dir, &test_target(), id, id, "camera.bin", &imported);

    write_project_registry(project_dir, &write_registry_toml(&[(id, "worlds/main.acacia")]));

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    build_and_pack_content_groups(&ctx).unwrap();

    let (_, payload) = read_group_asset(&ctx.build_dir.join("data/groups/core.group"), id);
    let staged = acacia_node::binary::read::read_binary(&payload).unwrap();

    let (key, value) = staged.nodes[0].components.iter().next().unwrap();
    let staged_id = key
        .parse::<acacia_api_desc::DescriptorId>()
        .expect("a staged component key must be a descriptor id, not a name");

    let authoring = super::authoring_registry::authoring_components();
    let camera = authoring.registry.get_by_name("Camera2D").unwrap();
    assert_eq!(
        staged_id, camera.descriptor.id,
        "staged key must be the Camera2D descriptor id"
    );

    let decoded = acacia_node::file::try_decode_component_payload(key, value).unwrap();
    let fields = acacia_node::file::decode_component_fields(&camera.component_descriptor, &decoded.fields).unwrap();
    assert_eq!(
        fields.get("Zoom").and_then(|v| v.as_float()),
        Some(2.5),
        "the authored Zoom must survive canonicalization"
    );
}

/// A component whose owning engine package the project disables fails the
/// content-group step, naming the component, the package, and the asset path.
#[cfg(feature = "acacia-rendering2d")]
#[test]
fn imported_node_with_disabled_package_fails() {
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
world = ["{id}"]

[assets.content_groups.core]
labels = ["world"]
compression = "none"
"#,
        ),
    )
    .unwrap();
    std::fs::create_dir_all(project_dir.join("assets")).unwrap();

    let imported = acacia_node::binary::write::write_binary(&authored_camera_node(1.0)).unwrap();
    write_node_import_output(project_dir, &test_target(), id, id, "camera.bin", &imported);

    write_project_registry(project_dir, &write_registry_toml(&[(id, "worlds/main.acacia")]));

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    let err = build_and_pack_content_groups(&ctx)
        .expect_err("a component from a disabled package must fail staging");
    let BuildError::ContentGroups(inner) = err else {
        panic!("expected ContentGroups error, got: {err:?}");
    };
    let crate::error::ContentGroupBuildError::UnpackableImportedNode { asset_path, issues } = *inner else {
        panic!("expected UnpackableImportedNode, got: {inner:?}");
    };
    assert_eq!(asset_path, "assets/worlds/main.acacia");
    assert!(
        issues
            .iter()
            .any(|issue| issue.contains("Camera2D") && issue.contains("acacia-rendering2d")),
        "expected Camera2D and acacia-rendering2d in issues: {issues:?}"
    );
}

/// An already-canonical importer output stages unchanged: its single
/// descriptor-id component key, its field values, and its non-component
/// surfaces (scripts and transform) all survive the read/write round trip.
#[cfg(feature = "acacia-rendering2d")]
#[test]
fn already_canonical_node_stages_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    let id = AssetId::new();

    std::fs::write(
        project_dir.join("acacia.toml"),
        r#"
[project]
name = "test"
[engine]
version = "0.1.0"

[engine.packages]
enabled = ["acacia-rendering2d"]
"#,
    )
    .unwrap();
    std::fs::create_dir_all(project_dir.join("assets")).unwrap();

    // Canonicalize before writing into the cache, so the imported bytes are
    // already in descriptor-id form and staging must pass them through as-is.
    let authoring = super::authoring_registry::authoring_components();
    let (canonical, issues) =
        acacia_node::canonicalize_node_components(&authored_camera_node(3.0), &authoring.registry);
    assert!(issues.is_empty(), "fixture canonicalizes cleanly: {issues:?}");

    let imported = acacia_node::binary::write::write_binary(&canonical).unwrap();
    write_node_import_output(project_dir, &test_target(), id, id, "camera.bin", &imported);

    // No content_groups config: the node falls into the default group, which
    // exercises the second (default-group) staging site.
    write_project_registry(project_dir, &write_registry_toml(&[(id, "worlds/main.acacia")]));

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    build_and_pack_content_groups(&ctx).unwrap();

    let (_, payload) = read_group_asset(&ctx.build_dir.join("data/groups/default.group"), id);
    let staged = acacia_node::binary::read::read_binary(&payload).unwrap();

    let staged_node = &staged.nodes[0];
    let canonical_node = &canonical.nodes[0];

    // Exactly one component, still a descriptor id, byte-identical to the
    // canonical input (same key, same field payload).
    assert_eq!(staged_node.components.len(), 1);
    let (key, _) = staged_node.components.iter().next().unwrap();
    assert!(
        key.parse::<acacia_api_desc::DescriptorId>().is_ok(),
        "the canonical key stays a descriptor id: {key}"
    );
    assert_eq!(
        staged_node.components, canonical_node.components,
        "the component table survives staging unchanged"
    );

    // Non-component surfaces survive the read_binary -> write_binary round trip.
    assert_eq!(
        staged_node.scripts, canonical_node.scripts,
        "authored scripts survive staging"
    );
    assert!(
        !staged_node.scripts.is_empty(),
        "the fixture carries a script to prove scripts survive"
    );
    assert_eq!(
        staged_node.transform_2d, canonical_node.transform_2d,
        "the authored transform survives staging"
    );
    assert_eq!(
        staged_node.refs, canonical_node.refs,
        "the reference table survives staging"
    );
}

#[cfg(feature = "acacia-rendering3d")]
#[test]
fn imported_node_with_invalid_directional_light_fails_staging() {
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
enabled = ["acacia-rendering3d"]

[assets.labels]
world = ["{id}"]

[assets.content_groups.core]
labels = ["world"]
compression = "none"
"#,
        ),
    )
    .unwrap();
    std::fs::create_dir_all(project_dir.join("assets")).unwrap();

    let broken_light = acacia_node::parse_node_file(&format!(
        r#"[node_file]
id = "970d7a7d-b4bd-49b3-9eb4-e15172f8f039"
name = "main"
format_version = {NODE_FORMAT}

[[node]]
id = "c7c09921-4f8c-4c18-bf44-5327e97c6c87"
name = "Directional Light"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.components.DirectionalLight3D]
atmosphere_light = "None"
color = [1.0, 1.0, 1.0]
intensity = 100000.0
contact_shadows = false
angular_diameter = 0.53
shadow_resolution = 1024
"#
    ))
    .unwrap();

    let imported = acacia_node::binary::write::write_binary(&broken_light).unwrap();
    write_node_import_output(project_dir, &test_target(), id, id, "light.bin", &imported);

    write_project_registry(project_dir, &write_registry_toml(&[(id, "worlds/main.acacia")]));

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    let err = build_and_pack_content_groups(&ctx)
        .expect_err("a DirectionalLight3D missing casts_shadows must fail content-group staging");
    let BuildError::ContentGroups(inner) = err else {
        panic!("expected ContentGroups error, got: {err:?}");
    };
    let crate::error::ContentGroupBuildError::InvalidImportedNodeComponents { asset_path, issues } = *inner else {
        panic!("expected InvalidImportedNodeComponents, got: {inner:?}");
    };
    assert_eq!(asset_path, "assets/worlds/main.acacia");
    assert!(
        issues.iter().any(|issue| {
            issue.contains("Directional Light")
                && issue.contains(
                    "component deserialization error: \
                     acacia_light3d::components::DirectionalLight3D: missing field `casts_shadows`",
                )
        }),
        "must report the runtime deserialization error and node: {issues:?}"
    );
}
