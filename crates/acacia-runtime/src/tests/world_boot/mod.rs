use acacia_node::NODE_FILE_FORMAT as NODE_FORMAT;

use uuid::Uuid;

use super::*;
use crate::world_boot::load_startup_node_bytes;

#[test]
fn load_startup_node_bytes_registers_valid_node_and_rejects_corrupt_bytes() {
    let mut app = App::new();
    app.add_plugin(acacia_node::NodePlugin);

    assert!(load_startup_node_bytes(&mut app, "corrupt.bin", b"not-a-node-binary").is_err());

    let node_id = Uuid::from_u128(0x21);
    let source = format!(
        r#"
[node_file]
id = "00000000-0000-0000-0000-000000000021"
name = "startup-world"
format_version = {NODE_FORMAT}

[[node]]
id = "{node_id}"
name = "Root"
dimension = "2d"

[node.transform_2d]
position = [0.0, 0.0]
rotation = 0.0
scale = [1.0, 1.0]
"#
    );
    let node_file = acacia_node::parse_node_file(&source).unwrap();
    let bytes = acacia_node::binary::write::write_binary(&node_file).unwrap();

    load_startup_node_bytes(&mut app, "startup.bin", &bytes).unwrap();
    assert!(
        app.world
            .resource::<acacia_node::LoadedNodeRegistry>()
            .is_loaded(node_file.header.id)
    );
    assert!(app.world.lookup_by_id(node_id).is_some());
}
