//! Hierarchy queries and node liveness.
//!
//! [`parent`](super::ScriptCtx::parent), [`children`](super::ScriptCtx::children),
//! [`get_node`](super::ScriptCtx::get_node) and
//! [`get_node_on`](super::ScriptCtx::get_node_on) read the engine's `Parent`,
//! `Children`, and `Name` components through the same name seam as any other
//! component, so they never touch `ComponentTypeId::of`. World-wide queries
//! live on [`World`](super::World).

use alloc::vec::Vec;

use acacia_core::ComponentTypeId;
use acacia_ecs::{Children, Entity, Name, Parent, WorldAccess};

use super::ScriptCtx;
use crate::access::read_component;
use crate::reference::{NodePath, NodeRef};

impl ScriptCtx<'_> {
    /// Resolve an authored [`NodeRef`] to its live [`Entity`], or `None` when the
    /// reference is [unset](NodeRef::is_unset) or its target node is not present
    /// in the world (never loaded, or already destroyed).
    ///
    /// A `NodeRef` stores the target node's authored UUID; the world assigns each
    /// loaded node that same UUID (`assign_specific_id`), so this is a direct
    /// lookup through the world's authored-id -> entity map. It is the runtime
    /// half of the reference field: the editor writes the target's UUID at author
    /// time, and a callback turns it back into an entity here.
    ///
    /// Available to declared-access scripts with no extra declaration, and so
    /// one path for both arms: the authored-id map is mutated only by
    /// structural writers. Exclusive callback dispatch freezes the structural
    /// maps outright, and the runner already widens every declared node with
    /// `world_structural_allocation_read`, which the scheduler serializes
    /// against every such writer - so reading the map during a parallel window
    /// is sound too.
    pub fn resolve_node(&self, node_ref: NodeRef) -> Option<Entity> {
        if node_ref.is_unset() {
            return None;
        }
        self.world_access().lookup_by_id(node_ref.value())
    }

    /// The parent of `node`, or `None` if it is a root (or dead).
    ///
    /// Reads through the `Parent` column, so a declared-access script must declare
    /// `read(Parent)` (else the designed violation names `Parent`).
    pub fn parent(&self, node: Entity) -> Option<Entity> {
        self.get_on::<Parent>(node).map(|parent| parent.0)
    }

    /// The direct children of `node`, in order; empty if it has none (or is
    /// dead).
    ///
    /// Reads through the `Children` column, so a declared-access script must
    /// declare `read(Children)` (else the designed violation names `Children`).
    pub fn children(&self, node: Entity) -> Vec<Entity> {
        self.get_on::<Children>(node)
            .map(|children| children.0.to_vec())
            .unwrap_or_default()
    }

    /// Resolve a relative [`NodePath`] from this script's own node.
    ///
    /// Twin of C# `Node.GetNode(NodePath)` and `Node.TryGetNode(NodePath, out Node?)`
    /// on the script's own node: `.` ([`NodePath::THIS`]) returns this node if
    /// alive, and each `/` segment matches a direct child's exact `Name`.
    ///
    /// Reads `Children` and `Name` when walking child segments, so a
    /// declared-access script must declare `read(Children)` and `read(Name)`.
    pub fn get_node(&self, path: &NodePath) -> Option<Entity> {
        self.get_node_on(self.entity, path)
    }

    /// Resolve a relative [`NodePath`] from `node`.
    ///
    /// Twin of C# `Node.GetNode(NodePath)` and `Node.TryGetNode(NodePath, out Node?)`
    /// on another node handle: returns `None` if `node` is dead, `Some(node)`
    /// for [`NodePath::THIS`], and otherwise walks direct children by exact
    /// `Name` for each segment.
    ///
    /// Reads `Children` and `Name` when walking child segments, so a
    /// declared-access script must declare `read(Children)` and `read(Name)`.
    pub fn get_node_on(&self, node: Entity, path: &NodePath) -> Option<Entity> {
        if !self.node_is_alive(node) {
            return None;
        }
        if path.is_self() {
            return Some(node);
        }
        let children_id = self.resolve::<Children>()?;
        let name_id = self.resolve::<Name>()?;
        if let Some(view) = self.declared_view() {
            view.require_readable(children_id, "Children");
            view.require_readable(name_id, "Name");
        }
        self.release_component_borrow();
        let cell = self.world_access();
        let mut current = node;
        for segment in path.value().split('/') {
            current = find_direct_child(cell, current, segment, children_id, name_id)?;
        }
        Some(current)
    }

    /// Whether `node` refers to a currently-live entity.
    pub fn is_alive(&self, node: Entity) -> bool {
        self.node_is_alive(node)
    }
}

/// The direct child of `parent` named exactly `name`, if any.
pub(super) fn find_direct_child(
    cell: WorldAccess<'_>,
    parent: Entity,
    name: &str,
    children_id: ComponentTypeId,
    name_id: ComponentTypeId,
) -> Option<Entity> {
    let children = read_component::<Children>(cell, parent, children_id)?;
    children
        .0
        .iter()
        .copied()
        .find(|&child| read_component::<Name>(cell, child, name_id).is_some_and(|value| value.0 == name))
}
