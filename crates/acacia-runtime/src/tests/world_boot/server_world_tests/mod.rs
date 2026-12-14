use acacia_node::NODE_FILE_FORMAT as NODE_FORMAT;

use acacia_ecs::disable::Disabled;
use uuid::Uuid;

use super::*;

fn node_binary(component_tables: &str) -> (Uuid, Vec<u8>) {
    let node_id = Uuid::from_u128(0x20);
    let source = format!(
        r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "mixed-server-world"
format_version = {NODE_FORMAT}

[[node]]
id = "{node_id}"
name = "Root"
dimension = "2d"

[node.transform_2d]
position = [0.0, 0.0]
rotation = 0.0
scale = [1.0, 1.0]

{component_tables}
"#
    );
    let node_file = acacia_node::parse_node_file(&source).unwrap();
    (node_id, acacia_node::binary::write::write_binary(&node_file).unwrap())
}

fn mixed_node_binary() -> (Uuid, Vec<u8>) {
    let disabled = acacia_api_desc::DescriptorKey::new("acacia.core.Disabled")
        .unwrap()
        .descriptor_id();
    node_binary(&format!(
        r#"
[node.components."{disabled}"]
fields = {{}}

[node.components.Camera2D]
Zoom = 1.0
"#,
    ))
}

#[test]
fn mixed_world_keeps_simulation_components_and_strips_presentation() {
    let (node_id, bytes) = mixed_node_binary();
    let mut app = App::new();
    app.add_plugin(acacia_node::NodePlugin);

    load_startup_node_bytes(&mut app, "mixed.bin", &bytes).unwrap();

    let entity = app.world.lookup_by_id(node_id).unwrap();
    assert!(app.world.get_component::<Disabled>(entity).is_some());
}

#[test]
fn stable_presentation_descriptor_ids_are_stripped() {
    let key = acacia_api_desc::DescriptorKey::new("acacia.render2d.Camera2D").unwrap();
    let stable_id = key.descriptor_id().to_string();
    let (_, bytes) = node_binary(&format!("[node.components.\"{stable_id}\"]\nfields = {{}}\n"));
    let mut node_file = acacia_node::binary::read::read_binary(&bytes).unwrap();

    let stripped = strip_server_presentation_components(&mut node_file);

    assert_eq!(stripped, vec![stable_id]);
    assert!(node_file.nodes[0].components.is_empty());
}

#[test]
fn additive_node_loads_use_the_server_presentation_policy() {
    let (node_id, bytes) = mixed_node_binary();
    let mut app = App::new();
    app.add_plugin(acacia_node::NodePlugin);
    install_server_node_load_policy(&mut app);
    let node_file = acacia_node::binary::read::read_binary(&bytes).unwrap();

    acacia_node::load_node_file_into_world(&mut app.world, &node_file).unwrap();

    let entity = app.world.lookup_by_id(node_id).unwrap();
    assert!(app.world.get_component::<Disabled>(entity).is_some());
}

#[test]
fn presentation_filter_matches_canonical_descriptor_keys() {
    for component in PRESENTATION_COMPONENTS {
        assert_eq!(
            acacia_api_desc::default_descriptor_key_for_component(component.name).as_str(),
            component.descriptor_key,
            "presentation component {} drifted from the canonical descriptor registry",
            component.name
        );
    }
}

#[test]
fn unknown_authoritative_components_remain_fatal() {
    let unknown = acacia_api_desc::DescriptorKey::new("test.ServerSimulationState")
        .unwrap()
        .descriptor_id()
        .to_string();
    let (_, bytes) = node_binary(&format!("[node.components.\"{unknown}\"]\nfields = {{}}\n"));
    let mut app = App::new();
    app.add_plugin(acacia_node::NodePlugin);

    let error = load_startup_node_bytes(&mut app, "unknown.bin", &bytes).unwrap_err();

    assert!(matches!(
        error,
        RuntimeError::Node(acacia_node::NodeError::UnknownComponent(component))
            if component == unknown
    ));
}
