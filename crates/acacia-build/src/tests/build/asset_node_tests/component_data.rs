// Node packing decodes every component through the runtime's registry and
// deserializers, so component data the runtime refuses to load fails at pack
// time naming the runtime error, the file, and the node.

#[cfg(feature = "acacia-core")]
fn directional_light_with_text_casts_shadows_world() -> String {
    format!(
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
casts_shadows = "yes"
contact_shadows = false
angular_diameter = 0.53
shadow_resolution = 1024
"#
    )
}

#[cfg(feature = "acacia-rendering3d")]
fn valid_directional_light_world() -> String {
    format!(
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
casts_shadows = true
contact_shadows = false
angular_diameter = 0.53
shadow_resolution = 1024
__acacia = {{ enabled = true }}
"#
    )
}

#[cfg(feature = "acacia-rendering3d")]
#[test]
fn pack_rejects_directional_light_with_text_casts_shadows() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    std::fs::create_dir_all(project_dir.join("assets/worlds")).unwrap();
    std::fs::write(
        project_dir.join("acacia.toml"),
        r#"[project]
name = "light-check"
[engine]
version = "0.1.0"
[engine.packages]
enabled = ["acacia-rendering3d"]
"#,
    )
    .unwrap();
    std::fs::write(
        project_dir.join("assets/worlds/main.acacia"),
        directional_light_with_text_casts_shadows_world(),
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
    let error = step_pack_nodes(&ctx)
        .expect_err("a DirectionalLight3D with text for casts_shadows must fail packing");
    let BuildError::Assets(inner) = error else {
        panic!("expected Assets error, got: {error:?}");
    };
    let crate::error::AssetBuildError::InvalidComponentData { path, issues } = *inner else {
        panic!("expected InvalidComponentData, got: {inner:?}");
    };
    assert!(path.ends_with("main.acacia"), "must name the file: {}", path.display());
    assert!(
        issues.iter().any(|issue| {
            issue.contains("Directional Light")
                && issue.contains(
                    "component deserialization error: \
                     acacia_light3d::components::DirectionalLight3D: invalid type: string \"yes\", expected a boolean",
                )
        }),
        "must report the runtime deserialization error and node: {issues:?}"
    );
    assert!(
        !ctx.paths.product_dir().join("data/worlds/main.bin").exists(),
        "a world with undecodable component data must not ship"
    );
}

#[cfg(feature = "acacia-rendering3d")]
#[test]
fn pack_accepts_valid_current_shape_directional_light() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    std::fs::create_dir_all(project_dir.join("assets/worlds")).unwrap();
    std::fs::write(
        project_dir.join("acacia.toml"),
        r#"[project]
name = "light-check"
[engine]
version = "0.1.0"
[engine.packages]
enabled = ["acacia-rendering3d"]
"#,
    )
    .unwrap();
    std::fs::write(
        project_dir.join("assets/worlds/main.acacia"),
        valid_directional_light_world(),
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
    step_pack_nodes(&ctx).expect("a current-shape DirectionalLight3D must pack cleanly");
    assert!(ctx.paths.product_dir().join("data/worlds/main.bin").is_file());
}

#[cfg(feature = "acacia-rendering3d")]
#[test]
fn pack_rejects_already_canonical_directional_light_with_text_casts_shadows() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    std::fs::create_dir_all(project_dir.join("assets/worlds")).unwrap();
    std::fs::write(
        project_dir.join("acacia.toml"),
        r#"[project]
name = "light-check-canonical"
[engine]
version = "0.1.0"
[engine.packages]
enabled = ["acacia-rendering3d"]
"#,
    )
    .unwrap();

    let authoring = acacia_import::authoring_components();
    let parsed = acacia_node::parse_node_file(&directional_light_with_text_casts_shadows_world()).unwrap();
    let (canonical, issues) = acacia_node::canonicalize_node_components(&parsed, authoring.registry());
    assert!(issues.is_empty(), "fixture canonicalizes before decoding: {issues:?}");
    acacia_node::write_node_file(&project_dir.join("assets/worlds/main.acacia"), &canonical).unwrap();

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    let error = step_pack_nodes(&ctx)
        .expect_err("canonical component payloads must also run through runtime decoding");
    let BuildError::Assets(inner) = error else {
        panic!("expected Assets error, got: {error:?}");
    };
    let crate::error::AssetBuildError::InvalidComponentData { path, issues } = *inner else {
        panic!("expected InvalidComponentData, got: {inner:?}");
    };
    assert!(path.ends_with("main.acacia"), "must name the file: {}", path.display());
    assert!(
        issues.iter().any(|issue| {
            issue.contains("Directional Light")
                && issue.contains(
                    "component deserialization error: \
                     acacia_light3d::components::DirectionalLight3D: invalid type: string \"yes\", expected a boolean",
                )
        }),
        "must report the runtime deserialization error and node: {issues:?}"
    );
}

#[cfg(all(feature = "acacia-core", not(feature = "acacia-rendering3d")))]
#[test]
fn pack_rejects_directional_light_when_package_not_compiled() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    std::fs::create_dir_all(project_dir.join("assets/worlds")).unwrap();
    std::fs::write(
        project_dir.join("acacia.toml"),
        r#"[project]
name = "unlinked-light"
[engine]
version = "0.1.0"
[engine.packages]
enabled = []
"#,
    )
    .unwrap();
    std::fs::write(
        project_dir.join("assets/worlds/main.acacia"),
        directional_light_with_text_casts_shadows_world(),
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
    let error = step_pack_nodes(&ctx)
        .expect_err("a component from an unlinked package must fail packing");
    let BuildError::Assets(inner) = error else {
        panic!("expected Assets error, got: {error:?}");
    };
    let crate::error::AssetBuildError::CanonicalizeComponents { path, issues } = *inner else {
        panic!("expected CanonicalizeComponents, got: {inner:?}");
    };
    assert!(path.ends_with("main.acacia"), "must name the file: {}", path.display());
    assert!(
        issues.iter().any(|issue| {
            issue.contains("DirectionalLight3D")
                && issue.contains("Directional Light")
                && issue.contains("no runtime descriptor registered")
        }),
        "must name component, node, and missing descriptor: {issues:?}"
    );
}
