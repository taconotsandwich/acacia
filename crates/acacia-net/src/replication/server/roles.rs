use std::collections::HashSet;

use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::hierarchy::{Children, Parent};
use acacia_ecs::{ChangeRead, World};
use acacia_node::NodeRole;

use super::columns::{FollowedColumn, rows_with};
use super::membership::ServerEmitWork;

/// The nodes that not every game has: a node that names one role, and every
/// node below it. The games of the other role are made without them, so none
/// of them is replicated.
pub(super) struct NodeRoles {
    roles: FollowedColumn,
    limited: HashSet<Entity>,
    /// The number of nodes that had a parent at the last read in which there
    /// were limited nodes.
    parented: usize,
}

impl NodeRoles {
    pub(super) fn new() -> Self {
        Self {
            roles: FollowedColumn::new(ComponentTypeId::of::<NodeRole>()),
            limited: HashSet::new(),
            parented: 0,
        }
    }

    pub(super) fn is_limited(&self, node: Entity) -> bool {
        self.limited.contains(&node)
    }

    /// The nodes that became limited in `read` or are not any more.
    ///
    /// Only a node whose own role or parent changed is looked at, and the nodes
    /// below it if it is one of them. A new parent matters only while there are
    /// limited nodes, and so does a lost one. No stamp is left of a lost parent:
    /// only the number of nodes with a parent tells that there is one, and then
    /// each limited node can have lost its own.
    pub(super) fn follow(&mut self, world: &World, read: ChangeRead, work: &mut ServerEmitWork) -> HashSet<Entity> {
        let mut pending = self.roles.follow(world, read, true, work);
        if pending.is_empty() && self.limited.is_empty() {
            return HashSet::new();
        }
        let parent = ComponentTypeId::of::<Parent>();
        let parented = rows_with(world, parent);
        if !self.limited.is_empty() {
            let mut added = 0;
            for change in world.iter_component_changes_by_id(parent, read) {
                added += usize::from(change.added);
                pending.push(change.entity);
            }
            if parented != self.parented + added {
                pending.extend(&self.limited);
            }
        }
        self.parented = parented;

        let mut changed = HashSet::new();
        while let Some(node) = pending.pop() {
            work.node_roles_walked += 1;
            if names_role(world, node, parented) == self.is_limited(node) {
                continue;
            }
            if !self.limited.remove(&node) {
                self.limited.insert(node);
            }
            changed.insert(node);
            if let Some(children) = world.get_component::<Children>(node) {
                pending.extend(&children.0);
            }
        }
        changed
    }
}

/// Whether `node` or a node above it names one role. There are `parented` nodes
/// with a parent, so a longer way up is one around a cycle.
fn names_role(world: &World, node: Entity, parented: usize) -> bool {
    let parent = |node: &Entity| world.get_component::<Parent>(*node).map(|parent| parent.0);
    std::iter::successors(Some(node), parent)
        .take(parented + 1)
        .any(|node| {
            let role = world.get_component::<NodeRole>(node);
            role.is_some_and(|role| *role != NodeRole::default())
        })
}
