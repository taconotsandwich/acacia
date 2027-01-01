use acacia_api_desc::{ComponentDescriptor, FieldType};
use acacia_binary::Value;
use acacia_node::file::{COMPONENT_FIELDS_FIELD, component_storage_key, decode_component_fields};
use acacia_node::{NodeComponent, NodeData, NodeRole};

use super::*;

mod play;

const ROLES: [RuntimeRole; 2] = [RuntimeRole::Client, RuntimeRole::Server];
const NOTHING: [&str; 0] = [];

#[test]
fn every_registered_authoring_component_declares_an_editor_icon() {
    let authoring = authoring_components();
    let mut missing = Vec::new();
    for registration in authoring.registry().descriptors() {
        let descriptor = &registration.component_descriptor;
        if descriptor.classification.authoring {
            if !descriptor
                .icon
                .as_deref()
                .is_some_and(|icon| acacia_api_desc::EditorIcons::name(icon).is_some())
            {
                missing.push(descriptor.name.clone());
            }
            descriptor.validate().unwrap();
        }
    }
    missing.sort();
    assert!(missing.is_empty(), "components without editor icons: {missing:?}");
}

/// Guards the assembly against silent re-export or feature-gate drift:
/// every hand-authorable component name a 2D or 3D world can use must
/// resolve to a descriptor with a stable id.
#[test]
fn authoring_registry_resolves_authorable_component_names() {
    let authoring = authoring_components();
    for name in [
        "RenderLayers",
        "Tags",
        "NodeRole",
        #[cfg(feature = "acacia-rendering3d")]
        "Camera3D",
        #[cfg(feature = "acacia-rendering3d")]
        "MeshRenderer",
        #[cfg(feature = "acacia-rendering3d")]
        "RectLight",
        #[cfg(feature = "acacia-rendering3d")]
        "DiscLight",
        #[cfg(feature = "acacia-rendering3d")]
        "ReflectionProbe",
        #[cfg(feature = "acacia-rendering3d")]
        "ProbeVolume",
        #[cfg(feature = "acacia-rendering2d")]
        "Camera2D",
        #[cfg(feature = "acacia-rendering2d")]
        "SpriteRenderer",
        #[cfg(feature = "acacia-animation2d")]
        "SpriteAnimator",
        #[cfg(feature = "acacia-animation2d")]
        "Animator2D",
        #[cfg(feature = "acacia-animation2d")]
        "SkeletonRenderer",
        #[cfg(feature = "acacia-animation2d")]
        "SkeletonShadowCaster",
        #[cfg(feature = "acacia-tilemap")]
        "Tilemap2D",
        #[cfg(feature = "acacia-tilemap")]
        "TilemapAnimator",
        #[cfg(feature = "acacia-tilemap3d")]
        "Tilemap3D",
        #[cfg(feature = "acacia-ui")]
        "UICanvas",
        #[cfg(feature = "acacia-rendering")]
        "TextRenderer",
        #[cfg(feature = "acacia-rendering")]
        "CameraRenderOverrides",
        #[cfg(feature = "acacia-rendering")]
        "GizmoRenderer2D",
        #[cfg(feature = "acacia-rendering")]
        "GizmoRenderer3D",
        #[cfg(all(feature = "acacia-audio", feature = "dimension-2d"))]
        "AudioSource2D",
        #[cfg(all(feature = "acacia-audio", feature = "dimension-3d"))]
        "AudioSource3D",
        #[cfg(all(feature = "acacia-audio", any(feature = "dimension-2d", feature = "dimension-3d")))]
        "AudioRoom",
        #[cfg(all(feature = "acacia-audio", any(feature = "dimension-2d", feature = "dimension-3d")))]
        "AudioPortal",
        #[cfg(all(feature = "acacia-audio", any(feature = "dimension-2d", feature = "dimension-3d")))]
        "AudioSurface",
        #[cfg(all(feature = "acacia-audio", any(feature = "dimension-2d", feature = "dimension-3d")))]
        "MultiPositionEmitter",
        #[cfg(feature = "acacia-navigation3d")]
        "NavMeshAgent3D",
        #[cfg(feature = "acacia-terrain2d")]
        "Terrain2D",
        #[cfg(feature = "acacia-terrain3d")]
        "Terrain3D",
        #[cfg(feature = "acacia-physics3d")]
        "Rigidbody3D",
        #[cfg(feature = "acacia-physics2d")]
        "Rigidbody2D",
        #[cfg(feature = "acacia-cloth")]
        "Cloth",
        #[cfg(feature = "acacia-environment3d")]
        "Atmosphere",
        #[cfg(feature = "acacia-environment3d")]
        "SkyCubemap",
        #[cfg(feature = "acacia-environment3d")]
        "VolumetricClouds",
        #[cfg(feature = "acacia-environment3d")]
        "VolumetricFog",
        #[cfg(feature = "acacia-lighting2d")]
        "PointLight2D",
        #[cfg(feature = "acacia-lighting2d")]
        "SpotLight2D",
        #[cfg(feature = "acacia-particles3d")]
        "CpuParticleSystem3D",
        #[cfg(feature = "acacia-particles3d")]
        "GpuParticleSystem3D",
        #[cfg(feature = "acacia-particles2d")]
        "CpuParticleSystem2D",
        #[cfg(feature = "acacia-particles2d")]
        "GpuParticleSystem2D",
        #[cfg(feature = "acacia-water")]
        "WaterSurface",
        #[cfg(feature = "acacia-water")]
        "Buoyancy",
        "Spline2D",
        "Spline3D",
        "Zone2D",
        "Zone3D",
    ] {
        let descriptor = authoring
            .registry()
            .get_by_name(name)
            .unwrap_or_else(|| panic!("'{name}' must be registered for authoring"));
        assert_eq!(
            descriptor.descriptor.id,
            descriptor.component_descriptor.key.descriptor_id(),
            "'{name}' descriptor id must derive from its key"
        );
    }
}

