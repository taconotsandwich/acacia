//! Hierarchy queries and node liveness.
//!
//! [`parent`](super::ScriptCtx::parent), [`children`](super::ScriptCtx::children),
//! [`get_node`](super::ScriptCtx::get_node), [`get_node_on`](super::ScriptCtx::get_node_on),
//! and [`get_world_node`](super::ScriptCtx::get_world_node) read the engine's
//! `Parent`, `Children`, and `Name` components through the same name seam as any
//! other component, so they never touch `ComponentTypeId::of`.
//! [`find_node`](super::ScriptCtx::find_node) mirrors the engine's
//! `acacia_node_find_by_name`: a flat, exact, case-sensitive first match over
//! `Name`-bearing entities that skips entities inactive in the hierarchy unless
//! the caller includes them.

use alloc::vec::Vec;

use acacia_core::ComponentTypeId;
use acacia_ecs::{ActivityPolicyKind, Children, Entity, Name, Parent, WorldAccess};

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

    /// The first live entity named `name` (exact, case-sensitive), or `None`.
    ///
    /// Matches the engine's `find_by_name` semantics; there is no path form.
    /// [`ActivityPolicyKind::Active`] skips an entity inactive in the
    /// hierarchy, so a disabled node and everything under it is not found;
    /// [`ActivityPolicyKind::IncludeInactive`] searches every live entity.
    /// Activity needs no declared access.
    ///
    /// Available to declared-access scripts that declare `read(Name)`: the scan is
    /// world-global, but it is expressible as declared access - `read(Name)` plus
    /// the runner's already-widened structural / allocator reads (which freeze the
    /// archetype set and serialize liveness). Without `read(Name)` the declared arm
    /// raises the designed violation naming `Name`.
    ///
    /// One scan serves both arms: the `Name`-bearing tables are walked in
    /// archetype order and the smallest-index match wins, which reproduces the
    /// exclusive `entities` order exactly. Each row is read through a
    /// scoped borrow of the `Name` column that is taken and dropped inside the
    /// comparison, so the scan holds no borrow across rows.
    pub fn find_node(&self, name: &str, activity: ActivityPolicyKind) -> Option<Entity> {
        let id = self.resolve::<Name>()?;
        if let Some(view) = self.declared_view() {
            view.require_readable(id, "Name");
        }
        self.release_component_borrow();
        let cell = self.world_access();
        let active_only = activity == ActivityPolicyKind::Active;
        cell.archetypes()
            .tables()
            .filter(|table| table.has_component(id))
            .flat_map(|table| table.rows().map(|(_, entity)| entity))
            .filter(|&node| !active_only || cell.is_active_in_hierarchy(node))
            .filter(|&node| read_component::<Name>(cell, node, id).is_some_and(|value| value.0 == name))
            .min_by_key(|entity| entity.index())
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

    /// Resolve an absolute [`NodePath`] from the world's root nodes.
    ///
    /// Twin of C# `World.GetNode(NodePath)`: matches the first segment against
    /// live root nodes (entities without a `Parent`, lowest entity index first)
    /// and walks any remaining segments through direct children by exact `Name`.
    /// Returns `None` for [`NodePath::THIS`] (`.`), which is relative.
    ///
    /// A declared-access script must declare `read(Name)`, `read(Parent)` (when
    /// `Parent` is registered), and `read(Children)` for multi-segment paths.
    pub fn get_world_node(&self, path: &NodePath) -> Option<Entity> {
        if path.is_self() {
            return None;
        }
        let name_id = self.resolve::<Name>()?;
        let parent_id = self.resolve::<Parent>();
        if let Some(view) = self.declared_view() {
            view.require_readable(name_id, "Name");
            if let Some(pid) = parent_id {
                view.require_readable(pid, "Parent");
            }
        }
        self.release_component_borrow();
        let cell = self.world_access();
        let mut segments = path.value().split('/');
        let first = segments.next()?;
        let mut current = cell
            .archetypes()
            .tables()
            .filter(|table| table.has_component(name_id) && parent_id.is_none_or(|pid| !table.has_component(pid)))
            .flat_map(|table| table.rows().map(|(_, entity)| entity))
            .filter(|&node| read_component::<Name>(cell, node, name_id).is_some_and(|value| value.0 == first))
            .min_by_key(|entity| entity.index())?;
        if let Some(next_segment) = segments.next() {
            let children_id = self.resolve::<Children>()?;
            if let Some(view) = self.declared_view() {
                view.require_readable(children_id, "Children");
            }
            current = find_direct_child(cell, current, next_segment, children_id, name_id)?;
            for segment in segments {
                current = find_direct_child(cell, current, segment, children_id, name_id)?;
            }
        }
        Some(current)
    }

    /// Whether `node` refers to a currently-live entity.
    pub fn is_alive(&self, node: Entity) -> bool {
        self.node_is_alive(node)
    }
}

fn find_direct_child(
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
