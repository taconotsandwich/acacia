use alloc::string::ToString;

use acacia_app::App;

use crate::BootError;

pub fn load_startup_node(app: &mut App, path: &str, bytes: &[u8]) -> Result<(), BootError> {
    let node_file =
        acacia_node::binary::read::read_binary(bytes).map_err(|error| BootError::Node(error.to_string()))?;
    acacia_node::load_registered_node_file(&mut app.world, path, &node_file)
        .map_err(|error| BootError::Node(error.to_string()))?;
    Ok(())
}