#[test]
fn every_descriptor_has_an_owning_package() {
    let authoring = authoring_components();
    for descriptor in authoring.registry().descriptors() {
        assert!(
            authoring.owners.contains_key(&descriptor.descriptor.id),
            "descriptor '{}' has no owning engine package",
            descriptor.name
        );
    }
}

#[test]
fn default_authored_tables_only_use_declared_fields() {
    let authoring = authoring_components();
    let mut checked = Vec::new();
    let mut failures = Vec::new();
    for descriptor in authoring.registry().descriptors() {
        let Some(default_fn) = descriptor.default_fn.as_ref() else {
            continue;
        };
        let authored = match default_fn() {
            Ok(authored) => authored,
            Err(error) => {
                failures.push(format!("'{}' default failed: {error}", descriptor.name));
                continue;
            }
        };
        checked.push(descriptor.name);
        if let Err(error) = acacia_node::file::encode_component_payload(&descriptor.component_descriptor, authored) {
            failures.push(format!(
                "'{}' default violates its descriptor: {error}",
                descriptor.name
            ));
        }
    }

    #[cfg(feature = "acacia-animation3d")]
    assert!(
        checked.contains(&"MorphWeights"),
        "the registry guard must cover MorphWeights"
    );
    failures.sort();
    assert!(
        failures.is_empty(),
        "default authored tables violated their descriptors:\n{}",
        failures.join("\n")
    );
}

#[test]
fn every_owner_is_a_catalog_engine_package() {
    let authoring = authoring_components();
    let catalog = acacia_engine_packages::catalog();
    for packages in authoring.owners.values() {
        for package in *packages {
            assert!(
                *package == "acacia-core" || catalog.iter().any(|spec| spec.id == *package),
                "owner '{package}' is not a catalog engine package"
            );
        }
    }
}

#[test]
fn spot_check_descriptor_attributions() {
    let authoring = authoring_components();
    let owner_of = |name: &str| -> &[&str] {
        let id = authoring
            .registry()
            .get_by_name(name)
            .unwrap_or_else(|| panic!("'{name}' must be registered"))
            .descriptor
            .id;
        authoring
            .owners
            .get(&id)
            .copied()
            .unwrap_or_else(|| panic!("'{name}' must be attributed to a package"))
    };
    // 2D lights are their own package, not render2d.
    #[cfg(feature = "acacia-lighting2d")]
    assert_eq!(owner_of("PointLight2D"), &["acacia-lighting2d"][..]);
    #[cfg(feature = "acacia-lighting2d")]
    assert_eq!(owner_of("SpotLight2D"), &["acacia-lighting2d"][..]);
    #[cfg(feature = "acacia-rendering3d")]
    assert_eq!(owner_of("Camera3D"), &["acacia-rendering3d"][..]);
    // The 3D particle systems are particles3d only.
    #[cfg(feature = "acacia-particles3d")]
    assert_eq!(owner_of("CpuParticleSystem3D"), &["acacia-particles3d"][..]);
    #[cfg(feature = "acacia-particles3d")]
    assert_eq!(owner_of("GpuParticleSystem3D"), &["acacia-particles3d"][..]);
    #[cfg(feature = "acacia-particles2d")]
    assert_eq!(owner_of("GpuParticleSystem2D"), &["acacia-particles2d"][..]);
    #[cfg(feature = "acacia-water")]
    assert_eq!(owner_of("WaterSurface"), &["acacia-water"][..]);
    #[cfg(feature = "acacia-water")]
    assert_eq!(owner_of("Buoyancy"), &["acacia-water"][..]);
    #[cfg(feature = "acacia-navigation2d")]
    assert_eq!(owner_of("NavMeshAgent2D"), &["acacia-navigation2d"][..]);
    #[cfg(feature = "acacia-navigation3d")]
    assert_eq!(owner_of("NavMeshAgent3D"), &["acacia-navigation3d"][..]);
    #[cfg(feature = "acacia-terrain2d")]
    assert_eq!(owner_of("Terrain2D"), &["acacia-terrain2d"][..]);
    #[cfg(feature = "acacia-terrain3d")]
    assert_eq!(owner_of("Terrain3D"), &["acacia-terrain3d"][..]);
    #[cfg(feature = "acacia-environment3d")]
    assert_eq!(owner_of("Atmosphere"), &["acacia-environment3d"][..]);
    #[cfg(feature = "acacia-environment3d")]
    assert_eq!(owner_of("SkyCubemap"), &["acacia-environment3d"][..]);
    #[cfg(feature = "acacia-environment3d")]
    assert_eq!(owner_of("VolumetricClouds"), &["acacia-environment3d"][..]);
    #[cfg(feature = "acacia-environment3d")]
    assert_eq!(owner_of("VolumetricFog"), &["acacia-environment3d"][..]);
    assert_eq!(owner_of("RenderLayers"), &["acacia-core"][..]);
    assert_eq!(owner_of("NodeRole"), &["acacia-core"][..]);
}

