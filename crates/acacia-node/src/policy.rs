use alloc::collections::BTreeSet;
use alloc::string::{String, ToString};
#[cfg(test)]
use alloc::vec;
use alloc::vec::Vec;

use acacia_core::Resource;
use acacia_ecs::World;

use crate::NodeFile;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct NodeLoadPolicy {
    ignored_component_identities: BTreeSet<String>,
}

impl NodeLoadPolicy {
    pub fn ignore_component_identity(&mut self, identity: impl Into<String>) {
        self.ignored_component_identities.insert(identity.into());
    }

    pub fn ignores_component(&self, identity: &str) -> bool {
        self.ignored_component_identities.contains(identity)
    }

    pub fn filter_node_file(&self, node_file: &mut NodeFile) -> Vec<String> {
        let mut ignored = BTreeSet::new();
        for node in &mut node_file.nodes {
            node.components.retain(|identity, _| {
                if self.ignores_component(identity) {
                    ignored.insert(identity.to_string());
                    false
                } else {
                    true
                }
            });
        }
        ignored.into_iter().collect()
    }
}

impl Resource for NodeLoadPolicy {}

pub(crate) fn apply_node_load_policy(world: &World, node_file: &mut NodeFile) -> Vec<String> {
    world
        .get_resource::<NodeLoadPolicy>()
        .map(|policy| policy.filter_node_file(node_file))
        .unwrap_or_default()
}

#[cfg(test)]
#[path = "tests/policy/mod.rs"]
mod tests;
