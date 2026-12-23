//! What a game of one role does not load, because a build of its role would
//! not hold it: the game is told of it as it starts, and an edit of it stays
//! in the document.

use std::collections::HashMap;
use std::sync::Arc;

use acacia_asset::RuntimeRole;
use acacia_engine_packages::ResolvedEnginePackages;
use acacia_node::{
    NodeData, NodeFile, NodeLoadPolicy, UnloadedComponent, canonicalize_node_components, empty_node_references,
};
use uuid::Uuid;

use crate::play::LiveNodeEdit;
use crate::presentation::role_view::{AUTHORING, packages_of_role};

use super::PlayDomain;

/// What the games of one role do not load, for as long as Play runs: the
/// world they started from decides it, not what is edited since.
#[derive(Debug)]
pub(super) struct RoleContent {
    components: Vec<UnloadedComponent>,
    policy: NodeLoadPolicy,
    /// The nodes of the open world outside the role, as
    /// [`AuthoringComponents::outside_role`](acacia_import::AuthoringComponents::outside_role)
    /// maps them.
    nodes: HashMap<Uuid, Uuid>,
}

impl Default for RoleContent {
    /// What a game that loads everything does not load.
    fn default() -> Self {
        Self {
            components: Vec::new(),
            policy: NodeLoadPolicy::for_client([]),
            nodes: HashMap::new(),
        }
    }
}

impl RoleContent {
    /// The content of `role` in a project that enables `packages`, every one
    /// without them, whose open world is `world`, stored by descriptor ids.
    fn new(role: RuntimeRole, packages: Option<&ResolvedEnginePackages>, world: Option<&NodeFile>) -> Self {
        let components = AUTHORING.unloaded_components(
            role,
            |package| packages.is_none_or(|packages| packages.contains(package)),
            packages_of_role(packages, role),
        );
        let policy = match role {
            RuntimeRole::Client => NodeLoadPolicy::for_client(components.iter().cloned()),
            RuntimeRole::Server => NodeLoadPolicy::for_server(components.iter().cloned()),
        };
        Self {
            components,
            policy,
            nodes: world.map_or_else(HashMap::new, |world| {
                AUTHORING.outside_role(world, role, |_| true).nodes
            }),
        }
    }

    pub(super) fn unloaded_components(&self) -> &[UnloadedComponent] {
        &self.components
    }

    /// `node` as the game would load it, without a reference to a node the
    /// game does not hold, or `None` when the game does not hold what `edit`
    /// names of it.
    pub(super) fn node_for_game(&self, node: &NodeData, edit: &LiveNodeEdit) -> Option<NodeData> {
        let leaves_out = match edit {
            LiveNodeEdit::ComponentFields(key)
            | LiveNodeEdit::ComponentEnabled(key)
            | LiveNodeEdit::ComponentRemoved(key) => self.policy.leaves_out_component(key),
            LiveNodeEdit::Name | LiveNodeEdit::Active | LiveNodeEdit::Transform | LiveNodeEdit::Scripts => false,
        };
        if leaves_out || self.nodes.contains_key(&node.id) {
            return None;
        }
        let mut node = node.clone();
        empty_node_references(&mut node, &self.nodes, AUTHORING.registry());
        Some(node)
    }
}

impl PlayDomain {
    /// Give every game the content of its role, in a project that enables
    /// `packages` and shows `world` with its node instances expanded.
    pub(super) fn give_role_contents(&mut self, packages: Option<&ResolvedEnginePackages>, world: Option<&NodeFile>) {
        // A component that no game can load is left out here; the game says so.
        let world = world.map(|world| canonicalize_node_components(world, AUTHORING.registry()).0);
        let mut contents = HashMap::new();
        for game in &mut self.instances {
            let content = contents
                .entry(game.role())
                .or_insert_with_key(|role| Arc::new(RoleContent::new(*role, packages, world.as_ref())));
            game.role_content = Arc::clone(content);
        }
    }
}