/// Zone2D and Spline2D ship in every game whose runtime has 2D, and Zone3D and
/// Spline3D in every game whose runtime has 3D, so each is owned by exactly the
/// packages that turn that dimension of the runtime on, directly or through a
/// package they require.
#[test]
fn zones_and_splines_are_owned_by_the_packages_that_enable_their_dimension() {
    let authoring = authoring_components();
    for (zone, dimension) in [
        ("Zone2D", "dimension-2d"),
        ("Zone3D", "dimension-3d"),
        ("Spline2D", "dimension-2d"),
        ("Spline3D", "dimension-3d"),
    ] {
        let id = authoring
            .registry()
            .get_by_name(zone)
            .unwrap_or_else(|| panic!("'{zone}' must be registered"))
            .descriptor
            .id;
        let mut owners = authoring
            .owners
            .get(&id)
            .unwrap_or_else(|| panic!("'{zone}' must be attributed to a package"))
            .to_vec();
        owners.sort_unstable();
        let turns_on = |package: &str| {
            acacia_engine_packages::cargo_feature_entries_for_package(
                acacia_engine_packages::CargoFeatureContext::Runtime,
                package,
            )
            .contains(&dimension)
        };
        let mut enabling: Vec<&str> = acacia_engine_packages::catalog()
            .iter()
            .map(|spec| spec.id)
            .filter(|package| {
                turns_on(package)
                    || acacia_engine_packages::package_spec(package)
                        .is_some_and(|spec| spec.requires.iter().any(|required| turns_on(required)))
            })
            .collect();
        enabling.sort_unstable();
        assert_eq!(owners, enabling, "{zone}");
    }
}

#[cfg(feature = "acacia-rendering2d")]
#[test]
fn validate_enabled_packages_gates_on_owner_availability() {
    use acacia_node::NODE_FILE_FORMAT as NODE_FORMAT;

    let authoring = authoring_components();
    let authored = &*format!(
        r#"[node_file]
id = "f3a214e9-4c28-4e6a-a264-2e65efaaf920"
name = "main"
format_version = {NODE_FORMAT}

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
"#
    );
    let node_file = acacia_node::parse_node_file(authored).unwrap();
    let (canonical, issues) = acacia_node::canonicalize_node_components(&node_file, authoring.registry());
    assert!(issues.is_empty(), "unexpected canonicalize issues: {issues:?}");

    let enabled = authoring.validate_enabled_packages(&canonical, |package| package == "acacia-rendering2d");
    assert!(enabled.is_empty(), "an enabled owner must pass: {enabled:?}");

    let disabled = authoring.validate_enabled_packages(&canonical, |_| false);
    assert_eq!(disabled.len(), 1, "{disabled:?}");
    let message = &disabled[0];
    assert!(message.contains("Camera2D"), "names the component: {message}");
    assert!(message.contains("MainCamera"), "names the node: {message}");
    assert!(message.contains("acacia-rendering2d"), "names the package: {message}");
    assert!(
        message.contains("[engine.packages]"),
        "hints at the <name>.acaprj fix: {message}"
    );
}

