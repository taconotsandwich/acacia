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

fn simulation_node_binary() -> (Uuid, Vec<u8>) {
    let disabled = acacia_api_desc::DescriptorKey::new("acacia.core.Disabled")
        .unwrap()
        .descriptor_id();
    node_binary(&format!(
        r#"
[node.components."{disabled}"]
fields = {{}}
"#,
    ))
}

#[test]
fn simulation_world_loads_its_components() {
    let (node_id, bytes) = simulation_node_binary();
    let mut app = App::new();
    app.add_plugin(acacia_node::NodePlugin);

    load_startup_node_bytes(&mut app, "simulation.bin", &bytes).unwrap();

    let entity = app.world.lookup_by_id(node_id).unwrap();
    assert!(app.world.get_component::<Disabled>(entity).is_some());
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
