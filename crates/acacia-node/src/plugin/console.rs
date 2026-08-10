use acacia_console::{CommandRegistry, CommandResult};
use acacia_ecs::World;

use crate::error::NodeError;
use crate::plugin::registry::{LoadedNode, LoadedNodeOwner, LoadedNodeRegistry};
use crate::plugin::runtime::ensure_node_runtime;
use crate::plugin::world_io::load_node_file_into_world;

pub fn register_node_console_commands(registry: &mut CommandRegistry) {
    registry.register_world_command(
        "node.load",
        "Load a node file into the world",
        |args, world| {
            if args.is_empty() {
                return CommandResult::Error("usage: node.load <path>".to_string());
            }

            match load_node_file_from_console(world, args[0]) {
                Ok(message) => CommandResult::Ok(Some(message)),
                Err(err) => CommandResult::Error(err.to_string()),
            }
        },
    );
}

fn load_node_file_from_console(world: &mut World, node_path: &str) -> Result<String, NodeError> {
    ensure_node_runtime(world);

    let bytes = std::fs::read(node_path)?;
    let node_file = crate::binary::read_binary(&bytes)?;
    let node_id = node_file.header.id;

    if world.resource::<LoadedNodeRegistry>().is_loaded(node_id) {
        return Err(NodeError::DuplicateNodeId(node_id));
    }

    let load_result = load_node_file_into_world(world, &node_file)?;
    world.register_clonable_component::<LoadedNodeOwner>("LoadedNodeOwner");
    for &entity in &load_result.all_entities {
        world.add_component(entity, LoadedNodeOwner(load_result.node_id));
    }

    let root_count = load_result.root_entities.len();
    let entity_count = load_result.all_entities.len();
    let node_name = load_result.node_name.clone();
    world
        .resource_mut::<LoadedNodeRegistry>()
        .register_node(LoadedNode {
            node_id: load_result.node_id,
            name: load_result.node_name,
            path: node_path.to_string(),
            root_entities: load_result.root_entities,
        });

    Ok(format!(
        "Loaded node '{node_name}' ({}) from {node_path}: {root_count} root(s), {entity_count} entities",
        load_result.node_id
    ))
}