#[cfg(feature = "acacia-rendering2d")]
#[test]
fn the_role_filter_removes_components_no_owner_keeps() {
    use acacia_node::NODE_FILE_FORMAT as NODE_FORMAT;

    let authoring = authoring_components();
    let authored = &*format!(
        r#"[node_file]
id = "f3a214e9-4c28-4e6a-a264-2e65efaaf920"
name = "main"
format_version = {NODE_FORMAT}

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
"#
    );
    let node_file = acacia_node::parse_node_file(authored).unwrap();
    let (canonical, issues) = acacia_node::canonicalize_node_components(&node_file, authoring.registry());
    assert!(issues.is_empty(), "unexpected canonicalize issues: {issues:?}");

    for role in ROLES {
        let mut kept = canonical.clone();
        let none = authoring.filter_for_role(&mut kept, role, |package| package == "acacia-rendering2d");
        assert_eq!(none.unwrap(), NOTHING);
        assert_eq!(kept, canonical);

        let mut stripped = canonical.clone();
        let removed = authoring.filter_for_role(&mut stripped, role, |package| package == "acacia-physics2d");
        assert_eq!(removed.unwrap(), ["Camera2D"]);
        assert!(stripped.nodes[0].components.len() < canonical.nodes[0].components.len());
        assert!(
            authoring
                .validate_enabled_packages(&stripped, |package| package == "acacia-physics2d")
                .is_empty()
        );
    }
}

#[cfg(feature = "acacia-rendering2d")]
#[test]
fn a_dimension_keeps_its_core_components_for_any_package_that_enables_it() {
    use acacia_node::NODE_FILE_FORMAT as NODE_FORMAT;

    let authoring = authoring_components();
    let authored = format!(
        r#"[node_file]
id = "f3a214e9-4c28-4e6a-a264-2e65efaaf920"
name = "main"
format_version = {NODE_FORMAT}

[[node]]
id = "b2f0380c-e332-437f-b66c-6d9a77e050a3"
name = "MainCamera"
order = 0
dimension = "2d"

[node.components.Camera2D]
Zoom = 1.0
BackgroundR = 0.08
BackgroundG = 0.10
BackgroundB = 0.14
BackgroundA = 1.0
Priority = 0
"#
    );
    let node_file = acacia_node::parse_node_file(&authored).unwrap();
    let (mut canonical, issues) = acacia_node::canonicalize_node_components(&node_file, authoring.registry());
    assert!(issues.is_empty(), "unexpected canonicalize issues: {issues:?}");
    let camera = canonical.nodes[0].components.values().next().unwrap().clone();
    for name in ["Transform2D", "WorldTransform2D"] {
        let id = authoring
            .registry()
            .descriptors()
            .find(|descriptor| descriptor.name == name)
            .unwrap()
            .descriptor
            .id;
        canonical.nodes[0].components.insert(id.to_string(), camera.clone());
    }

    for only in [
        "acacia-tilemap",
        "acacia-terrain2d",
        "acacia-particles2d",
        "acacia-lighting2d",
        "acacia-animation2d",
    ] {
        let mut stripped = canonical.clone();
        let removed = authoring.filter_for_role(&mut stripped, RuntimeRole::Server, |package| package == only);
        assert_eq!(removed.unwrap(), ["Camera2D"], "{only}");
        assert_eq!(stripped.nodes[0].components.len(), 2, "{only}");
    }
}

fn id(number: u128) -> Uuid {
    Uuid::from_u128(number)
}

fn node(number: u128, name: &str, parent: Option<u128>) -> NodeData {
    NodeData {
        parent: parent.map(id),
        ..NodeData::general(id(number), name)
    }
}

fn with_component(mut node: NodeData, name: &str, fields: &[(&str, Value)]) -> NodeData {
    let fields = fields.iter().map(|(field, value)| (field.to_string(), value.clone()));
    node.components.insert(name.to_owned(), Value::Table(fields.collect()));
    node
}

fn with_role(node: NodeData, role: &str) -> NodeData {
    with_component(node, "NodeRole", &[("role", Value::String(role.to_owned()))])
}

/// A file of `nodes` with its components in the form a build filters.
fn canonical(authoring: &AuthoringComponents, nodes: Vec<NodeData>) -> NodeFile {
    let file = NodeFile {
        header: acacia_node::NodeHeader {
            id: id(1000),
            name: "world".to_owned(),
            format_version: acacia_node::NODE_FILE_FORMAT,
            settings: Default::default(),
        },
        nodes,
    };
    let (file, issues) = acacia_node::canonicalize_node_components(&file, authoring.registry());
    assert!(issues.is_empty(), "{issues:?}");
    file
}

fn filtered(
    authoring: &AuthoringComponents,
    file: &NodeFile,
    role: RuntimeRole,
) -> Result<(NodeFile, Vec<String>), Vec<String>> {
    let mut file = file.clone();
    let removed = authoring.filter_for_role(&mut file, role, |_| true)?;
    Ok((file, removed))
}

fn names(file: &NodeFile) -> Vec<&str> {
    file.nodes.iter().map(|node| &*node.name).collect()
}

