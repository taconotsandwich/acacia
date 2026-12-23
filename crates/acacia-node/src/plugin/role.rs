use acacia_api_desc::{EditorIcons, RoleScope};

use crate::{NodeComponent, NodeComponentRegistry};

/// The roles of a game, client and server, that a node and its children are
/// in. A node without it, or with [`RoleScope::Any`], is in the roles of its
/// parent, and a root node is in both. A build for one role leaves out the
/// nodes of the other.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, NodeComponent, acacia_ecs::Component)]
#[node_component(key = "acacia.core.NodeRole", category = Core, icon = EditorIcons::SHARE)]
pub struct NodeRole {
    pub role: RoleScope,
}

pub fn register_node_role_descriptor(registry: &mut NodeComponentRegistry) {
    if registry.get_by_name(NodeRole::COMPONENT_NAME).is_none() {
        registry.register_custom(NodeRole::node_component_registration());
    }
}

#[cfg(all(test, feature = "std"))]
#[path = "../tests/plugin/role/mod.rs"]
mod tests;
