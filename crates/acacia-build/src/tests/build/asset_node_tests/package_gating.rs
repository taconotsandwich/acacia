// A world authoring a Camera2D (owned by acacia-rendering2d). With the package
// disabled the component packs cleanly through the superset authoring registry
// but no player could decode it, so `step_pack_nodes` must fail here instead.
#[cfg(feature = "acacia-rendering2d")]
fn camera2d_world() -> String {
    format!(
        r#"[node_file]
id = "f3a214e9-4c28-4e6a-a264-2e65efaaf920"
name = "main"
format_version = {node_format}

[[node]]
id = "b2f0380c-e332-437f-b66c-6d9a77e050a3"
name = "MainCamera"
order = 0
dimension = "2d"

[node.transform_2d]
position = [0.0, 0.0]
rotation = 0.0
scale = [1.0, 1.0]

[node.components.Camera2D]
Zoom = 1.0
BackgroundR = 0.08
BackgroundG = 0.10
BackgroundB = 0.14
BackgroundA = 1.0
Priority = 0
"#,
        node_format = acacia_node::NODE_FILE_FORMAT
    )
}

#[cfg(feature = "acacia-rendering2d")]
#[test]
fn pack_rejects_component_from_disabled_engine_package() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    std::fs::create_dir_all(project_dir.join("assets/worlds")).unwrap();
    std::fs::write(
        project_dir.join("acacia.toml"),
        r#"[project]
name = "camera-gate"
[engine]
version = "0.1.0"
[engine.packages]
enabled = []
"#,
    )
    .unwrap();
    std::fs::write(project_dir.join("assets/worlds/main.acacia"), camera2d_world()).unwrap();

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    let error = step_pack_nodes(&ctx).expect_err("a component from a disabled engine package must fail packing");
    let BuildError::Assets(inner) = error else {
        panic!("expected Assets error, got: {error:?}");
    };
    let crate::error::AssetBuildError::UnpackableComponents { path, issues } = *inner else {
        panic!("expected UnpackableComponents, got: {inner:?}");
    };
    assert!(path.ends_with("main.acacia"), "names the file: {}", path.display());
    assert!(
        issues.iter().any(|issue| {
            issue.contains("Camera2D")
                && issue.contains("MainCamera")
                && issue.contains("acacia-rendering2d")
                && issue.contains("[engine.packages]")
        }),
        "expected Camera2D/MainCamera/acacia-rendering2d/[engine.packages] in issues: {issues:?}"
    );
}

#[cfg(feature = "acacia-rendering2d")]
#[test]
fn pack_accepts_component_when_owning_package_enabled() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    std::fs::create_dir_all(project_dir.join("assets/worlds")).unwrap();
    std::fs::write(
        project_dir.join("acacia.toml"),
        r#"[project]
name = "camera-gate"
[engine]
version = "0.1.0"
[engine.packages]
enabled = ["acacia-rendering2d"]
"#,
    )
    .unwrap();
    std::fs::write(project_dir.join("assets/worlds/main.acacia"), camera2d_world()).unwrap();

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    step_pack_nodes(&ctx).expect("enabling the owning package lets the component pack");

    let packed = std::fs::read(ctx.paths.product_dir().join("data/worlds/main.bin")).unwrap();
    let roundtrip = acacia_node::binary::read::read_binary(&packed).unwrap();
    let camera = roundtrip
        .nodes
        .iter()
        .find(|node| node.name == "MainCamera".into())
        .expect("the camera node survives packing");
    let (key, _) = camera.components.iter().next().expect("the camera keeps its component");
    assert!(
        key.parse::<acacia_api_desc::DescriptorId>().is_ok(),
        "the staged component key is a descriptor id, not the authored name: {key}"
    );
}