#[test]
fn a_game_leaves_out_the_nodes_of_the_other_role_with_their_children() {
    let authoring = authoring_components();
    let file = canonical(
        &authoring,
        vec![
            node(5, "Point", Some(4)),
            with_role(node(1, "World", None), "any"),
            with_role(node(2, "Hud", Some(1)), "client"),
            node(3, "Health", Some(2)),
            with_role(node(4, "Spawner", Some(1)), "server"),
            with_role(node(6, "Marker", Some(5)), "any"),
            with_role(node(7, "Timer", Some(5)), "server"),
            node(8, "Ground", Some(1)),
            with_role(node(9, "Director", None), "server"),
        ],
    );

    let (client, removed) = filtered(&authoring, &file, RuntimeRole::Client).unwrap();
    assert_eq!(removed, ["Point", "Spawner", "Marker", "Timer", "Director"]);
    assert_eq!(names(&client), ["World", "Hud", "Health", "Ground"]);

    let (server, removed) = filtered(&authoring, &file, RuntimeRole::Server).unwrap();
    assert_eq!(removed, ["Hud", "Health"]);
    assert_eq!(
        names(&server),
        ["Point", "World", "Spawner", "Marker", "Timer", "Ground", "Director"]
    );

    for kept in client.nodes.iter().chain(&server.nodes) {
        let before = file.nodes.iter().find(|node| node.id == kept.id).unwrap();
        assert_eq!(kept, before);
    }
}

#[test]
fn a_node_in_the_other_role_than_a_node_above_it_is_an_error_that_names_both() {
    let authoring = authoring_components();
    let file = canonical(
        &authoring,
        vec![
            with_role(node(1, "Spawner", None), "server"),
            with_role(node(2, "Wave", Some(1)), "any"),
            with_role(node(3, "Banner", Some(2)), "client"),
            with_role(node(4, "Hud", None), "client"),
            with_role(node(5, "Ledger", Some(4)), "server"),
            with_role(node(6, "Icon", Some(4)), "client"),
        ],
    );
    for role in ROLES {
        let mut attempted = file.clone();
        let issues = authoring.filter_for_role(&mut attempted, role, |_| true).unwrap_err();
        assert_eq!(
            issues,
            [
                "node 'Ledger' is only in the server, but node 'Hud' above it is only in the client with all its \
                 children, so no game would hold 'Ledger'; give both one role, or move 'Ledger' out",
                "node 'Banner' is only in the client, but node 'Spawner' above it is only in the server with all \
                 its children, so no game would hold 'Banner'; give both one role, or move 'Banner' out",
            ]
        );
        assert_eq!(attempted, file);
    }
}

#[test]
fn a_role_that_does_not_decode_is_an_error_that_names_its_node() {
    let authoring = authoring_components();
    let role_key = component_storage_key(NodeRole::component_descriptor().id);
    let unknown = with_role(node(1, "Spawner", None), "host");
    let mut file = canonical(&authoring, vec![unknown, node(2, "Mute", None), node(3, "Odd", None)]);
    file.nodes[1].components.insert(role_key.clone(), Value::Boolean(true));
    let mut fields = acacia_binary::Table::new();
    fields.insert("role".to_owned(), Value::String("server".to_owned()));
    let mut payload = acacia_binary::Table::new();
    payload.insert(COMPONENT_FIELDS_FIELD.to_owned(), Value::Table(fields));
    file.nodes[2].components.insert(role_key, Value::Table(payload));

    let issues = filtered(&authoring, &file, RuntimeRole::Client).unwrap_err();
    assert_eq!(issues.len(), 3, "{issues:?}");
    for (issue, node) in issues.iter().zip(["Spawner", "Mute", "Odd"]) {
        assert!(issue.starts_with(&format!("node '{node}': NodeRole: ")), "{issue}");
    }
    assert!(issues[0].contains("must be any, client or server"), "{}", issues[0]);
}

#[test]
fn a_game_leaves_out_the_components_of_the_other_role() {
    let mut authoring = authoring_components();
    let layers = authoring.registry.get_by_name("RenderLayers").unwrap();
    let mut descriptor = layers.component_descriptor.clone();
    descriptor.role = RoleScope::Server;
    let server_only = acacia_node::NodeComponentDescriptor::with_component_descriptor(
        layers.name,
        descriptor,
        layers.type_id,
        layers.deserialize_fn.clone(),
        Vec::new(),
    );
    authoring.registry.register_custom(server_only);
    let both = |node| with_component(with_component(node, "RenderLayers", &[]), "Tags", &[]);
    let file = canonical(
        &authoring,
        vec![
            both(node(1, "First", None)),
            both(node(2, "Second", None)),
            with_role(both(node(3, "Hud", None)), "client"),
            with_role(both(node(4, "Spawner", None)), "server"),
        ],
    );

    let (client, removed) = filtered(&authoring, &file, RuntimeRole::Client).unwrap();
    assert_eq!(removed, ["Spawner", "RenderLayers"]);
    let tags = component_storage_key(authoring.registry.get_by_name("Tags").unwrap().descriptor.id);
    for kept in &client.nodes[..2] {
        assert_eq!(kept.components.keys().collect::<Vec<_>>(), [&tags]);
    }

    let (server, removed) = filtered(&authoring, &file, RuntimeRole::Server).unwrap();
    assert_eq!(removed, ["Hud"]);
    assert_eq!(server.nodes[..2], file.nodes[..2]);
}

