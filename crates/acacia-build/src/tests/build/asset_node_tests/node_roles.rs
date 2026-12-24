// One project's client and server builds pack the same world without the nodes
// of the other role.

const SPAWNER_NODE: &str = "f1000000-0000-0000-0000-000000000002";

/// Writes a project of engine packages `packages` holding `files`, each a path
/// under `assets/` with the nodes it declares.
fn write_role_project(project_dir: &Path, packages: &str, files: &[(&str, &str)]) {
    std::fs::write(
        project_dir.join("acacia.toml"),
        format!(
            "[project]\nname = \"node-roles\"\n[engine]\nversion = \"0.1.0\"\n\
             [engine.packages]\nenabled = {packages}\n"
        ),
    )
    .unwrap();
    for (index, (path, nodes)) in files.iter().enumerate() {
        let path = project_dir.join("assets").join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let header = format!(
            "[node_file]\nid = \"f0000000-0000-0000-0000-00000000000{index}\"\nname = \"file\"\n\
             format_version = {NODE_FORMAT}\n"
        );
        std::fs::write(path, header + nodes).unwrap();
    }
}

fn pack_for_role(project_dir: &Path, role: RuntimeRole) -> Result<acacia_node::NodeFile, BuildError> {
    let mut ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux, role, None).unwrap();
    let target = acacia_script_fields::ScriptReferenceField::direct("target");
    ctx.script_reference_fields
        .register_script("my_game::Follower", vec![target])
        .unwrap();
    step_pack_nodes(&ctx)?;
    let packed = std::fs::read(ctx.paths.product_dir().join("data/worlds/main.bin")).unwrap();
    Ok(acacia_node::binary::read::read_binary(&packed).unwrap())
}

/// The value a packed node holds for `field` of `component`.
fn packed_field(node: &acacia_node::NodeData, component: &str, field: &str) -> acacia_binary::Value {
    let authoring = acacia_import::authoring_components();
    let descriptor = &authoring.registry().get_by_name(component).unwrap().component_descriptor;
    let key = acacia_node::file::component_storage_key(descriptor.id);
    let payload = acacia_node::file::try_decode_component_payload(&key, &node.components[&key]).unwrap();
    let fields = acacia_node::file::decode_component_fields(descriptor, &payload.fields).unwrap();
    fields[field].clone()
}

fn packed_names(world: &acacia_node::NodeFile) -> Vec<&str> {
    world.nodes.iter().map(|node| &*node.name).collect()
}

#[test]
fn a_client_and_a_server_build_pack_the_nodes_of_their_role() {
    let dir = tempfile::tempdir().unwrap();
    let nodes = format!(
        r#"
[[node]]
id = "f1000000-0000-0000-0000-000000000001"
name = "World"
order = 0
dimension = "general"

[[node]]
id = "{SPAWNER_NODE}"
name = "Spawner"
order = 0
parent = "f1000000-0000-0000-0000-000000000001"
dimension = "general"

[node.components.NodeRole]
role = "server"

[[node]]
id = "f1000000-0000-0000-0000-000000000003"
name = "SpawnPoint"
order = 0
parent = "{SPAWNER_NODE}"
dimension = "general"

[[node]]
id = "f1000000-0000-0000-0000-000000000004"
name = "Hud"
order = 1
dimension = "general"

[node.components.NodeRole]
role = "client"

[[node]]
id = "f1000000-0000-0000-0000-000000000005"
name = "Follower"
order = 2
dimension = "general"

[node.scripts."my_game::Follower"]
target = "{SPAWNER_NODE}"
"#
    );
    write_role_project(dir.path(), "[]", &[("worlds/main.acacia", &nodes)]);

    let client = pack_for_role(dir.path(), RuntimeRole::Client).unwrap();
    assert_eq!(packed_names(&client), ["World", "Hud", "Follower"]);
    let follower = client.nodes[2].scripts["my_game::Follower"].as_table().unwrap();
    assert_eq!(follower["target"].as_str(), Some(SPAWNER_NODE));

    let server = pack_for_role(dir.path(), RuntimeRole::Server).unwrap();
    assert_eq!(packed_names(&server), ["World", "Spawner", "SpawnPoint", "Follower"]);
}

