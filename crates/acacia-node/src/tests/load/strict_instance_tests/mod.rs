use alloc::format;

use acacia_ecs::World;

use crate::NODE_FILE_FORMAT as NODE_FORMAT;
use crate::error::NodeError;
use crate::load::components::load_node;
use crate::registry::NodeComponentRegistry;

#[test]
fn instance_without_resolver_is_rejected() {
    let registry = NodeComponentRegistry::new();
    let mut world = World::new();
    let toml_str = &*format!(
        r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Instance Test"
format_version = {NODE_FORMAT}

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Instance"
order = 0
dimension = "general"
instance = "node_asset://enemy"
"#
    );

    let result = load_node(&mut world, &registry, toml_str);
    assert!(matches!(
        result,
        Err(NodeError::InstanceResolverRequired(path)) if path == "node_asset://enemy"
    ));
    assert_eq!(world.alive_count(), 0);
}