/// Script and native-plugin components have no engine package that could be
/// left out.
#[test]
fn a_component_without_an_owner_stays_whatever_packages_are_kept() {
    let mut authoring = authoring_components();
    let layers = authoring.registry.get_by_name("RenderLayers").unwrap();
    let key = acacia_api_desc::DescriptorKey::new("acacia.test.Plugin").unwrap();
    let plugin = acacia_node::NodeComponentDescriptor::with_component_descriptor(
        "Plugin",
        ComponentDescriptor::new(key, "Plugin", layers.component_descriptor.dimension),
        layers.type_id,
        layers.deserialize_fn.clone(),
        Vec::new(),
    );
    authoring.registry.register_custom(plugin);
    let mut file = canonical(&authoring, vec![with_component(node(1, "World", None), "Plugin", &[])]);
    let unregistered = acacia_api_desc::DescriptorKey::new("acacia.test.Unregistered").unwrap();
    let unregistered = component_storage_key(unregistered.descriptor_id());
    file.nodes[0].components.insert(unregistered, Value::Boolean(true));

    let mut kept = file.clone();
    let removed = authoring.filter_for_role(&mut kept, RuntimeRole::Server, |_| false);
    assert_eq!(removed.unwrap(), NOTHING);
    assert_eq!(kept, file);
}

#[test]
fn a_file_without_roles_is_left_byte_for_byte_as_it_was() {
    let authoring = authoring_components();
    let mut placed = with_component(node(2, "Placed", Some(1)), "Tags", &[]);
    placed.instance = Some("assets/lamp.acacia".into());
    placed.overrides = Some([("Lamp".to_owned(), Value::Table(Default::default()))].into());
    placed
        .components
        .insert("Game.Unknown".to_owned(), Value::Table(Default::default()));
    let lamp = with_component(node(3, "Lamp", Some(1)), "RenderLayers", &[]);
    let mut file = canonical(&authoring, vec![node(1, "World", None), lamp]);
    file.nodes.push(placed);
    let bytes = acacia_node::binary::write::write_binary(&file).unwrap();
    for role in ROLES {
        let (kept, removed) = filtered(&authoring, &file, role).unwrap();
        assert_eq!(removed, NOTHING);
        assert_eq!(acacia_node::binary::write::write_binary(&kept).unwrap(), bytes);
    }
}

#[test]
fn a_file_whose_every_node_is_of_the_other_role_is_left_with_none() {
    let authoring = authoring_components();
    let root = with_role(node(1, "Spawner", None), "server");
    let file = canonical(&authoring, vec![root, node(2, "Point", Some(1))]);
    let (client, removed) = filtered(&authoring, &file, RuntimeRole::Client).unwrap();
    assert_eq!(removed, ["Spawner", "Point"]);
    assert_eq!(names(&client), NOTHING);
}

#[test]
fn a_removed_instance_node_takes_its_overrides_with_it() {
    let authoring = authoring_components();
    let mut placed = with_role(node(2, "Placed", Some(1)), "server");
    placed.instance = Some("assets/lamp.acacia".into());
    placed.overrides = Some([("Lamp".to_owned(), Value::Table(Default::default()))].into());
    let file = canonical(&authoring, vec![node(1, "World", None), placed]);
    let (client, removed) = filtered(&authoring, &file, RuntimeRole::Client).unwrap();
    assert_eq!(removed, ["Placed"]);
    assert_eq!(names(&client), ["World"]);
}