#[test]
fn an_instance_leaves_out_its_source_nodes_of_the_other_role_with_their_overrides() {
    let dir = tempfile::tempdir().unwrap();
    let guard = r#"
[[node]]
id = "f2000000-0000-0000-0000-000000000001"
name = "Guard"
order = 0
dimension = "general"

[[node]]
id = "f2000000-0000-0000-0000-000000000002"
name = "Brain"
order = 0
parent = "f2000000-0000-0000-0000-000000000001"
dimension = "general"

[node.components.RenderLayers]
mask = 1

[node.components.NodeRole]
role = "server"

[[node]]
id = "f2000000-0000-0000-0000-000000000003"
name = "Voice"
order = 1
parent = "f2000000-0000-0000-0000-000000000001"
dimension = "general"

[node.components.NodeRole]
role = "client"
"#;
    let world = format!(
        r#"
[[node]]
id = "f1000000-0000-0000-0000-000000000001"
name = "Gate"
order = 0
dimension = "general"
instance = "assets/node-assets/guard.acacia"

[node.overrides]
schema = {FIXTURE_REGISTRY_SCHEMA}

[node.overrides.nodes."f2000000-0000-0000-0000-000000000002".components.RenderLayers]
mask = 4
"#
    );
    write_role_project(
        dir.path(),
        "[]",
        &[("node-assets/guard.acacia", guard), ("worlds/main.acacia", &world)],
    );

    let client = pack_for_role(dir.path(), RuntimeRole::Client).unwrap();
    assert_eq!(packed_names(&client), ["Gate", "Voice"]);
    assert!(client.nodes.iter().all(|node| node.overrides.is_none()));

    let server = pack_for_role(dir.path(), RuntimeRole::Server).unwrap();
    assert_eq!(packed_names(&server), ["Gate", "Brain"]);
    let mask = packed_field(&server.nodes[1], "RenderLayers", "mask");
    assert_eq!(mask, acacia_binary::Value::Integer(4), "the override is on the node it names");
}

#[test]
fn a_world_with_a_node_no_role_holds_fails_both_builds() {
    let dir = tempfile::tempdir().unwrap();
    let nodes = r#"
[[node]]
id = "f1000000-0000-0000-0000-000000000001"
name = "Spawner"
order = 0
dimension = "general"

[node.components.NodeRole]
role = "server"

[[node]]
id = "f1000000-0000-0000-0000-000000000002"
name = "Banner"
order = 0
parent = "f1000000-0000-0000-0000-000000000001"
dimension = "general"

[node.components.NodeRole]
role = "client"
"#;
    write_role_project(dir.path(), "[]", &[("worlds/main.acacia", nodes)]);

    for role in [RuntimeRole::Client, RuntimeRole::Server] {
        let BuildError::Assets(error) = pack_for_role(dir.path(), role).unwrap_err() else {
            panic!("a node of no role fails node packing");
        };
        let crate::error::AssetBuildError::UnpackableComponents { path, issues } = *error else {
            panic!("expected UnpackableComponents, got: {error:?}");
        };
        assert!(path.ends_with("worlds/main.acacia"), "{}", path.display());
        assert_eq!(issues.len(), 1, "{issues:?}");
        assert!(issues[0].contains("'Banner'") && issues[0].contains("'Spawner'"), "{issues:?}");
    }
}

/// A camera whose zone anchor is a node of the other role packs with no
/// anchor.
#[cfg(feature = "acacia-rendering2d")]
#[test]
fn a_component_reference_to_a_node_of_the_other_role_packs_empty() {
    let dir = tempfile::tempdir().unwrap();
    let nodes = format!(
        r#"
[[node]]
id = "{SPAWNER_NODE}"
name = "Spawner"
order = 0
dimension = "general"

[node.components.NodeRole]
role = "server"

[[node]]
id = "f1000000-0000-0000-0000-000000000003"
name = "Camera"
order = 1
dimension = "2d"

[node.transform_2d]
position = [0.0, 0.0]
rotation = 0.0
scale = [1.0, 1.0]

[node.components.Camera2D]
ZoneAnchor = "{SPAWNER_NODE}"
"#
    );
    write_role_project(dir.path(), "[\"acacia-rendering2d\"]", &[("worlds/main.acacia", &nodes)]);

    let client = pack_for_role(dir.path(), RuntimeRole::Client).unwrap();
    assert_eq!(packed_names(&client), ["Camera"]);
    let anchor = packed_field(&client.nodes[0], "Camera2D", "ZoneAnchor");
    assert_eq!(anchor.as_str(), Some(""));
}

/// What a game of `role` keeps of the project's world when it runs from the
/// authored files, as in Play.
#[cfg(feature = "acacia-rendering2d")]
fn play_in_role(project_dir: &Path, role: RuntimeRole) -> acacia_node::NodeFile {
    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux, role, None).unwrap();
    let authoring = acacia_import::authoring_components();
    let source = std::fs::read_to_string(project_dir.join("assets/worlds/main.acacia")).unwrap();
    let world = acacia_node::parse_node_file(&source).unwrap();
    let (mut world, instances) = acacia_node::expand_project_node_instances(world, project_dir).unwrap();
    acacia_node::remap_expanded_component_references(&mut world, &instances, authoring.registry()).unwrap();
    let (mut world, issues) = acacia_node::canonicalize_node_components(&world, authoring.registry());
    assert!(issues.is_empty(), "{issues:?}");

    let unloaded = authoring.unloaded_components(
        role,
        |package| ctx.engine_packages.contains(package),
        |package| ctx.runtime_includes(package),
    );
    let policy = match role {
        RuntimeRole::Client => acacia_node::NodeLoadPolicy::for_client(unloaded),
        RuntimeRole::Server => acacia_node::NodeLoadPolicy::for_server(unloaded),
    };
    policy.apply(&mut world, authoring.registry()).unwrap();
    world
}

