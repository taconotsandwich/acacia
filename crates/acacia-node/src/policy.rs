use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use acacia_api_desc::RoleScope;
use acacia_core::Resource;
use acacia_ecs::World;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::file::component_storage_key;
use crate::{NodeComponentDescriptor, NodeComponentRegistry, NodeError, NodeFile, nodes_outside_role, remove_nodes};

/// A component that a game of one role does not load, under each identity a
/// node file may store it with: its name, its descriptor key or its
/// descriptor id.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnloadedComponent {
    name: String,
    key: String,
    id: String,
    refusal: Option<String>,
}

impl UnloadedComponent {
    /// A component the game leaves out of every file.
    pub fn left_out(registration: &NodeComponentDescriptor) -> Self {
        Self {
            name: registration.name.to_string(),
            key: registration.descriptor.key.to_string(),
            id: component_storage_key(registration.descriptor.id),
            refusal: None,
        }
    }

    /// A component no file of the game may have. `reason` completes the
    /// message that names the component and its node.
    pub fn refused(registration: &NodeComponentDescriptor, reason: String) -> Self {
        Self {
            refusal: Some(reason),
            ..Self::left_out(registration)
        }
    }
}

/// What a game that runs from authored files does not load, because a build of
/// its role would not hold it: the nodes of the other role, and the components
/// it leaves out. As a resource it applies to every node file the world loads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NodeLoadPolicy {
    role: RoleScope,
    components: BTreeMap<String, UnloadedComponent>,
}

impl NodeLoadPolicy {
    /// The policy of a client that does not load `components`.
    pub fn for_client(components: impl IntoIterator<Item = UnloadedComponent>) -> Self {
        Self::new(RoleScope::Client, components)
    }

    /// The policy of a server that does not load `components`.
    pub fn for_server(components: impl IntoIterator<Item = UnloadedComponent>) -> Self {
        Self::new(RoleScope::Server, components)
    }

    fn new(role: RoleScope, components: impl IntoIterator<Item = UnloadedComponent>) -> Self {
        let mut by_identity = BTreeMap::new();
        for component in components {
            for identity in [&component.name, &component.key, &component.id] {
                by_identity.insert(identity.clone(), component.clone());
            }
        }
        Self {
            role,
            components: by_identity,
        }
    }

    /// Whether the game leaves the component stored under `identity` out of
    /// its files.
    pub fn leaves_out_component(&self, identity: &str) -> bool {
        self.components
            .get(identity)
            .is_some_and(|component| component.refusal.is_none())
    }

    /// Takes the components the game does not load out of `node_file`, under
    /// whichever identity it stores them. Returns a message for each one that
    /// no file of the game may have.
    pub fn remove_components(&self, node_file: &mut NodeFile) -> Vec<String> {
        let mut issues = Vec::new();
        for node in &mut node_file.nodes {
            let node_name = &node.name;
            node.components.retain(|identity, _| {
                let Some(component) = self.components.get(identity) else {
                    return true;
                };
                if let Some(reason) = &component.refusal {
                    issues.push(format!("component '{}' on node '{node_name}' {reason}", component.name));
                }
                false
            });
        }
        issues
    }

    /// Takes what the game does not load out of `node_file`, whose component
    /// keys are descriptor ids: the components, then the nodes of the other
    /// role with the references to them ([`remove_nodes`]). Returns the ids of
    /// those nodes in file order.
    ///
    /// Fails when the file has a component none of the game may have, or a
    /// role that is wrong for any game. The file is then of no use.
    pub fn apply(&self, node_file: &mut NodeFile, registry: &NodeComponentRegistry) -> Result<Vec<Uuid>, NodeError> {
        let issues = self.remove_components(node_file);
        if !issues.is_empty() {
            return Err(NodeError::DisabledComponent(issues.join("; ")));
        }
        let outside = nodes_outside_role(node_file, self.role);
        if !outside.issues.is_empty() {
            let messages: Vec<String> = outside.issues.into_iter().map(|issue| issue.message).collect();
            return Err(NodeError::InvalidNodeRole(messages.join("; ")));
        }
        let removed = node_file
            .nodes
            .iter()
            .map(|node| node.id)
            .filter(|node| outside.nodes.contains_key(node))
            .collect();
        remove_nodes(node_file, &outside.nodes, registry);
        Ok(removed)
    }
}

impl Resource for NodeLoadPolicy {}

/// [Applies](NodeLoadPolicy::apply) the policy of `world`, when it has one.
pub(crate) fn apply_node_load_policy(
    world: &World,
    registry: &NodeComponentRegistry,
    node_file: &mut NodeFile,
) -> Result<Vec<Uuid>, NodeError> {
    match world.get_resource::<NodeLoadPolicy>() {
        Some(policy) => policy.apply(node_file, registry),
        None => Ok(Vec::new()),
    }
}

#[cfg(test)]
#[path = "tests/policy/mod.rs"]
mod tests;
