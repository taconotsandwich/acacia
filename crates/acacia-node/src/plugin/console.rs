use acacia_console::{CommandRegistry, CommandResult};
use acacia_ecs::World;

use crate::error::NodeError;
use crate::plugin::lifecycle::load_registered_node_file;
use crate::plugin::runtime::ensure_node_runtime;

pub fn register_node_console_commands(registry: &mut CommandRegistry) {
    registry.register_world_command("node.load", "Load a node file into the world", |args, world| {
        if args.is_empty() {
            return CommandResult::Error("usage: node.load <path>".to_string());
        }

        match load_node_file_from_console(world, args[0]) {
            Ok(message) => CommandResult::Ok(Some(message)),
            Err(err) => CommandResult::Error(err.to_string()),
        }
    });
}

fn load_node_file_from_console(world: &mut World, node_path: &str) -> Result<String, NodeError> {
    ensure_node_runtime(world);

    let bytes = std::fs::read(node_path)?;
    let node_file = crate::binary::read::read_binary(&bytes)?;
    let load = load_registered_node_file(world, node_path, &node_file)?;

    Ok(format!(
        "Loaded node '{}' ({}) from {node_path}: {} root(s), {} entities",
        load.node_name,
        load.node_id,
        load.root_entities.len(),
        load.all_entities.len()
    ))
}