/// A component's node reference that names a removed node is emptied, the value
/// a save writes when the target was deleted; any other reference keeps its
/// target.
#[cfg(feature = "acacia-rendering2d")]
#[test]
fn a_component_reference_to_a_removed_node_is_emptied() {
    let authoring = authoring_components();
    let camera = |number, name, anchor: &str| {
        let camera = NodeData {
            dimension: Some("2d".into()),
            ..node(number, name, None)
        };
        let anchor = Value::String(anchor.to_owned());
        with_component(camera, "Camera2D", &[("ZoneAnchor", anchor)])
    };
    let removed_id = id(0xabcdef);
    let file = canonical(
        &authoring,
        vec![
            with_role(node(0xabcdef, "Spawner", None), "server"),
            node(1, "Ground", None),
            camera(2, "Lost", &removed_id.to_string()),
            camera(
                3,
                "LostToo",
                &format!(" {} ", removed_id.simple().to_string().to_uppercase()),
            ),
            camera(4, "Kept", &id(1).to_string()),
            camera(5, "Unset", ""),
        ],
    );
    let descriptor = &authoring.registry.get_by_name("Camera2D").unwrap().component_descriptor;
    let anchors = |file: &NodeFile| -> Vec<String> {
        file.nodes
            .iter()
            .filter_map(|node| node.components.get(&component_storage_key(descriptor.id)))
            .map(|payload| {
                let fields = decode_component_fields(descriptor, &payload.as_table().unwrap()[COMPONENT_FIELDS_FIELD]);
                fields.unwrap()["ZoneAnchor"].as_str().unwrap().to_owned()
            })
            .collect()
    };

    let (client, removed) = filtered(&authoring, &file, RuntimeRole::Client).unwrap();
    assert_eq!(removed, ["Spawner"]);
    assert_eq!(anchors(&client), ["", "", &id(1).to_string(), ""]);

    let (server, removed) = filtered(&authoring, &file, RuntimeRole::Server).unwrap();
    assert_eq!(removed, NOTHING);
    assert_eq!(server, file);
}

/// A component's list of node references drops each entry that names a
/// removed node, as saving the list leaves out a deleted target, and keeps the
/// other entries in order.
#[test]
fn a_component_reference_list_drops_the_entries_of_removed_nodes() {
    let mut authoring = authoring_components();
    let layers = authoring.registry.get_by_name("RenderLayers").unwrap();
    let key = acacia_api_desc::DescriptorKey::new("acacia.test.Rope").unwrap();
    let mut descriptor = ComponentDescriptor::new(key, "Rope", layers.component_descriptor.dimension);
    let element = Box::new(FieldType::EntityRef);
    descriptor.fields = vec![acacia_api_desc::FieldDescriptor::new(
        "Anchors",
        FieldType::Array { element },
    )];
    let rope = acacia_node::NodeComponentDescriptor::with_component_descriptor(
        "Rope",
        descriptor,
        layers.type_id,
        layers.deserialize_fn.clone(),
        Vec::new(),
    );
    authoring.registry.register_custom(rope);
    let removed_id = id(0xabcdef);
    let anchors = [
        removed_id.to_string(),
        id(1).to_string(),
        format!(" {} ", removed_id.simple()),
        String::new(),
    ];
    let anchors = Value::Array(anchors.map(Value::String).into());
    let file = canonical(
        &authoring,
        vec![
            with_role(node(0xabcdef, "Spawner", None), "server"),
            node(1, "Ground", None),
            with_component(node(2, "Line", None), "Rope", &[("Anchors", anchors)]),
        ],
    );
    let descriptor = &authoring.registry.get_by_name("Rope").unwrap().component_descriptor;
    let anchors = |file: &NodeFile| -> Value {
        let payload = &file.nodes.last().unwrap().components[&component_storage_key(descriptor.id)];
        let fields = decode_component_fields(descriptor, &payload.as_table().unwrap()[COMPONENT_FIELDS_FIELD]);
        fields.unwrap()["Anchors"].clone()
    };

    let (client, removed) = filtered(&authoring, &file, RuntimeRole::Client).unwrap();
    assert_eq!(removed, ["Spawner"]);
    let kept = vec![Value::String(id(1).to_string()), Value::String(String::new())];
    assert_eq!(anchors(&client), Value::Array(kept));

    let (server, removed) = filtered(&authoring, &file, RuntimeRole::Server).unwrap();
    assert_eq!(removed, NOTHING);
    assert_eq!(server, file);
}

/// A script field holds the id of its target and looks it up when a script uses
/// it, so the id of a removed node finds nothing, as a destroyed node's does.
#[test]
fn a_script_field_keeps_the_id_of_a_removed_node() {
    let authoring = authoring_components();
    let mut follower = node(2, "Follower", None);
    let fields = [("target".to_owned(), Value::String(id(1).to_string()))];
    follower
        .scripts
        .insert("Game.Follower".to_owned(), Value::Table(fields.into()));
    let spawner = with_role(node(1, "Spawner", None), "server");
    let file = canonical(&authoring, vec![spawner, follower]);

    let (client, _) = filtered(&authoring, &file, RuntimeRole::Client).unwrap();
    assert_eq!(client.nodes, file.nodes[1..]);
    assert!(client.nodes.iter().all(|node| node.id != id(1)));
}

/// `authoring` with a `RenderLayers` that only a server has.
fn with_server_only_layers(mut authoring: AuthoringComponents) -> AuthoringComponents {
    let layers = authoring.registry.get_by_name("RenderLayers").unwrap();
    let mut descriptor = layers.component_descriptor.clone();
    descriptor.role = RoleScope::Server;
    let server_only = NodeComponentDescriptor::with_component_descriptor(
        layers.name,
        descriptor,
        layers.type_id,
        layers.deserialize_fn.clone(),
        Vec::new(),
    );
    authoring.registry.register_custom(server_only);
    authoring
}