/// Nodes of both roles with children, in the world and in an instance, and
/// cameras on nodes of both roles that name a node of one.
#[cfg(feature = "acacia-rendering2d")]
#[test]
fn a_build_and_play_keep_the_same_nodes_and_components() {
    const BRAIN_NODE: &str = "f2000000-0000-0000-0000-000000000002";
    let dir = tempfile::tempdir().unwrap();
    let camera = |id: &str, name: &str, parent: &str, anchor: &str| {
        format!(
            r#"
[[node]]
id = "{id}"
name = "{name}"
order = 5
parent = "{parent}"
dimension = "2d"

[node.transform_2d]
position = [0.0, 0.0]
rotation = 0.0
scale = [1.0, 1.0]

[node.components.RenderLayers]
mask = 2

[node.components.Camera2D]
ZoneAnchor = "{anchor}"
"#
        )
    };
    let node = |id: &str, name: &str, parent: Option<&str>, role: Option<&str>| {
        let parent = parent.map_or_else(String::new, |parent| format!("parent = \"{parent}\"\n"));
        let role = role.map_or_else(String::new, |role| {
            format!("\n[node.components.NodeRole]\nrole = \"{role}\"\n")
        });
        format!("\n[[node]]\nid = \"{id}\"\nname = \"{name}\"\norder = 0\n{parent}dimension = \"general\"\n{role}")
    };
    let guard_root = "f2000000-0000-0000-0000-000000000001";
    let voice = "f2000000-0000-0000-0000-000000000003";
    let guard = [
        node(guard_root, "Guard", None, None),
        node(BRAIN_NODE, "Brain", Some(guard_root), Some("server")),
        node("f2000000-0000-0000-0000-000000000004", "Memory", Some(BRAIN_NODE), None),
        node(voice, "Voice", Some(guard_root), Some("client")),
        node("f2000000-0000-0000-0000-000000000005", "Echo", Some(voice), None),
        camera("f2000000-0000-0000-0000-000000000006", "Lens", guard_root, BRAIN_NODE),
    ]
    .concat();
    let root = "f1000000-0000-0000-0000-000000000001";
    let hud = "f1000000-0000-0000-0000-000000000004";
    let world = [
        node(root, "World", None, None),
        node(SPAWNER_NODE, "Spawner", Some(root), Some("server")),
        node("f1000000-0000-0000-0000-000000000003", "SpawnPoint", Some(SPAWNER_NODE), None),
        node(hud, "Hud", Some(root), Some("client")),
        node("f1000000-0000-0000-0000-000000000005", "Score", Some(hud), None),
        camera("f1000000-0000-0000-0000-000000000006", "Camera", root, SPAWNER_NODE),
        "\n[[node]]\nid = \"f1000000-0000-0000-0000-000000000007\"\nname = \"Gate\"\norder = 6\n\
         dimension = \"general\"\ninstance = \"assets/node-assets/guard.acacia\"\n"
            .to_string(),
    ]
    .concat();
    write_role_project(
        dir.path(),
        "[\"acacia-rendering2d\"]",
        &[("node-assets/guard.acacia", &guard), ("worlds/main.acacia", &world)],
    );

    for (role, names, cameras) in [
        (
            RuntimeRole::Client,
            vec!["World", "Hud", "Score", "Camera", "Gate", "Voice", "Lens", "Echo"],
            2,
        ),
        (
            RuntimeRole::Server,
            vec!["World", "Spawner", "SpawnPoint", "Camera", "Gate", "Brain", "Lens", "Memory"],
            0,
        ),
    ] {
        let built = pack_for_role(dir.path(), role).unwrap();
        assert_eq!(packed_names(&built), names, "{role:?}");
        let camera = acacia_import::authoring_components()
            .registry()
            .get_by_name("Camera2D")
            .map(|camera| acacia_node::file::component_storage_key(camera.component_descriptor.id))
            .unwrap();
        let held = built.nodes.iter().filter(|node| node.components.contains_key(&camera));
        assert_eq!(held.count(), cameras, "{role:?}");

        let played = play_in_role(dir.path(), role);
        assert_eq!(packed_names(&played), names, "{role:?}");
        for (played, built) in played.nodes.iter().zip(&built.nodes) {
            assert_eq!(played.id, built.id, "{role:?}: {}", built.name);
            assert_eq!(played.components, built.components, "{role:?}: {}", built.name);
        }
    }
}
