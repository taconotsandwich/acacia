use alloc::string::ToString;

use acacia_app::App;

use crate::BootError;

pub fn load_startup_node(app: &mut App, path: &str, bytes: &[u8]) -> Result<(), BootError> {
    let node_file = acacia_node::binary::read_binary(bytes)
        .map_err(|error| BootError::Node(error.to_string()))?;
    let node_id = node_file.header.id;
    if app
        .world
        .resource::<acacia_node::LoadedNodeRegistry>()
        .is_loaded(node_id)
    {
        return Err(BootError::Node(
            acacia_node::NodeError::DuplicateNodeId(node_id).to_string(),
        ));
    }

    let load = acacia_node::load_node_file_into_world(&mut app.world, &node_file)
        .map_err(|error| BootError::Node(error.to_string()))?;
    app.world
        .register_component::<acacia_node::LoadedNodeOwner>("LoadedNodeOwner");
    for &entity in &load.all_entities {
        app.world
            .add_component(entity, acacia_node::LoadedNodeOwner(load.node_id));
    }
    app.world
        .resource_mut::<acacia_node::LoadedNodeRegistry>()
        .register_node(acacia_node::LoadedNode {
            node_id: load.node_id,
            name: load.node_name,
            path: path.to_string(),
            root_entities: load.root_entities,
        });
    Ok(())
}