/// A world with a node of each role, a child that inherits one, a component
/// of the server and one that [`PACKAGES_2D`] own.
fn world_of_both_roles(authoring: &AuthoringComponents) -> NodeFile {
    let all = |node| {
        ["RenderLayers", "Tags", "Zone2D"]
            .into_iter()
            .fold(node, |node, name| with_component(node, name, &[]))
    };
    canonical(
        authoring,
        vec![
            all(node(3, "Point", Some(2))),
            all(node(1, "World", None)),
            with_role(all(node(2, "Spawner", Some(1))), "server"),
            with_role(all(node(4, "Hud", Some(1))), "client"),
            node(5, "Ground", Some(1)),
        ],
    )
}

fn component_key(authoring: &AuthoringComponents, name: &str) -> String {
    component_storage_key(authoring.registry.get_by_name(name).unwrap().descriptor.id)
}

#[test]
fn the_nodes_and_components_outside_a_role_are_named_with_the_reason() {
    let authoring = with_server_only_layers(authoring_components());
    let file = world_of_both_roles(&authoring);
    let before = file.clone();
    let layers = (
        component_key(&authoring, "RenderLayers"),
        OutsideComponent {
            name: "RenderLayers",
            packages: None,
        },
    );
    let zone = (
        component_key(&authoring, "Zone2D"),
        OutsideComponent {
            name: "Zone2D",
            packages: Some(PACKAGES_2D),
        },
    );

    let client = authoring.outside_role(&file, RuntimeRole::Client, |package| package == "acacia-core");
    assert_eq!(client.nodes, HashMap::from([(id(2), id(2)), (id(3), id(2))]));
    let both = HashMap::from([layers, zone.clone()]);
    assert_eq!(client.components, HashMap::from([(id(1), both.clone()), (id(4), both)]));
    assert_eq!(client.issues, []);

    let server = authoring.outside_role(&file, RuntimeRole::Server, |package| package == "acacia-core");
    assert_eq!(server.nodes, HashMap::from([(id(4), id(4))]));
    let zone = HashMap::from([zone]);
    assert_eq!(
        server.components,
        HashMap::from([(id(1), zone.clone()), (id(2), zone.clone()), (id(3), zone)])
    );
    assert_eq!(server.issues, []);

    let kept = authoring.outside_role(&file, RuntimeRole::Server, |_| true);
    assert_eq!(kept.nodes, server.nodes);
    assert_eq!(kept.components, HashMap::new());
    assert_eq!(file, before);
}

#[test]
fn what_a_game_leaves_out_is_what_is_outside_its_role() {
    let authoring = with_server_only_layers(authoring_components());
    let file = world_of_both_roles(&authoring);
    let keeps = |package: &str| package == "acacia-core";
    for (role, removed) in [
        (RuntimeRole::Client, vec!["Point", "Spawner", "RenderLayers", "Zone2D"]),
        (RuntimeRole::Server, vec!["Hud", "Zone2D"]),
    ] {
        let outside = authoring.outside_role(&file, role, keeps);
        let mut expected = file.clone();
        expected.nodes.retain(|node| !outside.nodes.contains_key(&node.id));
        for node in &mut expected.nodes {
            if let Some(components) = outside.components.get(&node.id) {
                node.components.retain(|key, _| !components.contains_key(key));
            }
        }

        let mut left = file.clone();
        assert_eq!(authoring.filter_for_role(&mut left, role, keeps).unwrap(), removed);
        assert_eq!(left, expected, "{role:?}");
    }
}

#[test]
fn a_wrong_role_is_an_issue_of_its_node_beside_the_answer() {
    let authoring = authoring_components();
    let file = canonical(
        &authoring,
        vec![
            with_role(node(1, "Spawner", None), "server"),
            with_role(node(2, "Banner", Some(1)), "client"),
            with_role(node(3, "Odd", None), "host"),
            node(4, "Under", Some(3)),
        ],
    );
    let client = authoring.outside_role(&file, RuntimeRole::Client, |_| true);
    let server = authoring.outside_role(&file, RuntimeRole::Server, |_| true);
    assert_eq!(client.nodes, HashMap::from([(id(1), id(1)), (id(2), id(1))]));
    assert_eq!(server.nodes, HashMap::new());
    assert_eq!(client.issues, server.issues);

    let nodes = client.issues.iter().map(|issue| issue.node).collect::<Vec<_>>();
    assert_eq!(nodes, [id(3), id(2)]);
    let messages = client.issues.into_iter().map(|issue| issue.message).collect::<Vec<_>>();
    assert_eq!(messages, filtered(&authoring, &file, RuntimeRole::Client).unwrap_err());
}
