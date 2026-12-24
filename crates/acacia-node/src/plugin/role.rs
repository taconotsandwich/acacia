use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt::Display;

use acacia_api_desc::{EditorIcons, FieldType, RoleScope};
use acacia_binary::Value;
use acacia_core::__private::collections::HashMap;
use uuid::Uuid;

use crate::file::{component_storage_key, decode_component_fields, try_decode_component_payload};
use crate::load::remap::for_each_stored_node_ref;
use crate::{NodeComponent, NodeComponentRegistry, NodeData, NodeFile};

/// The roles of a game, client and server, that a node and its children are
/// in. A node without it, or with [`RoleScope::Any`], is in the roles of its
/// parent, and a root node is in both. A game of one role holds no node of the
/// other ([`nodes_outside_role`]).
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

/// The nodes of a node file that a game of one role does not hold
/// ([`nodes_outside_role`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NodesOutsideRole {
    /// Each node outside the role, with the node whose [`NodeRole`] puts it
    /// there: itself, or one above it.
    pub nodes: HashMap<Uuid, Uuid>,
    /// The roles that are wrong for any game, parents before children.
    pub issues: Vec<RoleIssue>,
}

/// A node whose role conflicts with the one it inherits, or does not decode.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoleIssue {
    pub node: Uuid,
    pub message: String,
}

/// The nodes of `node_file`, whose component keys are descriptor ids, that are
/// not in `role`, the client or the server.
///
/// A node is outside, with its children, when the role it is in is the other
/// one: its own [`NodeRole`], or else its parent's.
///
/// A node whose role is the other than the one of a node above it is an issue,
/// since no game would hold that node, and so is a role that does not decode.
/// The answer then takes the role from the node above, and no role from one
/// that does not decode.
pub fn nodes_outside_role(node_file: &NodeFile, role: RoleScope) -> NodesOutsideRole {
    let mut children: HashMap<Option<Uuid>, Vec<&NodeData>> = HashMap::new();
    for node in &node_file.nodes {
        children.entry(node.parent).or_default().push(node);
    }

    let mut outside = NodesOutsideRole::default();
    // Parents before children, each with the node above it that names the one
    // role it covers. Taking a node's children out of the map visits every
    // node once, whatever its parent says.
    let mut pending: Vec<(&NodeData, Option<(&NodeData, RoleScope)>)> = Vec::new();
    pending.extend(children.remove(&None).into_iter().flatten().map(|root| (root, None)));
    let mut next = 0;
    while let Some(&(node, inherited)) = pending.get(next) {
        next += 1;
        let own = own_role(node).unwrap_or_else(|message| {
            outside.issues.push(RoleIssue { node: node.id, message });
            RoleScope::Any
        });
        let named = match inherited {
            Some((above, scope)) => {
                if !own.includes(scope) {
                    outside.issues.push(RoleIssue {
                        node: node.id,
                        message: format!(
                            "node '{}' is only in the {}, but node '{}' above it is only in the {} with all its \
                             children, so no game would hold '{}'; give both one role, or move '{}' out",
                            node.name,
                            own.as_str(),
                            above.name,
                            scope.as_str(),
                            node.name,
                            node.name
                        ),
                    });
                }
                inherited
            }
            None => (own != RoleScope::Any).then_some((node, own)),
        };
        if let Some((names, scope)) = named
            && !scope.includes(role)
        {
            outside.nodes.insert(node.id, names.id);
        }
        pending.extend(
            children
                .remove(&Some(node.id))
                .into_iter()
                .flatten()
                .map(|child| (child, named)),
        );
    }
    outside
}

/// The role `node` names itself: `Any` without a [`NodeRole`].
fn own_role(node: &NodeData) -> Result<RoleScope, String> {
    let descriptor = NodeRole::component_descriptor();
    let key = component_storage_key(descriptor.id);
    let Some(payload) = node.components.get(&key) else {
        return Ok(RoleScope::Any);
    };
    let issue = |error: &dyn Display| format!("node '{}': {}: {error}", node.name, descriptor.name);
    let payload = try_decode_component_payload(&key, payload).map_err(|error| issue(&error))?;
    let fields = decode_component_fields(&descriptor, &payload.fields).map_err(|error| issue(&error))?;
    NodeRole::decode_component(&Value::Table(fields))
        .map(|component| component.role)
        .map_err(|error| issue(&error))
}

/// Takes `nodes`, as [`nodes_outside_role`] maps them, out of `node_file` and
/// returns their names in file order. The remaining components refer to them
/// no more ([`empty_node_references`]).
pub fn remove_nodes(
    node_file: &mut NodeFile,
    nodes: &HashMap<Uuid, Uuid>,
    registry: &NodeComponentRegistry,
) -> Vec<String> {
    let mut removed = Vec::new();
    if nodes.is_empty() {
        return removed;
    }
    node_file.nodes.retain(|node| {
        let stays = !nodes.contains_key(&node.id);
        if !stays {
            removed.push(node.name.to_string());
        }
        stays
    });
    for node in &mut node_file.nodes {
        empty_node_references(node, nodes, registry);
    }
    removed
}

/// Empties each field of the components of `node` that refers to one of
/// `nodes`, as [`nodes_outside_role`] maps them, and drops each entry of a
/// list of node references that does. That is what saving a component writes
/// when its target was deleted. A component `registry` does not know stays as
/// it is.
///
/// A script field keeps its id: it is looked up when a script uses it, and
/// finds no node.
pub fn empty_node_references(node: &mut NodeData, nodes: &HashMap<Uuid, Uuid>, registry: &NodeComponentRegistry) {
    let named = |target: &str| Uuid::parse_str(target.trim()).is_ok_and(|target| nodes.contains_key(&target));
    for (component, stored) in &mut node.components {
        for_each_stored_node_ref(registry, component, stored, |field, stored| match (field, stored) {
            (FieldType::EntityRef, Value::String(target)) if named(target) => target.clear(),
            (FieldType::Array { .. }, Value::Array(targets)) => {
                targets.retain(|target| !target.as_str().is_some_and(named));
            }
            _ => {}
        });
    }
}

#[cfg(all(test, feature = "std"))]
#[path = "../tests/plugin/role/mod.rs"]
mod tests;
